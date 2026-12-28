//! Thread creation: spawn, spawn_blocked, create_thread_in_current_process.

use super::{
    alloc_thread_box, clamp_priority, get_cpu_id, reap_terminated_threads, sleep_until, ThreadBox, SCHEDULER,
};
use crate::fs::fd_table::{FdKind, FdTable};
use crate::task::thread::{Thread, ThreadState, WorkerStart};

#[cfg(feature = "kunit")]
#[path = "outputs_test.rs"]
pub(crate) mod outputs_test;

/// Create a new kernel thread and add it to the ready queue.
pub fn spawn(entry: extern "C" fn(), priority: u8, name: &str) -> u32 {
    spawn_kernel(entry, priority, name, Thread::new)
}

/// For bounded kernel workers that do not load images or enter userspace.
pub(crate) fn spawn_worker(entry: extern "C" fn(), priority: u8, name: &str) -> u32 {
    spawn_kernel(entry, priority, name, Thread::new_worker)
}

// The switch to a new thread keeps interrupts off. A kernel thread that went on
// like this could not be interrupted while it waits for a lock or a device, and
// whoever holds the lock may wait for the same processor.
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".global kernel_thread_start",
    "kernel_thread_start:",
    "sti",
    "jmp rbx",
);
#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".global kernel_thread_start",
    "kernel_thread_start:",
    "msr daifclr, #0xf",
    "br x19",
);
extern "C" {
    fn kernel_thread_start();
}

/// Build a thread. The stacks of ended ones stay for a moment and are freed by
/// a thread that has to wait for a processor like any other. If programs start
/// others in quick succession, all memory can lie there. So clean up and try
/// again for a short time before the start fails.
fn build_thread(
    build: fn(extern "C" fn(), u8, &str) -> Option<Thread>,
    entry: extern "C" fn(),
    priority: u8,
    name: &str,
) -> Option<ThreadBox> {
    for _ in 0..30 {
        if let Some(thread) = build(entry, priority, name).and_then(alloc_thread_box) {
            return Some(thread);
        }
        let ended = SCHEDULER.lock().as_ref()
            .is_some_and(|s| s.threads.iter().any(|t| t.state == ThreadState::Terminated));
        if !ended || !crate::arch::hal::interrupts_enabled() {
            return None;
        }
        let now = crate::arch::hal::timer_current_ticks();
        sleep_until(now.wrapping_add((crate::arch::hal::timer_frequency_hz() as u32 / 100).max(1)));
        reap_terminated_threads();
    }
    None
}

fn spawn_kernel(
    entry: extern "C" fn(),
    priority: u8,
    name: &str,
    build: fn(extern "C" fn(), u8, &str) -> Option<Thread>,
) -> u32 {
    let priority = clamp_priority(priority, name);
    let tid = {
        // Allocate the Thread object BEFORE acquiring SCHEDULER. The object
        // comes from the task::Thread slab cache, keeping scheduler metadata
        // isolated from the general heap.
        #[allow(unused_mut)]
        let mut thread = match build_thread(build, entry, priority, name) {
            Some(thread) => thread,
            None => return 0,
        };
        #[cfg(target_arch = "x86_64")]
        {
            thread.context.rbx = entry as *const () as u64;
            thread.context.rip = kernel_thread_start as *const () as u64;
            thread.context.checksum = thread.context.compute_checksum();
        }
        #[cfg(target_arch = "aarch64")]
        {
            thread.context.x[19] = entry as *const () as u64;
            thread.context.pc = kernel_thread_start as *const () as u64;
            thread.context.checksum = thread.context.compute_checksum();
        }
        crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SPAWN);
        let mut sched = SCHEDULER.lock();
        let sched = match sched.as_mut() {
            Some(s) => s,
            None => return 0,
        };
        sched.add_thread(thread)
    };
    // Debug output OUTSIDE the lock — serial I/O takes ~3ms at 115200 baud
    // and holding the lock that long starves CPU 0's reap_terminated.
    #[cfg(feature = "debug_verbose")]
    crate::serial_verbose_println!("  Spawned thread '{}' (TID={})", name, tid);
    emit_spawn_event(tid, name);
    tid
}

