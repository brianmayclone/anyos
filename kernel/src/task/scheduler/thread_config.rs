//! Thread configuration: user info, arch mode, page directory, brk, mmap,
//! args, cwd, stdout/stdin pipes.

use super::{get_cpu_id, store_per_cpu_name, SCHEDULER};
use crate::fs::fd_table::FdKind;
use crate::memory::address::PhysAddr;
use crate::task::abi::AbiPersonality;
use crate::task::thread::{LinuxJob, Thread, ThreadState};

/// Configure a thread as a user process.
pub fn set_thread_user_info(tid: u32, pd: PhysAddr, brk: u64) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.page_directory = Some(pd);
        #[cfg(target_arch = "x86_64")]
        {
            thread.pcid = crate::memory::virtual_mem::allocate_pcid();
            let pcid = thread.pcid as u64;
            thread.context.set_page_table(pd.as_u64() | pcid);
        }
        #[cfg(target_arch = "aarch64")]
        thread.context.set_page_table(pd.as_u64());
        thread.context.checksum = thread.context.compute_checksum();
        thread.is_user = true;
        thread.brk = brk;
        thread.brk_start = brk;
        // Reserve fd 0/1/2 so pipe()/open() start at fd 3.
        let stdio = if thread.pty_id != 0 {
            FdKind::PtySlave {
                pty_id: thread.pty_id,
            }
        } else {
            FdKind::Tty
        };
        {
            let mut fdt = thread.fd_table.lock();
            fdt.alloc_at(0, stdio);
            fdt.alloc_at(1, stdio);
            fdt.alloc_at(2, stdio);
        }
    }
}

/// Give the current kernel thread its own view of the lower half. The kernel
/// half is shared. The page directory must stay valid while the thread runs.
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_kernel_thread_page_table(pd: PhysAddr) {
    // Only with the guard does this thread stay on its CPU, until CR3 matches.
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let Some(sched) = guard.as_mut() else { return };
    let Some(idx) = sched.current_idx(cpu_id) else { return };
    let thread = &mut sched.threads[idx];
    if thread.is_user || thread.page_directory.is_some() {
        return;
    }
    thread.context.set_page_table(pd.as_u64());
    thread.context.checksum = thread.context.compute_checksum();
    unsafe {
        core::arch::asm!("mov cr3, {}", in(reg) pd.as_u64(), options(nostack, preserves_flags));
    }
}

/// Let the current kernel thread see the memory of the program whose thread `tid` waits
/// for it. As `retiring_pd` the address space stays until this thread has left it or has
/// ended and is off its processor, and this thread's processor gets the requests to
/// forget pages. Answers the page table it had, or none if the program is gone.
#[cfg(target_arch = "x86_64")]
pub(crate) fn visit_address_space(tid: u32, pd: PhysAddr) -> Option<u64> {
    // Only with the guard does this thread stay on its CPU, until CR3 matches.
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let sched = guard.as_mut()?;
    let host = &sched.threads[sched.find_idx(tid)?];
    // A page directory that was released can belong to a new program.
    if host.page_directory != Some(pd) || host.state == ThreadState::Terminated {
        return None;
    }
    // With the tag of the program, for which others mark what has to be forgotten
    let table = host.context.get_page_table() & !(1 << 63);
    let idx = sched.current_idx(cpu_id)?;
    let thread = &mut sched.threads[idx];
    if thread.is_user || thread.page_directory.is_some() || thread.retiring_pd.is_some() {
        return None;
    }
    let former = thread.context.get_page_table();
    thread.retiring_pd = Some(pd);
    load_page_table(thread, table);
    Some(former)
}

/// The end of `visit_address_space`, with what it has answered
#[cfg(target_arch = "x86_64")]
pub(crate) fn leave_address_space(former: u64) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let Some(sched) = guard.as_mut() else { return };
    let Some(idx) = sched.current_idx(cpu_id) else { return };
    let thread = &mut sched.threads[idx];
    if thread.is_user || thread.page_directory.is_some() {
        return;
    }
    load_page_table(thread, former);
    thread.retiring_pd = None;
}

/// For the current thread, with the guard of the scheduler. Loading without bit 63
/// forgets what this processor knew under the same tag.
#[cfg(target_arch = "x86_64")]
fn load_page_table(thread: &mut Thread, table: u64) {
    thread.context.set_page_table(table);
    thread.context.checksum = thread.context.compute_checksum();
    unsafe {
        core::arch::asm!("mov cr3, {}", in(reg) table & !(1u64 << 63), options(nostack, preserves_flags));
    }
}

/// Whether the thread `tid` is still there with this address space
#[cfg(target_arch = "x86_64")]
pub(crate) fn has_address_space(tid: u32, pd: PhysAddr) -> bool {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return false };
    let thread = sched.find_idx(tid).map(|i| &sched.threads[i]);
    thread.is_some_and(|t| t.page_directory == Some(pd) && t.state != ThreadState::Terminated)
}