/// Spawn a kernel thread in Blocked state (not added to any ready queue).
/// The thread will NOT run until [`wake_thread`] is called.
pub fn spawn_blocked(entry: extern "C" fn(), priority: u8, name: &str) -> u32 {
    spawn_blocked_inner(entry, priority, name, WorkerStart::Normal, false)
}

/// The same for the child of a fork. Its program is loaded already and runs the
/// same system calls as further threads, so their smaller stack is enough.
/// Shells and build tools start and end many of these in a short time.
pub(crate) fn spawn_blocked_fork(entry: extern "C" fn(), priority: u8, name: &str) -> u32 {
    spawn_blocked_with(entry, priority, name, WorkerStart::Normal, false, Thread::new_worker)
}

/// The same for the first thread of a Windows program.
pub(crate) fn spawn_blocked_windows(entry: extern "C" fn(), priority: u8, name: &str) -> u32 {
    spawn_blocked_inner(entry, priority, name, WorkerStart::Normal, true)
}

fn spawn_blocked_inner(entry: extern "C" fn(), priority: u8, name: &str, start: WorkerStart, windows: bool) -> u32 {
    let build = if start == WorkerStart::Normal { Thread::new } else { Thread::new_worker };
    spawn_blocked_with(entry, priority, name, start, windows, build)
}

fn spawn_blocked_with(
    entry: extern "C" fn(),
    priority: u8,
    name: &str,
    start: WorkerStart,
    windows: bool,
    build: fn(extern "C" fn(), u8, &str) -> Option<Thread>,
) -> u32 {
    let priority = clamp_priority(priority, name);
    let tid = {
        // Allocate the Thread object BEFORE acquiring SCHEDULER — same
        // reasoning as spawn().
        let mut thread = match build_thread(build, entry, priority, name) {
            Some(thread) => thread,
            None => return 0,
        };
        if windows {
            thread.number_for_windows();
        }
        crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SPAWN_BLOCKED);
        let mut sched = SCHEDULER.lock();
        let sched = match sched.as_mut() {
            Some(s) => s,
            None => return 0,
        };
        if let Some(i) = sched.current_idx(get_cpu_id()) {
            let parent = &sched.threads[i];
            if !sched.admit_task(parent, true) { return 0; }
            thread.task_group = parent.task_group.clone();
            // Count the blocked child immediately, even before the loader
            // finishes installing its ABI and the rest of the credentials.
            thread.linux_identity.devices = parent.linux_identity.devices.clone();
            // No new thread or process may escape a sandbox.
            thread.limits = parent.limits.inherited();
        }
        thread.worker_start = start;
        let new_tid = sched.add_thread_blocked(thread);
        // Set parent_tid inside the same lock (avoids separate lock acquisition).
        let caller_tid = sched.per_cpu[get_cpu_id()].current_tid.unwrap_or(0);
        if caller_tid != 0 {
            // Inherit before the new process or worker can run. LXE clone
            // may subsequently provide a distinct CLONE_NEWNET binding.
            let network = sched.find_idx(caller_tid)
                .and_then(|i| sched.threads[i].linux_identity.network.clone());
            if let Some(t) = sched.thread_by_tid_mut(new_tid) {
                t.parent_tid = caller_tid;
                t.linux_identity.network = network;
            }
        }
        new_tid
    };
    // Debug output OUTSIDE the lock (serial I/O is slow).
    #[cfg(feature = "debug_verbose")]
    crate::serial_verbose_println!("  Spawned thread '{}' (TID={}, blocked)", name, tid);
    emit_spawn_event(tid, name);
    tid
}

/// Helper: emit EVT_PROCESS_SPAWNED with the thread name packed into u32 words.
fn emit_spawn_event(tid: u32, name: &str) {
    let name_bytes = name.as_bytes();
    let mut p2: u32 = 0;
    let mut p3: u32 = 0;
    let mut p4: u32 = 0;
    for i in 0..name_bytes.len().min(12) {
        let word = match i / 4 {
            0 => &mut p2,
            1 => &mut p3,
            _ => &mut p4,
        };
        *word |= (name_bytes[i] as u32) << ((i % 4) * 8);
    }
    crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
        crate::ipc::event_bus::EVT_PROCESS_SPAWNED,
        tid,
        p2,
        p3,
        p4,
    ));
}

impl super::Scheduler {
    pub(super) fn worker_parent_mask(&self, parent: usize, pd: crate::memory::address::PhysAddr) -> Option<u64> {
        let t = &self.threads[parent];
        (t.page_directory == Some(pd) && !t.retirement_requested()
            && t.state != ThreadState::Terminated).then_some(t.process_mask)
    }

    /// The launch record and all ABI-specific worker state are now valid.
    /// A pending exit overrides CREATE_SUSPENDED so the trampoline can retire.
    pub(super) fn finish_worker(&mut self, tid: u32, abort: bool) -> Option<usize> {
        let idx = self.find_idx(tid)?;
        let t = &mut self.threads[idx];
        if !t.worker_start.preparing() || t.state != ThreadState::Blocked {
            return None;
        }
        if abort && !t.retirement_requested() {
            t.linux_retire_requested = true;
            t.parent_tid = 0;
            t.retain_exit_status = false;
        }
        t.worker_start = if t.worker_start == WorkerStart::PreparingSuspended && !t.retirement_requested() {
            WorkerStart::Suspended
        } else {
            WorkerStart::Normal
        };
        self.wake_thread_inner(tid)
    }

    /// Let a worker run that was created suspended. Returns a CPU to notify.
    pub(super) fn start_suspended(&mut self, idx: usize) -> Option<usize> {
        let t = &mut self.threads[idx];
        if t.retirement_requested() {
            return None;
        }
        match t.worker_start {
            // A handle can become visible shortly before final publication.
            WorkerStart::PreparingSuspended => t.worker_start = WorkerStart::Preparing,
            WorkerStart::Suspended => {
                t.worker_start = WorkerStart::Normal;
                let tid = t.tid;
                return self.wake_thread_inner(tid);
            }
            _ => {}
        }
        None
    }
}

/// Let the first thread of a complete process run, or leave it for
/// ResumeThread.
pub(crate) fn start_windows_process(tid: u32, suspended: bool) {
    if suspended {
        let mut guard = SCHEDULER.lock();
        let thread = guard.as_mut().and_then(|s| s.find_idx(tid).map(|i| &mut s.threads[i]));
        if let Some(t) = thread.filter(|t| t.state == ThreadState::Blocked && !t.retirement_requested()) {
            t.worker_start = WorkerStart::Suspended;
            return;
        }
    }
    super::wake_thread(tid);
}

fn finish_worker(tid: u32, abort: bool) {
    let kick = SCHEDULER.lock().as_mut().and_then(|sched| sched.finish_worker(tid, abort));
    if let Some(cpu) = kick {
        super::lifecycle::kick_resched_cpu(cpu);
    }
}

pub(crate) fn publish_worker(tid: u32) {
    finish_worker(tid, false);
}

pub(crate) fn abort_worker(tid: u32) {
    finish_worker(tid, true);
}

/// Create a new thread within the same address space as the currently running thread.
pub fn create_thread_in_current_process(
    entry_rip: u64,
    user_rsp: u64,
    user_lr: u64,
    name: &str,
    priority: u8,
) -> u32 {
    let tid = prepare_thread_in_current_process(entry_rip, user_rsp, user_lr, name, priority, false);
    if tid != 0 {
        publish_worker(tid);
    }
    tid
}