/// The object that stands for this thread in a Windows driver. Drivers read it
/// from the block of the processor and tell by it who holds their locks. Zero for
/// none. Answers the former one.
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_driver_thread(object: u64) -> u64 {
    // Only with the guard does this thread stay on its CPU.
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let Some(sched) = guard.as_mut() else { return 0 };
    let Some(idx) = sched.current_idx(cpu_id) else { return 0 };
    let former = core::mem::replace(&mut sched.threads[idx].driver_thread, object);
    crate::arch::x86::syscall_msr::set_nt_thread(cpu_id, object);
    former
}

/// The CPU goes on with this thread. Interrupts are off until it does.
pub(super) fn publish_next(cpu: usize, thread: Option<&Thread>) {
    super::affinity::publish(cpu, thread);
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86::syscall_msr::set_nt_thread(cpu, thread.map_or(0, |t| t.driver_thread));
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (cpu, thread.map(|t| t.driver_thread));
}

/// Set the ABI personality for a thread.
pub fn set_thread_abi(tid: u32, abi: AbiPersonality) {
    let cpu_id = get_cpu_id();
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(idx) = sched.find_idx(tid) {
        // Fork inherits the parent's session. A native launcher anchors
        // the initial group, so its Linux child can start a new session.
        if abi.is_linux() && sched.threads[idx].linux_job.pgid == 0 {
            let parent = sched.threads[idx].parent_tid;
            let leader = if parent == 0 { tid } else { parent };
            sched.threads[idx].batch = sched.find_idx(parent).is_some_and(|p| sched.threads[p].batch);
            let mut job = sched.find_idx(parent).map(|p| sched.threads[p].linux_job)
                .filter(|job| job.pgid != 0)
                .unwrap_or(LinuxJob { pgid: leader, sid: leader, ..LinuxJob::default() });
            job.execed = false;
            sched.threads[idx].linux_job = job;
        }
        let thread = &mut sched.threads[idx];
        // Shared memory of Mac programs takes a descriptor for each piece. What
        // such a program starts besides others of its kind has the usual limit.
        let mac = abi == AbiPersonality::MacX86_64;
        if mac || thread.abi == AbiPersonality::MacX86_64 {
            let mut table = thread.fd_table.lock();
            // A limit that a Mac program chose for another one of its kind stays.
            // All other programs start with the usual limit.
            if !mac {
                table.limit = table.hard_limit.min(crate::fs::fd_table::MAX_FDS);
            } else if table.limit == crate::fs::fd_table::MAX_FDS {
                table.limit = table.hard_limit;
            }
        }
        thread.abi = abi;
        if abi.is_linux() {
            thread.linux_identity.init_fs();
        }
        if abi.is_linux()
            && thread.priority > crate::task::abi::LINUX_MAX_USER_PRIORITY
        {
            crate::serial_verbose_println!(
                "lxe priority: clamp tid={} {} -> {}",
                tid,
                thread.priority,
                crate::task::abi::LINUX_MAX_USER_PRIORITY
            );
            thread.priority = crate::task::abi::LINUX_MAX_USER_PRIORITY;
        }
    }
    // If we just retagged the thread currently running on THIS CPU, refresh the
    // lock-free per-CPU cache so the next syscall dispatches under the new ABI
    // immediately, without waiting for a context switch to repopulate it.
    let is_current = match sched.current_idx(cpu_id) {
        Some(idx) => sched.threads[idx].tid == tid,
        None => false,
    };
    if is_current {
        super::store_per_cpu_abi(cpu_id, abi);
    }
}

/// Get the current thread's ABI personality.
///
/// This is the hottest branch in syscall dispatch.  The fast path is lock-free
/// but TID-validated: it trusts the per-CPU ABI cache only when the cached owner
/// matches the thread currently running on this CPU and stays stable for the
/// whole read.  On a miss we fall back to the scheduler lock and refresh the
/// cache while interrupts are still disabled, so the next syscall is cheap.
pub fn current_thread_abi() -> AbiPersonality {
    let flags = crate::arch::hal::save_and_disable_interrupts();
    let cpu_id = get_cpu_id();

    if let Some(abi) = super::load_per_cpu_abi_validated(cpu_id) {
        crate::arch::hal::restore_interrupt_state(flags);
        return abi;
    }

    let abi = {
        let guard = SCHEDULER.lock();
        if let Some(sched) = guard.as_ref() {
            if let Some(idx) = sched.current_idx(cpu_id) {
                sched.threads[idx].abi
            } else {
                AbiPersonality::AnyOs
            }
        } else {
            AbiPersonality::AnyOs
        }
    };
    super::store_per_cpu_abi(cpu_id, abi);
    crate::arch::hal::restore_interrupt_state(flags);
    abi
}

pub fn set_thread_linux_exe(tid: u32, exe: alloc::sync::Arc<str>) {
    let old = {
        let mut guard = SCHEDULER.lock();
        let Some(sched) = guard.as_mut() else { return };
        let Some(idx) = sched.find_idx(tid) else { return };
        sched.threads[idx].linux_exe.replace(exe)
    };
    drop(old);
}

pub fn thread_linux_exe(tid: u32) -> Option<alloc::sync::Arc<str>> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sched.threads[sched.find_idx(tid)?].linux_exe.clone()
}

/// Set the lxe rootfs used by Linux ABI path translation.
pub fn set_thread_linux_rootfs(tid: u32, rootfs: &str) {
    let cpu_id = get_cpu_id();
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        let bytes = rootfs.as_bytes();
        let len = bytes.len().min(511);
        thread.linux_rootfs = [0u8; 512];
        thread.linux_rootfs[..len].copy_from_slice(&bytes[..len]);
    }
    // If we just changed the rootfs of the thread running on THIS CPU, refresh
    // the lock-free per-CPU cache so the next path syscall sees the new prefix
    // without waiting for a context switch.
    if let Some(idx) = sched.current_idx(cpu_id) {
        if sched.threads[idx].tid == tid {
            let t = &sched.threads[idx];
            super::store_per_cpu_linux_rootfs(cpu_id, t.abi, &t.linux_rootfs);
        }
    }
}

/// Copy the current thread's lxe rootfs into `buf`.
///
/// NOTE: reverted to the lock-based read (see `current_thread_abi` above for
/// why the lock-free per-CPU cache read was unsafe without TID validation).
pub fn current_thread_linux_rootfs(buf: &mut [u8]) -> usize {
    // Fast path: lock-free per-CPU rootfs cache. It is refreshed on every
    // context switch (store_per_cpu_linux_rootfs in update_per_cpu_name) and
    // whenever the running thread retargets its rootfs. Reading it with
    // interrupts disabled pins us to the current CPU and the thread currently
    // running on it — ourselves — so the cached value is authoritative and no
    // scheduler lock is needed. Same lock-free pattern as current_thread_abi().
    // This matters because path translation calls this on EVERY filesystem
    // syscall (openat/stat/access/...); the global IRQ-off scheduler spinlock
    // here serialized all LXE file I/O against scheduling on every CPU.
    let flags = crate::arch::hal::save_and_disable_interrupts();
    let cpu_id = get_cpu_id();
    let len = super::load_per_cpu_linux_rootfs(cpu_id, buf);
    crate::arch::hal::restore_interrupt_state(flags);
    if len > 0 {
        return len;
    }

    // Slow path: cache reports no Linux rootfs (non-Linux thread, or rootfs
    // genuinely unset). Confirm under the lock so behavior is unchanged.
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            let rootfs = &sched.threads[idx].linux_rootfs;
            let len = rootfs.iter().position(|&b| b == 0).unwrap_or(512);
            let copy_len = len.min(buf.len());
            buf[..copy_len].copy_from_slice(&rootfs[..copy_len]);
            return copy_len;
        }
    }
    0
}

/// Set the current Linux thread's x86_64 FS base.
pub fn set_thread_linux_fs_base(tid: u32, fs_base: u64) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.linux_fs_base = fs_base;
    }
}

/// Set the current Linux thread's x86_64 FS base.
pub fn set_current_thread_linux_fs_base(fs_base: u64) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].linux_fs_base = fs_base;
        }
    }
}

/// Read the current scheduler-selected thread's Linux FS base.
pub fn current_thread_linux_fs_base() -> u64 {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].linux_fs_base;
        }
    }
    0
}

// Keep the Windows-facing names for WXE callers.
pub use current_thread_user_gs_base as current_thread_windows_gs_base;
pub use set_thread_user_gs_base as set_thread_windows_gs_base;

/// The user GS base holds a Windows TEB or an i386 Linux TLS block.
pub fn set_thread_user_gs_base(tid: u32, gs_base: u64) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.user_gs_base = gs_base;
    }
}

/// Read the user GS base of the running thread.
pub fn current_thread_user_gs_base() -> u64 {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].user_gs_base;
        }
    }
    0
}

/// Set the Linux clear_child_tid pointer for a thread.
pub fn set_thread_linux_clear_child_tid(tid: u32, clear_child_tid: u64) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.linux_clear_child_tid = clear_child_tid;
    }
}

/// Return the previous user pointer. Never walk the list under SCHEDULER.
pub(crate) fn swap_linux_robust_list(head: u64) -> u64 {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return 0 };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return 0 };
    core::mem::replace(&mut sched.threads[me].linux_robust_list, head)
}

pub(crate) enum RobustList {
    Missing,
    Denied,
    Head(u64),
}