/// Leave the child blocked so the caller can publish ABI-specific state
/// such as the Windows TEB and thread handle before its first instruction.
pub(crate) fn prepare_thread_in_current_process(
    entry_rip: u64,
    user_rsp: u64,
    user_lr: u64,
    name: &str,
    priority: u8,
    suspended: bool,
) -> u32 {
    let (
        pd,
        brk,
        parent_pri,
        parent_abi,
        parent_cwd,
        parent_caps,
        parent_app_id,
        parent_system_image,
        parent_uid,
        parent_gid,
        parent_pcid,
        parent_mmap_next,
        parent_fd_table,
        share_files,
    ) = {
        crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_CREATE_THREAD);
        let guard = SCHEDULER.lock();
        let cpu_id = get_cpu_id();
        let sched = match guard.as_ref() {
            Some(s) => s,
            None => return 0,
        };
        let current_tid = match sched.per_cpu[cpu_id].current_tid {
            Some(t) => t,
            None => return 0,
        };
        let idx = match sched.find_idx(current_tid) {
            Some(i) => i,
            None => return 0,
        };
        let thread = &sched.threads[idx];
        let pd = match thread.page_directory {
            Some(pd) => pd,
            None => return 0,
        };
        // WXE file handles are process-wide. Its sharing reservations are
        // keyed by (process, fd), so even a short-lived duplicate fd in a
        // worker can cause CloseHandle to release another thread's file.
        use crate::task::abi::AbiPersonality::{WindowsI386, WindowsX86_64};
        let share_files = matches!(thread.abi, WindowsI386 | WindowsX86_64);
        let fd_table = thread.fd_table.clone();
        (
            pd,
            thread.brk,
            thread.priority,
            thread.abi,
            thread.cwd,
            thread.capabilities,
            thread.app_id,
            thread.system_image,
            // A thread that runs as a caller does not pass that on.
            thread.home_identity().0,
            thread.home_identity().1,
            thread.pcid,
            thread.mmap_next,
            fd_table,
            share_files,
        )
    };

    let copied = if share_files {
        None
    } else {
        let Some(files) = InheritedFiles::fork() else { return 0 };
        Some(files)
    };
    let effective_pri = if priority == 0 { parent_pri } else { priority };
    let effective_pri = clamp_priority(effective_pri, name);
    let tid = spawn_blocked_inner(
        crate::task::loader::thread_create_trampoline,
        effective_pri,
        name,
        if suspended { WorkerStart::PreparingSuspended } else { WorkerStart::Preparing },
        share_files, // only for Windows
    );
    if tid == 0 {
        return 0;
    }

    if !crate::task::loader::store_pending_thread(tid, entry_rip, user_rsp, user_lr) {
        crate::serial_println!(
            "create_thread_in_current_process: pending-program table full for tid={}",
            tid
        );
        super::kill_thread(tid);
        return 0;
    }
    let fd_table_installed = {
        crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_CREATE_THREAD);
        let mut guard = SCHEDULER.lock();
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => return 0,
        };
        // The process mask may have changed while the new worker was
        // blocked without an address space. Join it under the same lock.
        let parent = sched.current_idx(get_cpu_id());
        let mask = parent.and_then(|i| sched.worker_parent_mask(i, pd));
        // Output of a worker goes where the output of its program goes.
        let (stdout_pipe, stdin_pipe, pty_id) = parent.map_or((0, 0, 0), |i| {
            let t = &sched.threads[i];
            (t.stdout_pipe, t.stdin_pipe, t.pty_id)
        });
        let generation = parent.map_or(0, |i| sched.threads[i].windows_generation);
        let eco = parent.and_then(|i| sched.threads[i].windows_process_eco);
        if let (Some(mask), Some(thread)) = (mask, sched.thread_by_tid_mut(tid).filter(|t| {
            t.state == ThreadState::Blocked && t.worker_start.preparing()
        })) {
            thread.process_mask = mask;
            if !parent_abi.is_linux() || thread.cpu_mask & mask == 0 { thread.cpu_mask = mask; }
            thread.cpu_mask &= mask;
            thread.page_directory = Some(pd);
            thread.pcid = parent_pcid; // Same address space = same PCID
            #[cfg(target_arch = "x86_64")]
            {
                thread.windows_generation = generation;
                thread.windows_process_eco = eco;
                thread.batch |= eco == Some(true);
                thread.context.set_page_table(pd.as_u64() | parent_pcid as u64);
            }
            #[cfg(target_arch = "aarch64")]
            thread.context.set_page_table(pd.as_u64());
            thread.context.checksum = thread.context.compute_checksum();
            thread.is_user = true;
            thread.brk = brk;
            thread.abi = parent_abi;
            thread.pd_shared = true;
            thread.stdout_pipe = stdout_pipe;
            thread.stdin_pipe = stdin_pipe;
            thread.pty_id = pty_id;
            thread.cwd = parent_cwd;
            thread.capabilities = parent_caps;
            thread.app_id = parent_app_id;
            thread.system_image = parent_system_image;
            thread.uid = parent_uid;
            thread.gid = parent_gid;
            thread.mmap_next = parent_mmap_next;
            thread.fd_table = copied.map_or(parent_fd_table, InheritedFiles::into_shared);
            true
        } else {
            false
        }
    };
    if !fd_table_installed {
        crate::task::loader::discard_pending_thread(tid);
        super::kill_thread(tid);
        return 0;
    }

    tid
}