/// A task can always inspect its own group. Do not expose a foreign ABI's
/// pointers, another rootfs or a task that has withdrawn dump permission.
pub(crate) fn linux_robust_list(tid: u32) -> RobustList {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return RobustList::Missing };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return RobustList::Missing };
    let Some(index) = sched.find_idx(tid) else { return RobustList::Missing };
    let caller = &sched.threads[me];
    let target = &sched.threads[index];
    if !target.abi.is_linux() || target.state == ThreadState::Terminated {
        return RobustList::Missing;
    }
    if me != index && caller.page_directory != target.page_directory {
        if caller.abi != target.abi || !target.linux_identity.dumpable
            || caller.linux_rootfs != target.linux_rootfs
            || caller.linux_identity.scope.as_deref().map(core::ptr::from_ref)
                != target.linux_identity.scope.as_deref().map(core::ptr::from_ref)
            || [target.linux_real_uid, target.uid, target.linux_saved_uid] != [caller.linux_real_uid; 3]
            || [target.linux_real_gid, target.gid, target.linux_saved_gid] != [caller.linux_real_gid; 3]
            || target.linux_identity.permitted & !caller.linux_identity.permitted != 0
        {
            return RobustList::Denied;
        }
    }
    RobustList::Head(target.linux_robust_list)
}

/// Set the current Linux thread's clear_child_tid pointer.
pub fn set_current_thread_linux_clear_child_tid(clear_child_tid: u64) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].linux_clear_child_tid = clear_child_tid;
        }
    }
}

/// Read the current Linux thread's clear_child_tid pointer.
pub fn current_thread_linux_clear_child_tid() -> u64 {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].linux_clear_child_tid;
        }
    }
    0
}

/// Get the current thread's page directory.
pub fn current_thread_page_directory() -> Option<PhysAddr> {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].page_directory;
        }
    }
    None
}

/// Return the page-table value the current thread should actually run with.
///
/// On x86_64 this includes the PCID bits stored in the saved context. Using the
/// bare PML4 physical address after execve would make the process run as PCID 0;
/// with no-flush context switches that can leave stale translations from another
/// address space visible under the same PCID.
#[cfg(target_arch = "x86_64")]
pub fn current_thread_context_page_table() -> Option<u64> {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return Some(sched.threads[idx].context.get_page_table());
        }
    }
    None
}

#[cfg(not(target_arch = "x86_64"))]
pub fn current_thread_context_page_table() -> Option<u64> {
    current_thread_page_directory().map(|pd| pd.as_u64())
}

/// Get the page directory for a thread by TID.
pub fn thread_page_directory(tid: u32) -> Option<PhysAddr> {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.find_idx(tid) {
            return sched.threads[idx].page_directory;
        }
    }
    None
}

/// Check if the current thread has a shared page directory.
pub fn current_thread_pd_shared() -> bool {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].pd_shared;
        }
    }
    false
}

/// Linux getpid identifies the thread group. gettid still identifies the caller.
pub use self::process_leader_tid as linux_process_id;

/// The task that owns the current address space, including for nested workers.
pub fn process_leader_tid() -> u32 {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return 0 };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return 0 };
    leader_tid(sched, idx)
}

/// getppid reports the parent *process* even if a worker forked the
/// child. Keep parent_tid itself intact for per-task death signals.
pub(crate) fn linux_parent_process_id() -> u32 {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return 0 };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return 0 };
    let Some(leader) = sched.find_idx(leader_tid(sched, me)) else { return 0 };
    let Some(parent) = sched.find_idx(sched.threads[leader].parent_tid) else { return 0 };
    leader_tid(sched, parent)
}

pub(super) fn leader_tid(sched: &super::Scheduler, idx: usize) -> u32 {
    let me = &sched.threads[idx];
    if me.pd_shared && me.page_directory.is_some() {
        if let Some(leader) = sched.threads.iter().find(|t| {
            t.page_directory == me.page_directory && !t.pd_shared
        }) {
            return leader.tid;
        }
    }
    me.tid
}

/// The native ID of every task that leads its process.
pub(crate) fn process_ids() -> alloc::vec::Vec<u32> {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return alloc::vec::Vec::new() };
    sched.threads.iter().enumerate()
        .filter(|(i, t)| t.state != ThreadState::Terminated && leader_tid(sched, *i) == t.tid)
        .map(|(_, t)| t.tid)
        .collect()
}

/// What /proc shows about the process of a task, with native IDs.
pub(crate) struct ProcessOf {
    pub leader: u32,
    pub parent: u32,
    pub threads: usize,
    pub job: Option<LinuxJob>,
}

pub(crate) fn process_of(tid: u32) -> Option<ProcessOf> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let idx = sched.find_idx(tid)?;
    let leader = leader_tid(sched, idx);
    let first = &sched.threads[sched.find_idx(leader)?];
    let threads = match sched.threads[idx].page_directory {
        None => 1,
        space => sched.threads.iter()
            .filter(|t| t.page_directory == space && t.state != ThreadState::Terminated)
            .count().max(1),
    };
    Some(ProcessOf {
        leader,
        parent: sched.find_idx(first.parent_tid).map_or(0, |parent| leader_tid(sched, parent)),
        threads,
        job: first.abi.is_linux().then_some(first.linux_job),
    })
}

/// Capture the native TGID and credentials in one scheduler snapshot.
/// SO_PEERCRED uses effective IDs. For explicit SCM_CREDENTIALS the
/// requested IDs must belong to this task and be mapped in its namespace.
/// Translate the verified native IDs only when the receiver reads them.
pub(crate) fn linux_socket_credentials(claim: Option<[u32; 3]>) -> Option<(u32, u16, u16)> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let idx = sched.current_idx(get_cpu_id())?;
    let me = &sched.threads[idx];
    let pid = leader_tid(sched, idx);
    let Some([claimed_pid, uid, gid]) = claim else {
        return Some((pid, me.uid, me.gid));
    };
    let visible_pid = if me.linux_identity.is_init(pid) { 1 } else { pid };
    let uid = me.linux_identity.native(true, uid)?;
    let gid = me.linux_identity.native(false, gid)?;
    if claimed_pid != visible_pid
        || ![me.linux_real_uid, me.uid, me.linux_saved_uid].contains(&uid)
        || ![me.linux_real_gid, me.gid, me.linux_saved_gid].contains(&gid)
    {
        return None;
    }
    Some((pid, uid, gid))
}

/// IPC namespace and effective user of a Linux process that descends from
/// the calling thread.
pub(crate) fn linux_child_ipc(process: u32) -> Option<(u32, u16)> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let caller = sched.threads[sched.current_idx(get_cpu_id())?].tid;
    let idx = sched.find_idx(process)?;
    if !sched.threads[idx].abi.is_linux() || sched.threads[idx].state == ThreadState::Terminated {
        return None;
    }
    let mut at = Some(idx);
    for _ in 0..16 {
        let parent = sched.threads[at?].parent_tid;
        if parent == caller {
            let t = &sched.threads[idx];
            return Some((crate::syscall::linux::objects::ipc_space(&t.linux_identity), t.uid));
        }
        at = sched.find_idx(parent);
    }
    None
}

pub(crate) fn linux_job(tid: u32) -> Option<LinuxJob> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let t = &sched.threads[sched.find_idx(tid)?];
    (t.abi.is_linux() && t.state != ThreadState::Terminated).then_some(t.linux_job)
}

/// A group lives as long as any member. Its leader can be gone, or be the
/// native launcher that started the first Linux process.
pub(crate) fn linux_group_exists(pgid: u32) -> bool {
    let guard = SCHEDULER.lock();
    pgid != 0 && guard.as_ref().is_some_and(|sched| sched.threads.iter().any(|t| {
        t.linux_job.pgid == pgid && t.abi.is_linux() && t.state != ThreadState::Terminated
    }))
}

/// Next live process of a group with a TID above `after`, as far as the
/// caller can see it. Walking by TID needs no allocation under the lock.
pub(crate) fn linux_group_next(pgid: u32, after: u32) -> Option<u32> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let me = &sched.threads[sched.current_idx(get_cpu_id())?];
    sched.threads.iter().filter(|t| {
        t.tid > after && t.linux_job.pgid == pgid && t.abi.is_linux() && !t.pd_shared
            && t.state != ThreadState::Terminated
            && me.linux_identity.pids.as_ref()
                .is_none_or(|ns| ns.contains(t.linux_identity.pids.as_deref()))
    }).map(|t| t.tid).min()
}

pub(crate) enum LinuxJobError {
    Missing,
    Denied,
    Executed,
}

/// None creates a session. Some(group) changes group within the same
/// session. Check membership and publish to every sibling atomically.
pub(crate) fn linux_change_job(pid: u32, group: Option<u32>) -> Result<(), LinuxJobError> {
    use LinuxJobError::*;
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut().ok_or(Missing)?;
    let me = &sched.threads[sched.current_idx(get_cpu_id()).ok_or(Missing)?];
    let target = &sched.threads[sched.find_idx(pid).ok_or(Missing)?];
    if target.pd_shared || !target.abi.is_linux() || target.state == ThreadState::Terminated {
        return Err(Missing);
    }
    let pd = target.page_directory.ok_or(Missing)?;
    let mut job = target.linux_job;
    if Some(pd) != me.page_directory {
        let parent = sched.find_idx(target.parent_tid).ok_or(Missing)?;
        if group.is_none() || sched.threads[parent].page_directory != me.page_directory {
            return Err(Missing);
        }
        if job.sid != me.linux_job.sid { return Err(Denied); }
        if job.execed { return Err(Executed); }
    }
    let exists = |pgid, sid: Option<u32>| sched.threads.iter().any(|t| {
        t.state != ThreadState::Terminated && t.linux_job.pgid == pgid
            && sid.is_none_or(|sid| sid == t.linux_job.sid)
    });
    if let Some(pgid) = group {
        if job.sid == pid || (pgid != pid && !exists(pgid, Some(job.sid))) {
            return Err(Denied);
        }
        job.pgid = pgid;
    } else {
        if exists(pid, None) { return Err(Denied); }
        job.pgid = pid;
        job.sid = pid;
        job.detached = true;
    }
    for t in sched.threads.iter_mut().filter(|t| t.page_directory == Some(pd)) {
        t.linux_job = job;
    }
    Ok(())
}