/// Create a Linux ABI thread from clone()/clone3() inside the current address
/// space. The child resumes through the fork return trampoline so the syscall
/// returns twice: child sees RAX=0, parent sees the new TID. Returns a
/// blocked thread. The caller publishes CLONE_PARENT_SETTID before wakeup.
pub fn create_linux_clone_thread(
    regs: crate::task::loader::ForkChildRegs,
    user_gs_base: u64,
    clear_child_tid: u64,
    share_files: bool,
    share_fs: bool,
    share_sighand: bool,
) -> u32 {
    super::fpu::store_live();
    let (
        pd,
        parent_abi,
        brk,
        brk_start,
        parent_pri,
        parent_cwd,
        parent_rootfs,
        parent_exe,
        parent_caps,
        parent_app_id,
        parent_system_image,
        parent_uid,
        parent_gid,
        parent_linux_identity,
        parent_linux_real_uid,
        parent_linux_saved_uid,
        parent_linux_fs_uid,
        parent_linux_real_gid,
        parent_linux_saved_gid,
        parent_linux_fs_gid,
        parent_stdout_pipe,
        parent_stdin_pipe,
        parent_pty_id,
        parent_pcid,
        parent_mmap_next,
        parent_user_pages,
        parent_fd_table,
        parent_args,
        parent_name,
        parent_fpu_data,
    ) = {
        crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_CREATE_THREAD);
        let guard = SCHEDULER.lock();
        let cpu_id = get_cpu_id();
        let sched = match guard.as_ref() {
            Some(s) => s,
            None => return 0,
        };
        let current_tid = match sched.per_cpu[cpu_id].current_tid {
            Some(t) => t,
            None => return 0,
        };
        let idx = match sched.find_idx(current_tid) {
            Some(i) => i,
            None => return 0,
        };
        let thread = &sched.threads[idx];
        if thread.linux_retire_requested || !thread.abi.is_linux() {
            return 0;
        }
        let pd = match thread.page_directory {
            Some(pd) => pd,
            None => return 0,
        };
        let fd_table = thread.fd_table.clone();
        (
            pd,
            thread.abi,
            thread.brk,
            thread.brk_start,
            thread.priority,
            thread.cwd,
            thread.linux_rootfs,
            thread.linux_exe.clone(),
            thread.capabilities,
            thread.app_id,
            thread.system_image,
            thread.uid,
            thread.gid,
            if share_fs { thread.linux_identity.clone() } else { thread.linux_identity.forked() },
            thread.linux_real_uid,
            thread.linux_saved_uid,
            thread.linux_fs_uid,
            thread.linux_real_gid,
            thread.linux_saved_gid,
            thread.linux_fs_gid,
            thread.stdout_pipe,
            thread.stdin_pipe,
            thread.pty_id,
            thread.pcid,
            thread.mmap_next,
            thread.user_pages,
            fd_table,
            thread.args.clone(),
            thread.name,
            thread.fpu_state.data,
        )
    };

    let name_len = parent_name
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(parent_name.len());
    let name = core::str::from_utf8(&parent_name[..name_len]).unwrap_or("linux-thread");
    let priority = parent_pri.min(crate::task::abi::LINUX_MAX_USER_PRIORITY);
    // Build the child in private. Neither a deferred wake nor exit_group
    // may observe a partially initialized stack, FD table or fork frame.
    let Some(mut thread) = Thread::new_worker(
        crate::task::loader::fork_child_trampoline, clamp_priority(priority, name), name,
    ).and_then(alloc_thread_box) else {
        return 0;
    };
    thread.page_directory = Some(pd);
    thread.pcid = parent_pcid;
    thread
        .context
        .set_page_table(pd.as_u64() | parent_pcid as u64);
    thread.context.checksum = thread.context.compute_checksum();
    thread.is_user = true;
    thread.brk = brk;
    thread.brk_start = brk_start;
    thread.abi = parent_abi;
    thread.pd_shared = true;
    thread.cwd = parent_cwd;
    thread.linux_rootfs = parent_rootfs;
    thread.linux_exe = parent_exe;
    thread.capabilities = parent_caps;
    thread.app_id = parent_app_id;
    thread.system_image = parent_system_image;
    thread.uid = parent_uid;
    thread.gid = parent_gid;
    thread.linux_identity = parent_linux_identity;
    thread.linux_real_uid = parent_linux_real_uid;
    thread.linux_saved_uid = parent_linux_saved_uid;
    thread.linux_fs_uid = parent_linux_fs_uid;
    thread.linux_real_gid = parent_linux_real_gid;
    thread.linux_saved_gid = parent_linux_saved_gid;
    thread.linux_fs_gid = parent_linux_fs_gid;
    thread.stdout_pipe = parent_stdout_pipe;
    thread.stdin_pipe = parent_stdin_pipe;
    thread.pty_id = parent_pty_id;
    thread.mmap_next = parent_mmap_next;
    thread.user_pages = parent_user_pages;
    let copied = if share_files {
        None
    } else {
        let Some(files) = InheritedFiles::fork() else { return 0 };
        Some(files)
    };
    thread.args = parent_args;
    thread.fpu_state.data = parent_fpu_data;
    #[cfg(target_arch = "x86_64")]
    {
        thread.linux_fs_base = regs.fs_base;
    }
    thread.user_gs_base = user_gs_base;
    thread.pending_fork = Some(regs);
    thread.linux_clear_child_tid = clear_child_tid;

    let tid = {
        let mut guard = SCHEDULER.lock();
        if let Some(sched) = guard.as_mut() {
            let parent = sched.current_idx(get_cpu_id()).map(|i| &sched.threads[i]);
            if let Some(parent) = parent.filter(|t| {
                t.page_directory == Some(pd) && !t.linux_retire_requested
                    && t.state != crate::task::thread::ThreadState::Terminated
            }) {
                if !sched.admit_task(parent, true) { return 0; }
                // Refresh the snapshot if TSYNC ran during clone preparation.
                thread.linux_identity.filters = parent.linux_identity.filters.clone();
                thread.linux_identity.confined = parent.linux_identity.confined.clone();
                thread.linux_identity.no_new_privs |= parent.linux_identity.no_new_privs;
                thread.task_group = parent.task_group.clone();
                thread.linux_identity.devices = parent.linux_identity.devices.clone();
            // No new thread or process may escape a sandbox.
            thread.limits = parent.limits.inherited();
                thread.parent_tid = parent.tid;
                thread.batch = parent.batch;
                thread.linux_job = parent.linux_job;
                thread.linux_subreaper = parent.linux_subreaper;
                thread.fd_table = copied.map_or(parent_fd_table, InheritedFiles::into_shared);
                // Snapshot actions under the publication lock so a concurrent
                // rt_sigaction cannot miss a new CLONE_SIGHAND peer.
                thread.signals = parent.signals.clone();
                thread.signals.clear_pending(u64::MAX);
                thread.signals.altstack = (0, 0);
                let tid = sched.add_thread_blocked(thread);
                if !share_sighand {
                    if let Some(child) = sched.thread_by_tid_mut(tid) {
                        child.signals.disposition_group = tid;
                    }
                }
                Some(tid)
            } else {
                None
            }
        } else {
            None
        }
    };
    let Some(tid) = tid else { return 0 };
    emit_spawn_event(tid, name);
    tid
}

/// A snapshot for a new process. Standard streams may alias each other
/// or another inherited descriptor. Every destination owns one reference.
/// If loading fails before the blocked child is published, Drop releases it.
pub(crate) struct InheritedFiles(Option<alloc::boxed::Box<FdTable>>);

impl InheritedFiles {
    fn into_shared(mut self) -> alloc::sync::Arc<crate::sync::spinlock::Spinlock<FdTable>> {
        let files = self.0.take().expect("uninstalled descriptor table");
        alloc::sync::Arc::new(crate::sync::spinlock::Spinlock::new(*files))
    }

    /// Never acquire pipe, socket, event or PTY locks under the FD-table
    /// spinlock. Try the references after copying and verify that no close
    /// could have recycled one of their IDs. On conflict Drop releases only
    /// the references we actually acquired, including the VFS pins.
    fn snapshot(copy: impl Fn(&FdTable) -> Option<FdTable>) -> Option<Self> {
        // Bound retries for callers sharing a table under continuous churn.
        for _ in 0..32 {
            let mut epoch = 0;
            let mut files = crate::fs::vfs::snapshot_file_refs(|| {
                super::with_current_fd_table(|source| {
                    epoch = source.non_file_epoch;
                    copy(source)
                })?
            })?;
            let mut retained = true;
            for entry in &mut files.entries {
                if !matches!(entry.kind, FdKind::File { .. } | FdKind::None)
                    && !super::try_retain_fd_kind(entry.kind)
                {
                    entry.kind = FdKind::None;
                    retained = false;
                }
            }
            let candidate = Self(Some(alloc::boxed::Box::new(files)));
            if super::with_current_fd_table(|source| source.non_file_epoch == epoch)? {
                return retained.then_some(candidate);
            }
        }
        None
    }