/// Check if any OTHER live thread shares the same page directory.
pub fn has_live_pd_siblings() -> bool {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_HAS_LIVE_PD_SIBS);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            let tid = sched.threads[idx].tid;
            if let Some(pd) = sched.threads[idx].page_directory {
                return sched.threads.iter().any(|t| {
                    t.tid != tid
                        && t.page_directory == Some(pd)
                        && t.state != ThreadState::Terminated
                });
            }
        }
    }
    false
}

/// Return a logical CPU mask for CPUs currently running threads that share the
/// current thread's page directory. The calling CPU may be present in the mask;
/// x86 TLB shootdown code skips it because local invalidation already happened.
pub fn current_pd_active_cpu_mask() -> u64 {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let Some(sched) = guard.as_ref() else {
        return 0;
    };
    let Some(idx) = sched.current_idx(cpu_id) else {
        return 0;
    };
    // The caller itself may have been ended from outside in the meantime.
    let Some(pd) = sched.threads[idx].page_directory.or(sched.threads[idx].retiring_pd) else {
        return 0;
    };

    let mut mask = 0u64;
    for cpu in 0..crate::arch::hal::cpu_count() {
        let Some(tid) = sched.per_cpu[cpu].current_tid else {
            continue;
        };
        let Some(tidx) = sched.find_idx(tid) else {
            continue;
        };
        let thread = &sched.threads[tidx];
        // A thread that was ended runs on until its processor notices.
        if thread.page_directory.or(thread.retiring_pd) == Some(pd) {
            mask |= 1u64 << cpu;
        }
    }
    mask
}

/// Atomically get all info needed for sys_exit.
pub fn current_exit_info() -> (u32, Option<PhysAddr>, bool) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_CURRENT_EXIT_INFO);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            let tid = sched.threads[idx].tid;
            let pd = sched.threads[idx].page_directory;
            let pd_shared = sched.threads[idx].pd_shared;
            let has_siblings = if let Some(pd_addr) = pd {
                pd_shared
                    || sched.threads.iter().any(|t| {
                        t.tid != tid
                            && t.page_directory == Some(pd_addr)
                            && t.state != ThreadState::Terminated
                    })
            } else {
                false
            };
            let can_destroy = pd.is_some() && !pd_shared && !has_siblings;
            return (tid, pd, can_destroy);
        }
    }
    (0, None, false)
}

/// Get the current thread's program break.
pub fn current_thread_brk() -> u64 {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_BRK);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].brk;
        }
    }
    0
}

/// Get the lowest legal program break for the current process image.
pub fn current_thread_brk_start() -> u64 {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_BRK);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].brk_start;
        }
    }
    0
}

/// Set the current thread's program break, syncing across sibling threads.
pub fn set_current_thread_brk(brk: u64) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_BRK);
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].brk = brk;
            if let Some(pd) = sched.threads[idx].page_directory {
                let current_tid = sched.threads[idx].tid;
                for thread in sched.threads.iter_mut() {
                    if thread.tid != current_tid && thread.page_directory == Some(pd) {
                        thread.brk = brk;
                    }
                }
            }
        }
    }
}

/// Set the initial/minimum program break for a thread.
pub fn set_thread_brk_start(tid: u32, brk_start: u64) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_BRK);
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
            thread.brk_start = brk_start;
        }
    }
}

/// Return the current thread's mmap bump pointer.
pub fn current_thread_mmap_next() -> u64 {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_MMAP);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].mmap_next;
        }
    }
    0
}

/// Set the current thread's mmap bump pointer, syncing across sibling threads.
pub fn set_current_thread_mmap_next(val: u64) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_MMAP);
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].mmap_next = val;
            if let Some(pd) = sched.threads[idx].page_directory {
                let current_tid = sched.threads[idx].tid;
                for thread in sched.threads.iter_mut() {
                    if thread.tid != current_tid && thread.page_directory == Some(pd) {
                        thread.mmap_next = val;
                    }
                }
            }
        }
    }
}

/// Set thread args.
pub fn set_thread_args(tid: u32, args: &str) {
    // Allocated before and freed after the lock.
    let mut args = Some(alloc::sync::Arc::<str>::from(args));
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_ARGS);
    let mut guard = SCHEDULER.lock();
    if let Some(thread) = guard.as_mut().and_then(|s| s.threads.iter_mut().find(|t| t.tid == tid)) {
        core::mem::swap(&mut thread.args, &mut args);
    }
    drop(guard);
}

/// Set thread name.
pub fn set_thread_name(tid: u32, name: &str) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_ARGS);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        let bytes = name.as_bytes();
        let len = bytes.len().min(31);
        thread.name[..len].copy_from_slice(&bytes[..len]);
        thread.name[len] = 0;
        let name = thread.name;
        // A running thread reads its name from the copy of its processor, which
        // otherwise changes only when the thread is chosen again.
        for (cpu, per_cpu) in sched.per_cpu.iter().enumerate() {
            if per_cpu.current_tid == Some(tid) {
                store_per_cpu_name(cpu, &name);
            }
        }
    }
}

/// The command line of the current thread.
pub fn current_thread_args() -> Option<alloc::sync::Arc<str>> {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sched.threads[sched.current_idx(get_cpu_id())?].args.clone()
}

/// The command line of a thread. The arguments of a Linux program end with a
/// zero byte each once it has replaced another one.
pub fn thread_args(tid: u32) -> Option<alloc::sync::Arc<str>> {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sched.threads[sched.find_idx(tid)?].args.clone()
}

/// User and group that a thread acts for.
pub fn thread_owner(tid: u32) -> Option<(u16, u16)> {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = &sched.threads[sched.find_idx(tid)?];
    Some((thread.uid, thread.gid))
}

/// Set the current working directory for a thread. Linux tasks made with
/// CLONE_FS, such as all threads of a program, have one folder together. A
/// folder that does not fit is replaced by one that cannot exist: shortened it
/// would be another one, and relative names would mean the files there.
pub fn set_thread_cwd(tid: u32, cwd: &str) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_CWD);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    let Some(changed) = sched.threads.iter().position(|t| t.tid == tid) else { return };
    let fits = cwd.len() < crate::task::thread::CWD_ROOM;
    let bytes = if fits { cwd.as_bytes() } else { b"/\x01no folder" };
    let len = bytes.len();
    let shared = sched.threads[changed].linux_identity.fs_sharers();
    for (i, thread) in sched.threads.iter_mut().enumerate() {
        if i == changed || (shared.is_some() && thread.linux_identity.fs_sharers() == shared) {
            thread.cwd[..len].copy_from_slice(&bytes[..len]);
            thread.cwd[len] = 0;
        }
    }
}

/// Whether a program works in a folder that `folder` selects, or is a Linux
/// program that `file` selects.
#[cfg(target_arch = "x86_64")]
pub(crate) fn any_program_in(folder: impl Fn(&str) -> bool, file: impl Fn(&str) -> bool) -> bool {
    let guard = SCHEDULER.lock();
    guard.as_ref().is_some_and(|sched| {
        sched.threads.iter().filter(|t| t.state != ThreadState::Terminated).any(|t| {
            let len = t.cwd.iter().position(|&b| b == 0).unwrap_or(t.cwd.len());
            core::str::from_utf8(&t.cwd[..len]).is_ok_and(&folder) || t.linux_exe.as_deref().is_some_and(&file)
        })
    })
}

/// Get the current working directory for the running thread.
pub fn current_thread_cwd(buf: &mut [u8]) -> usize {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            let cwd = &sched.threads[idx].cwd;
            let len = cwd.iter().position(|&b| b == 0).unwrap_or(512);
            let copy_len = len.min(buf.len());
            buf[..copy_len].copy_from_slice(&cwd[..copy_len]);
            return copy_len;
        }
    }
    0
}

/// Set the stdout pipe for a thread.
pub fn set_thread_stdout_pipe(tid: u32, pipe_id: u32) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_PIPE);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    // A pipe passed on by the caller still belongs to the caller.
    let caller = sched.current_idx(get_cpu_id()).map(|i| sched.threads[i].stdout_pipe);
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.stdout_pipe = pipe_id;
        thread.owns_stdout = caller != Some(pipe_id);
    }
}

/// Stdout and stdin pipe that end with thread `tid`, 0 for none. The input
/// goes on to another program that reads it, like a child that is still there.
/// Without one, those who write into it learn that nobody reads any more.
pub(super) fn end_stdio_pipes(tid: u32) -> (u32, u32) {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return (0, 0) };
    let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) else { return (0, 0) };
    let output = if thread.owns_stdout { thread.stdout_pipe } else { 0 };
    let input = core::mem::take(&mut thread.stdin_pipe);
    if !core::mem::take(&mut thread.owns_stdin) || input == 0 {
        return (output, 0);
    }
    let heir = sched.threads.iter_mut().find(|t| t.stdin_pipe == input && t.state != ThreadState::Terminated);
    if let Some(heir) = heir {
        heir.owns_stdin = true;
        return (output, 0);
    }
    for writer in sched.threads.iter_mut().filter(|t| t.stdout_pipe == input) {
        writer.stdout_pipe = crate::ipc::pipe::UNREAD;
    }
    (output, input)
}

/// Get the current thread's stdout pipe.
pub fn current_thread_stdout_pipe() -> u32 {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].stdout_pipe;
        }
    }
    0
}