    pub(super) fn fork() -> Option<Self> {
        Self::snapshot(|source| Some(source.clone()))
    }

    /// Map only the two explicitly supplied anonymous pipe ends for a
    /// native request worker. No unrelated inheritable files cross over.
    pub(crate) fn pipe_pair(input: u32, output: u32) -> Option<Self> {
        Self::snapshot(|source| {
            let reader = *source.get(input)?;
            let writer = *source.get(output)?;
            let FdKind::PipeRead { pipe_id: a } = reader.kind else { return None };
            let FdKind::PipeWrite { pipe_id: b } = writer.kind else { return None };
            if a == b || reader.flags.nonblock || writer.flags.nonblock {
                return None;
            }
            let mut files = FdTable::new();
            files.entries[0] = reader;
            files.entries[1] = writer;
            Some(files)
        })
    }

    /// These files of the caller for output and errors, held until the new
    /// program has them. The caller must have opened them for writing.
    pub(crate) fn outputs(wanted: [Option<u32>; 2]) -> Option<Self> {
        let files = Self::snapshot(|source| {
            let mut files = FdTable::new();
            for (fd, file) in (1u32..).zip(wanted) {
                let Some(file) = file else { continue };
                let kind = source.get(file)?.kind;
                if !matches!(kind, FdKind::File { .. }) || !files.alloc_at(fd, kind) {
                    return None;
                }
            }
            Some(files)
        })?;
        let held = files.output_files();
        (0..2).all(|i| held[i].is_some() == wanted[i].is_some()).then_some(files)
    }

    /// The same for output and errors of the caller itself, where they are files
    pub(crate) fn own_outputs() -> Option<Self> {
        Self::snapshot(|source| {
            let mut files = FdTable::new();
            for fd in [1, 2] {
                if let Some(FdKind::File { global_id }) = source.get(fd).map(|entry| entry.kind) {
                    files.alloc_at(fd, FdKind::File { global_id });
                }
            }
            let any = files.iter_open().next().is_some();
            any.then_some(files)
        })
    }

    /// Global numbers of the held output files that take writes. They are valid
    /// as long as `self` lives.
    pub(crate) fn output_files(&self) -> [Option<u32>; 2] {
        [1, 2].map(|fd| match self.0.as_ref()?.get(fd)?.kind {
            FdKind::File { global_id } => crate::fs::vfs::opened_for_writing(global_id).then_some(global_id),
            _ => None,
        })
    }

    /// `base` as descriptors 0 to 2, with files that somebody holds instead of
    /// output and errors
    pub(crate) fn with_outputs(base: [FdKind; 3], held: [Option<u32>; 2]) -> Self {
        let mut files = FdTable::new();
        for (fd, (kind, file)) in (0u32..).zip(base.into_iter().zip([None, held[0], held[1]])) {
            let file = file.map(|global_id| FdKind::File { global_id });
            let kind = file.filter(|file| super::try_retain_fd_kind(*file)).unwrap_or(kind);
            files.alloc_at(fd, kind);
        }
        Self(Some(alloc::boxed::Box::new(files)))
    }