/// Set the stdin pipe for a thread.
pub fn set_thread_stdin_pipe(tid: u32, pipe_id: u32) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_PIPE);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    // A pipe passed on by the caller still belongs to the caller.
    let caller = sched.current_idx(get_cpu_id()).map(|i| sched.threads[i].stdin_pipe);
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.stdin_pipe = pipe_id;
        thread.owns_stdin = caller != Some(pipe_id);
    }
}

/// Get the current thread's stdin pipe.
pub fn current_thread_stdin_pipe() -> u32 {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].stdin_pipe;
        }
    }
    0
}

/// Attach a PTY slave to fd 0/1/2 for a thread. A redirected descriptor keeps
/// the plain output pipe.
pub fn attach_thread_pty(tid: u32, pty_id: u32) {
    if pty_id == 0 {
        return;
    }
    // Takes the terminal lock, so before the scheduler lock.
    let stdio = crate::ipc::pty::stdio(pty_id);
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_PIPE);
    let mut replaced = [None; 3];
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.pty_id = pty_id;
        let mut fdt = thread.fd_table.lock();
        for (fd, kind) in stdio.into_iter().enumerate() {
            replaced[fd] = fdt.close(fd as u32);
            fdt.alloc_at(fd as u32, kind);
        }
    }
    drop(guard);
    // Inherited descriptors own references. Releasing them can wake a peer
    // and take the scheduler lock again.
    for kind in replaced.iter().flatten() {
        super::lifecycle::release_fd_kind(kind);
    }
}

/// `FdKind::Tty` of the current thread is a plain pipe: it was started with
/// byte streams, or the descriptor is redirected.
pub fn current_tty_is_stream() -> bool {
    current_thread_stdin_pipe() != 0 && current_thread_stdout_pipe() != 0
}

/// Record a PTY id without rewriting the fd table (used after fork fd cloning).
pub fn set_thread_pty_id(tid: u32, pty_id: u32) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.pty_id = pty_id;
    }
}

/// The PTY id of any thread, or 0 without a PTY.
pub fn thread_pty_id(tid: u32) -> u32 {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.threads.iter().find(|t| t.tid == tid)).map_or(0, |t| t.pty_id)
}

/// Get the current thread's PTY id, or 0 if it has no PTY.
pub fn current_thread_pty_id() -> u32 {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_ref() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            return sched.threads[idx].pty_id;
        }
    }
    0
}

/// Only report processes in this launch's controller tree. Never take
/// hierarchy or policy locks while holding the scheduler lock.
pub(crate) fn device_membership(tid: u32) -> Option<crate::task::device_groups::Membership> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let me = sched.threads[sched.current_idx(get_cpu_id())?].linux_identity.devices.as_ref()?;
    let target = sched.threads[sched.find_idx(tid)?].linux_identity.devices.as_ref()?;
    me.same_tree(target).then(|| target.clone())
}

pub(crate) fn device_members(id: u32, tasks: bool) -> alloc::vec::Vec<u32> {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return alloc::vec::Vec::new() };
    sched.threads.iter().enumerate().filter(|(i, t)| {
        t.state != crate::task::thread::ThreadState::Terminated
            && t.linux_identity.devices.as_ref().is_some_and(|m| m.devices.group.id == id || m.service.group.id == id || m.pids.group.id == id || m.cpuacct.group.id == id || m.cpu.group.id == id)
            && (tasks || leader_tid(sched, *i) == t.tid)
    }).map(|(_, t)| t.tid).collect()
}

pub(crate) fn move_device_group(tid: u32, dst: crate::task::device_groups::Member, task: bool) -> bool {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(caller) = sched.current_idx(get_cpu_id()) else { return false };
    let me = &sched.threads[caller];
    if !me.linux_identity.may_admin_mounts(me.uid as u32) || me.linux_identity.scope.is_some()
        || !me.linux_identity.devices.as_ref().is_some_and(|m| m.owns(&dst) && m.devices.group.root()
            && (!m.cpu.same_tree(&dst) || m.cpu.group.root())
            && (!m.pids.same_tree(&dst) || m.pids.group.root()))
    {
        return false;
    }
    let Some(i) = sched.find_idx(tid) else { return false };
    let Some(pd) = sched.threads[i].page_directory else { return false };
    if !sched.threads[i].linux_identity.devices.as_ref().is_some_and(|m| m.owns(&dst)) {
        return false;
    }
    for t in &mut sched.threads {
        if t.page_directory == Some(pd) && (!task || t.tid == tid) && t.abi.is_linux() {
            let Some(m) = t.linux_identity.devices.as_mut() else { continue };
            if m.devices.same_tree(&dst) {
                m.devices = dst.clone();
            } else if m.service.same_tree(&dst) {
                m.service = dst.clone();
            } else if m.pids.same_tree(&dst) {
                m.pids = dst.clone();
            } else if m.cpuacct.same_tree(&dst) {
                m.cpuacct = dst.clone();
            } else if m.cpu.same_tree(&dst) {
                m.cpu = dst.clone();
            }
        }
    }
    true
}