    pub(crate) fn axe_has_storage(&self) -> bool {
        self.0.as_ref().is_some_and(|files| files.get(5).is_some() && files.get(6).is_some())
    }

    /// One reader for input, separate writers for video and notifications.
    /// No other parent descriptors cross the window launch boundary.
    pub(crate) fn axe_window(input: u32, frames: u32, channels: u64) -> Option<Self> {
        Self::snapshot(|source| {
            let input = *source.get(input)?;
            let frames = *source.get(frames)?;
            let notices = *source.get(channels as u32)?;
            let FdKind::PipeRead { pipe_id: a } = input.kind else { return None };
            let FdKind::PipeWrite { pipe_id: b } = frames.kind else { return None };
            let FdKind::PipeWrite { pipe_id: c } = notices.kind else { return None };
            if a == b || a == c || b == c || input.flags.nonblock
                || frames.flags.nonblock || notices.flags.nonblock {
                return None;
            }
            let mut files = FdTable::new();
            files.entries[0] = input;
            files.entries[3] = frames;
            files.entries[4] = notices;
            // Keep the original three-channel ABI when the high word is zero.
            // Additional read/write fds are each encoded as (fd + 1).
            if channels >> 32 != 0 {
                let restore = ((channels >> 32) as u16).checked_sub(1)? as u32;
                let save = ((channels >> 48) as u16).checked_sub(1)? as u32;
                let reader = *source.get(restore)?;
                let writer = *source.get(save)?;
                let FdKind::PipeRead { pipe_id: d } = reader.kind else { return None };
                let FdKind::PipeWrite { pipe_id: e } = writer.kind else { return None };
                if [a,b,c].contains(&d) || [a,b,c,d].contains(&e)
                    || reader.flags.nonblock || writer.flags.nonblock { return None; }
                files.entries[5] = reader;
                files.entries[6] = writer;
            }
            if !files.alloc_at(1, FdKind::Tty) || !files.alloc_at(2, FdKind::Tty) {
                return None;
            }
            Some(files)
        })
    }

    /// Stands for a stream that is no descriptor. Its slot stays occupied.
    pub(crate) const CONSOLE: u32 = u32::MAX;

    pub(crate) fn capture(streams: [u32; 3], selected: Option<&[u64]>) -> Option<Self> {
        Self::snapshot(|source| {
            let mut files = FdTable::new();
            for (dst, src) in streams.into_iter().enumerate() {
                if src == Self::CONSOLE {
                    if !files.alloc_at(dst as u32, FdKind::Tty) {
                        return None;
                    }
                    continue;
                }
                if selected.is_some_and(|list| !list.contains(&(src as u64))) {
                    // A default console slot must not copy a redirected
                    // parent descriptor outside the explicit handle list.
                    if src as usize != dst || !files.alloc_at(src, FdKind::Tty) {
                        return None;
                    }
                    continue;
                }
                let entry = *source.get(src)?;
                if entry.flags.cloexec {
                    return None;
                }
                files.entries[dst] = entry;
            }
            if let Some(list) = selected {
                for &fd in list {
                    let entry = *source.get(fd as u32)?;
                    if entry.flags.cloexec || !files.ensure_slot(fd as usize) {
                        return None;
                    }
                    if fd >= 3 {
                        files.entries[fd as usize] = entry;
                    }
                }
                return Some(files);
            }
            if !files.ensure_slot(source.entries.len().saturating_sub(1)) {
                return None;
            }
            for (dst, src) in files.entries.iter_mut().zip(&source.entries).skip(3) {
                if !src.flags.cloexec {
                    *dst = *src;
                }
            }
            Some(files)
        })
    }

    /// The new blocked thread initially has only its terminal slots.
    pub(crate) fn install(mut self, tid: u32) {
        if let Some(files) = self.0.take() {
            super::set_thread_fd_table(tid, *files);
        }
    }
}

impl Drop for InheritedFiles {
    fn drop(&mut self) {
        if let Some(files) = &self.0 {
            for entry in files.iter_open() {
                super::lifecycle::release_fd_kind(&entry.kind);
            }
        }
    }
}
