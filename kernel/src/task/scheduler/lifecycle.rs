//! Thread lifecycle: exit, kill, fault recovery.

use super::deferred::DEFERRED_PD_DESTROY;
use super::{
    clear_per_cpu_name, close_all_fds_for_thread, force_unlock_scheduler, get_cpu_id,
    is_scheduler_locked_by_cpu, schedule, update_per_cpu_name, PER_CPU_CURRENT_TID,
    PER_CPU_FPU_OWNER, PER_CPU_FPU_PTR, PER_CPU_HAS_THREAD, PER_CPU_IDLE_STACK_TOP,
    PER_CPU_IS_USER, PER_CPU_STACK_BOTTOM, PER_CPU_STACK_TOP, SCHEDULER,
};
use crate::memory::address::PhysAddr;
use crate::sync::spinlock::SpinlockGuard;
use crate::task::cleanup::{Cleanup, Retirement};
use crate::task::context::CpuContext;
use crate::task::thread::ThreadState;
use core::sync::atomic::Ordering;

#[inline]
fn safe_cpu_id(cpu_id: usize) -> usize {
    if cpu_id < super::MAX_CPUS {
        cpu_id
    } else {
        crate::serial_verbose_println!(
            "  WARN: scheduler lifecycle saw invalid CPU{}; using CPU0 recovery path",
            cpu_id
        );
        0
    }
}

#[inline]
pub(super) fn kick_resched_cpu(cpu: usize) {
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86::smp::resched_cpu(cpu);
    #[cfg(target_arch = "aarch64")]
    crate::arch::hal::send_ipi(cpu, 1);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let _ = cpu;
}

/// Notify remote victims and waiters only after releasing SCHEDULER.
fn kick_after_exit(mut cpus: u64, waiter: Option<usize>) {
    if let Some(cpu) = waiter {
        cpus |= 1u64 << cpu;
    }
    while cpus != 0 {
        kick_resched_cpu(cpus.trailing_zeros() as usize);
        cpus &= cpus - 1;
    }
}

/// Wait until no ended thread is on another processor. The interrupt that
/// takes it away arrives a little later, and until then it goes on in the
/// kernel. Interrupts have to be on, the other side may need an answer.
fn wait_for_ended_threads() {
    let running = || {
        let guard = SCHEDULER.lock();
        let own = get_cpu_id();
        guard.as_ref().is_some_and(|sched| {
            sched.per_cpu.iter().enumerate().any(|(cpu, state)| {
                cpu != own && state.current_tid.and_then(|tid| sched.find_idx(tid)).is_some_and(|i| {
                    sched.threads[i].state == ThreadState::Terminated && !sched.threads[i].is_idle
                })
            })
        })
    };
    let start = crate::arch::hal::timer_current_ticks();
    let limit = (200 * crate::arch::hal::timer_frequency_hz() / 1000) as u32;
    while running() {
        if crate::arch::hal::timer_current_ticks().wrapping_sub(start) > limit {
            crate::serial_println!("scheduler: an ended thread does not leave its processor");
            return;
        }
        for _ in 0..200 { core::hint::spin_loop(); }
    }
}

/// End the descendants of a program that is about to end itself, between two
/// file accesses. Afterwards its own end needs no care.
fn end_children_calmly(tid: u32) {
    let calm = crate::fs::vfs::calm();
    let (count, kicks) = {
        let mut guard = SCHEDULER.lock();
        let Some(sched) = guard.as_mut() else { return };
        let Some(idx) = sched.find_idx(tid) else { return };
        if !sched.has_abrupt_descendants(idx) {
            return;
        }
        let adopter = sched.linux_adopter(idx);
        let signal_kicks = sched.linux_parent_death(idx, None);
        sched.adopt_linux_processes(idx, adopter);
        let ended = sched.terminate_children(idx, crate::arch::hal::timer_current_ticks());
        (ended.count, ended.kicks | signal_kicks)
    };
    kick_after_exit(kicks, None);
    wait_for_ended_threads();
    drop(calm);
    if count != 0 {
        crate::serial_println!("  T{} ends, cascade-killed {} child thread(s)", tid, count);
    }
}

/// End the other threads of a program that has crashed in its own code,
/// between two file accesses. `try_exit_current` then finds only the caller.
/// It cannot wait, so it must not end threads that are inside the kernel.
#[cfg(target_arch = "x86_64")]
pub(crate) fn end_siblings_calmly(code: u32) {
    let tid = super::accessors::current_tid();
    let has_siblings = |sched: &super::Scheduler| {
        let idx = sched.find_idx(tid)?;
        let pd = sched.owned_pd(idx)?;
        (0..sched.threads.len()).any(|i| i != idx && sched.owned_pd(i) == Some(pd)).then_some(pd)
    };
    if SCHEDULER.lock().as_ref().and_then(has_siblings).is_none() {
        return;
    }
    let calm = crate::fs::vfs::calm();
    let kicks = {
        let mut guard = SCHEDULER.lock();
        let Some(sched) = guard.as_mut() else { return };
        let Some(pd) = has_siblings(sched) else { return };
        terminate_same_pd_threads_for_fault(sched, pd, tid, code, crate::arch::hal::timer_current_ticks());
        sched.per_cpu.iter().enumerate().fold(0, |kicks, (cpu, state)| {
            let ended = state.current_tid.and_then(|tid| sched.find_idx(tid))
                .is_some_and(|i| sched.threads[i].state == ThreadState::Terminated);
            kicks | (ended as u64) << cpu
        })
    };
    kick_after_exit(kicks, None);
    wait_for_ended_threads();
    drop(calm);
}

fn prepare_idle_recovery_context<F>(
    cpu_id: usize,
    mut update_sched: F,
) -> (u64, Option<*const CpuContext>)
where
    F: FnMut(&mut super::Scheduler),
{
    let cpu_id = safe_cpu_id(cpu_id);
    let mut idle_stack_top: u64 = 0;
    let mut idle_ctx: Option<*const CpuContext> = None;

    if let Some(mut guard) = SCHEDULER.try_lock() {
        if let Some(ref mut sched) = *guard {
            update_sched(sched);

            let idx = sched.ensure_idle_thread(cpu_id);
            let idle_tid = sched.idle_tid[cpu_id];
            let kstack_top = sched.threads[idx].kernel_stack_top();
            let kstack_bottom = sched.threads[idx].kernel_stack_bottom();
            crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, kstack_top);
            idle_stack_top = kstack_top;
            sched.per_cpu[cpu_id].current_tid = Some(idle_tid);
            sched.per_cpu[cpu_id].current_idx = Some(idx);
            sched.threads[idx].state.set(ThreadState::Running);
            PER_CPU_CURRENT_TID[cpu_id].store(idle_tid, Ordering::Relaxed);
            PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
            PER_CPU_IS_USER[cpu_id].store(false, Ordering::Relaxed);
            PER_CPU_STACK_BOTTOM[cpu_id].store(kstack_bottom, Ordering::Relaxed);
            PER_CPU_STACK_TOP[cpu_id].store(kstack_top, Ordering::Relaxed);
            PER_CPU_FPU_PTR[cpu_id].store(
                sched.threads[idx].fpu_state.data.as_ptr() as u64,
                Ordering::Relaxed,
            );
            idle_ctx = Some(&sched.threads[idx].context as *const CpuContext);
        }
    } else {
        let idle_st = PER_CPU_IDLE_STACK_TOP[cpu_id].load(Ordering::Relaxed);
        if super::is_stack_address(idle_st) {
            crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, idle_st);
            idle_stack_top = idle_st;
        }
    }

    (idle_stack_top, idle_ctx)
}

fn enter_idle_recovery(
    cpu_id: usize,
    idle_stack_top: u64,
    idle_ctx: Option<*const CpuContext>,
) -> ! {
    let cpu_id = safe_cpu_id(cpu_id);
    if idle_ctx.is_none() {
        PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
        PER_CPU_IS_USER[cpu_id].store(false, Ordering::Relaxed);
        PER_CPU_CURRENT_TID[cpu_id].store(0, Ordering::Relaxed);
        clear_per_cpu_name(cpu_id);
    }

    if idle_ctx.is_some() {
        // Fault recovery must not rely on the normal context_switch path.
        // By the time we arrive here we already redirected the scheduler's
        // current_tid/current_idx to the per-CPU idle thread, updated TSS.RSP0,
        // and switched back to the kernel page table. A direct jump onto the
        // idle stack is enough to let timer interrupts resume normal
        // scheduling, while avoiding a second fragile register/stack restore
        // from a context that may have been corrupted by the fault.
        PER_CPU_FPU_OWNER[cpu_id].store(0, Ordering::Relaxed);
        crate::arch::hal::fpu_set_trap();
    }

    #[cfg(target_arch = "x86_64")]
    crate::arch::x86::idt::finish_fault_recovery(cpu_id);
    if super::is_stack_address(idle_stack_top) {
        unsafe {
            #[cfg(target_arch = "x86_64")]
            core::arch::asm!(
                "mov rsp, {0}", "sti", "2: hlt", "jmp 2b",
                in(reg) idle_stack_top, options(noreturn)
            );
            #[cfg(target_arch = "aarch64")]
            core::arch::asm!(
                "mov sp, {0}",
                "msr daifclr, #0xf",
                "2: wfi",
                "b 2b",
                in(reg) idle_stack_top, options(noreturn)
            );
        }
    } else {
        crate::arch::hal::enable_interrupts();
        loop {
            crate::arch::hal::halt();
        }
    }
}

pub(crate) fn release_fd_kind(kind: &crate::fs::fd_table::FdKind) {
    use crate::fs::fd_table::FdKind;
    match kind {
        FdKind::File { global_id } => crate::fs::vfs::decref(*global_id),
        FdKind::PipeRead { pipe_id } => crate::ipc::anon_pipe::decref_read(*pipe_id),
        FdKind::PipeWrite { pipe_id } => crate::ipc::anon_pipe::decref_write(*pipe_id),
        FdKind::PipeReadWrite { pipe_id } => crate::ipc::anon_pipe::decref_duplex(*pipe_id),
        FdKind::UnixPty { end } => { end.decref(); }
        FdKind::LinuxProc { file, pid, .. } => crate::syscall::linux::release_proc_fd(*file, *pid),
        FdKind::LinuxPath { id } => crate::syscall::linux::path_decref(*id),
        FdKind::LinuxEvent { id } => crate::syscall::linux::event_decref(*id),
        FdKind::LinuxSocket { socket_id } => crate::syscall::linux::socket_decref(*socket_id),
        FdKind::Tty
        | FdKind::PtySlave { .. }
        | FdKind::LinuxFramebuffer { .. }
        | FdKind::None => {}
    }
}

pub(super) fn cleanup_thread_resources(tid: u32) {
    #[cfg(target_arch = "x86_64")]
    crate::task::debug::debugger_gone(tid);
    crate::ipc::shared_memory::owner_exited(tid);
    crate::fs::vfs::enter::thread_gone(tid);
    crate::ipc::pipe::cancel_wait(tid);
    crate::ipc::anon_pipe::cancel_wait(tid);
    crate::syscall::linux::cancel_futex_wait(tid);
    crate::syscall::windows::waits::forget(tid);
    crate::syscall::linux::cancel_semaphore_wait(tid);
    // Pipeline stages: the downstream reader sees EOF once this writer is gone.
    let (out_pipe, in_pipe) = super::thread_config::end_stdio_pipes(tid);
    if out_pipe != 0 {
        crate::ipc::pipe::set_eof(out_pipe);
    }
    // Writers feeding this thread's stdin must stop waiting for buffer space.
    if in_pipe != 0 {
        crate::ipc::pipe::set_reader_gone(in_pipe);
    }
    let closed = close_all_fds_for_thread(tid);
    for kind in closed.iter().map(|entry| &entry.kind) {
        release_fd_kind(kind);
    }
    crate::net::tcp::cleanup_for_thread(tid);
    crate::net::udp::cleanup_for_thread(tid);
    crate::net::avm::cleanup_for_thread(tid);
    #[cfg(target_arch = "x86_64")]
    crate::drivers::usb::gamepad::cleanup_for_thread(tid);
    #[cfg(target_arch = "x86_64")]
    crate::drivers::usb::guest::cleanup_for_thread(tid);
    #[cfg(target_arch = "x86_64")]
    crate::syscall::handlers::capture::exit(tid);
    crate::drivers::audio::mixer::close_channels_for_pid(tid);
}

/// Only the winner of a concurrent group exit/exec may commit its new
/// image. The reaper always owns final destruction of the previous PD.
pub fn terminate_exec_siblings(current_tid: u32, old_pd: PhysAddr) -> bool {
    terminate_linux_siblings(current_tid, old_pd, None)
}

/// Called after exec has loaded its replacement page table. A sibling
/// can still be finishing a syscall on the previous address space.
pub fn retire_exec_pd(pd: PhysAddr) {
    DEFERRED_PD_DESTROY.lock().push(pd, 0);
}

/// Linux exit_group may be called by a worker. Publish its status under
/// the thread-group leader's PID so wait4 and SIGCHLD observe the process.
pub use exit_process_group as exit_linux_group;

/// Retire all peers in this address space, including the leader when a
/// Windows or Linux worker initiated process exit. Only the winner returns
/// to publish the process status. Peers unwind at a safe user boundary.
pub fn exit_process_group(code: u32) {
    let (tid, pd, _) = super::current_exit_info();
    if let Some(pd) = pd {
        if !terminate_linux_siblings(tid, pd, Some(code)) {
            #[cfg(target_arch = "x86_64")]
            super::stop_retired_user_thread();
        }
    }
}

impl super::Scheduler {
    /// Keep a normal Linux orphan inside the LXE lifetime boundary. A PID
    /// namespace cannot outlive its init, nor can a guest outlive its host.
    pub(super) fn linux_adopter(&self, parent: usize) -> Option<u32> {
        let exiting = &self.threads[parent];
        if !exiting.abi.is_linux() || exiting.linux_identity.is_init(exiting.tid) {
            return None;
        }
        let adopter = &self.threads[self.find_idx(exiting.parent_tid)?];
        (adopter.abi.is_linux() && adopter.state != ThreadState::Terminated
            && !adopter.linux_retire_requested).then_some(adopter.tid)
    }

    /// Reparent distinct Linux processes, never threads sharing the dying
    /// address space. The native supervisor and namespace init stay boundaries.
    fn adopt_linux_processes(&mut self, parent: usize, adopter: Option<u32>) {
        let Some(new_parent) = adopter else { return };
        let tid = self.threads[parent].tid;
        let old_pd = self.threads[parent].page_directory;
        let init = self.find_idx(new_parent).is_some_and(|i| self.threads[i].linux_identity.is_init(new_parent));
        for child in &mut self.threads {
            if child.parent_tid == tid && child.page_directory != old_pd
                && child.abi.is_linux() && !child.pd_shared
                && !child.linux_retire_requested && child.state != ThreadState::Terminated
            {
                child.parent_tid = new_parent;
                // Under Linux the init process would collect it at once. The new
                // parent does not know it and never asks, only an init does.
                child.unwatched_helper = !init;
                if child.exit_waiter_tid == Some(tid) {
                    child.exit_waiter_tid = None;
                }
            }
        }
    }

    /// Leave a crashed process waitable by its Linux parent, which sees the
    /// signal and not an exit code. Browsers restart helpers based on this.
    /// The native supervisor keeps receiving the plain 128 + signal value.
    fn publish_linux_crash(&mut self, idx: usize, code: u32) -> bool {
        let child = &self.threads[idx];
        if !child.abi.is_linux() || child.pd_shared || !(129..=159).contains(&code) {
            return false;
        }
        let (tid, uid, sig) = (child.tid, child.linux_real_uid as u32, code - 128);
        let Some(parent) = self.find_idx(child.parent_tid) else { return false };
        let target = &mut self.threads[parent];
        if !target.abi.is_linux() || target.state == ThreadState::Terminated
            || target.linux_retire_requested
        {
            return false;
        }
        super::signals::queue_signal(target, crate::ipc::signal::SIGCHLD,
            crate::ipc::signal::SignalInfo { code: 2, pid: tid, uid, status: sig, value: 0 }); // CLD_KILLED
        self.threads[idx].exit_code = Some(super::linux_signal_exit(sig));
        true
    }

    /// Keep the raw fault status only for a native parent that registered
    /// before the fault. The ordinary wait paths consume it exactly once.
    fn native_crash_waited(&self, idx: usize) -> bool {
        use crate::task::abi::AbiPersonality::AnyOs;
        let child = &self.threads[idx];
        let parent = child.parent_tid;
        if !child.is_user || child.abi != AnyOs || child.pd_shared || child.unwatched_helper
            || parent == 0 || (child.parent_poll_tid != parent && child.exit_waiter_tid != Some(parent))
        {
            return false;
        }
        self.find_idx(parent).is_some_and(|i| {
            let t = &self.threads[i];
            t.is_user && t.abi == AnyOs && t.state != ThreadState::Terminated
        })
    }

    fn detach_crashed(&mut self, idx: usize) {
        let thread = &mut self.threads[idx];
        thread.exit_waiter_tid = None;
        thread.retain_exit_status = false;
        thread.parent_poll_tid = 0;
        thread.parent_tid = 0;
    }

    fn report_crash(&mut self, idx: usize, code: u32) {
        let waiter = self.threads[idx].exit_waiter_tid;
        if self.publish_linux_crash(idx, code) || self.native_crash_waited(idx) {
            if let Some(waiter) = waiter {
                self.wake_thread_inner(waiter);
            }
        } else {
            self.detach_crashed(idx);
        }
    }

    /// Whether the end of this thread ends others where they stand. Linux
    /// threads leave the kernel first or get another parent.
    fn has_abrupt_descendants(&self, root: usize) -> bool {
        let me = &self.threads[root];
        // Children of a Linux thread belong to its process.
        if me.retirement_requested() || (me.pd_shared && me.abi.is_linux())
            || !self.threads.iter().any(|t| t.parent_tid == me.tid)
        {
            return false;
        }
        self.threads.iter().any(|t| {
            if t.state == ThreadState::Terminated || t.abi.is_linux() || t.is_idle || t.tid == me.tid {
                return false;
            }
            let mut parent = t.parent_tid;
            for _ in 0..self.threads.len() {
                if parent == me.tid {
                    return true;
                }
                let Some(next) = self.find_idx(parent).filter(|_| parent != 0) else { return false };
                parent = self.threads[next].parent_tid;
            }
            false
        })
    }

    /// A retiring sibling keeps its address space alive for the reaper,
    /// but ownership of teardown has already transferred to the winner.
    fn owned_pd(&self, idx: usize) -> Option<PhysAddr> {
        let t = &self.threads[idx];
        t.page_directory.filter(|_| !t.linux_retire_requested)
    }

    pub(super) fn last_pd_to_retire(&self, idx: usize) -> Option<PhysAddr> {
        let pd = self.owned_pd(idx)?;
        let other_owner = self.threads.iter().any(|t| {
            t.tid != self.threads[idx].tid
                && t.page_directory == Some(pd)
                && t.state != ThreadState::Terminated
                && !t.linux_retire_requested
        });
        (!other_owner).then_some(pd)
    }

    /// Takes the address space from a thread that has just been ended. Returned
    /// is one that the caller has to free, because it was its own.
    /// The end of any other thread can end the caller too, at any moment after
    /// the lock is released: the watcher of the desktop ends the whole session.
    /// So the reaper gets an order for everything that remains to be done.
    pub(super) fn detach_ended(&mut self, idx: usize, own: bool, code: u32, abi_tag: u32) -> Option<PhysAddr> {
        let last = self.last_pd_to_retire(idx);
        let thread = &mut self.threads[idx];
        if thread.page_directory.is_some() {
            if thread.pd_shared {
                thread.parent_tid = 0;
                thread.retain_exit_status = false;
            }
            thread.retiring_pd = thread.page_directory.take();
        }
        if own {
            return last;
        }
        let destroy = last.map(|pd| pd.as_u64());
        thread.cleanup.request(crate::task::cleanup::Cleanup::Killed { destroy, code, abi_tag });
        None
    }

    /// Serialize group ownership with both another exec and clone publication.
    /// Keep siblings schedulable: a sleeping thread may own a mutex, a DMA
    /// completion buffer or an unfinished descriptor operation. Only the
    /// thread itself can unwind those before it detaches its PD.
    pub(super) fn request_linux_retirement(
        &mut self,
        owner: u32,
        pd: PhysAddr,
        group_code: Option<u32>,
    ) -> Option<(u64, u64)> {
        let caller = &self.threads[self.find_idx(owner)?];
        if caller.retirement_requested() || caller.state == ThreadState::Terminated
            || caller.page_directory != Some(pd)
        {
            return None;
        }
        let mut running = 0u64;
        let mut wake = if group_code.is_some() && caller.abi.is_linux() {
            self.adopt_linux_worker_children(pd)
        } else {
            0
        };
        for idx in 0..self.threads.len() {
            let t = &self.threads[idx];
            if t.tid == owner || t.page_directory != Some(pd) || t.is_idle
                || self.is_idle_tid(t.tid) || t.state == ThreadState::Terminated
                || t.linux_retire_requested
            {
                continue;
            }

            let thread = &mut self.threads[idx];
            thread.linux_retire_requested = true;
            thread.exit_code = Some(group_code.unwrap_or(9));
            // Keep the leader waitable until it reaches its own exit. All
            // other siblings must be excluded from cascade termination.
            if group_code.is_none() || thread.pd_shared {
                thread.retain_exit_status = false;
                thread.parent_tid = 0;
            }
            self.wake_for_retirement(idx, &mut running, &mut wake);
        }
        Some((running, wake))
    }

    fn wake_for_retirement(&mut self, idx: usize, running: &mut u64, wake: &mut u64) {
        let tid = self.threads[idx].tid;
        for (cpu_id, cpu) in self.per_cpu.iter().enumerate() {
            if cpu.current_tid == Some(tid) {
                *running |= 1 << cpu_id;
            }
        }
        match self.threads[idx].state.get() {
            ThreadState::Blocked => {
                if let Some(cpu) = self.wake_thread_inner(tid) {
                    *wake |= 1 << cpu;
                }
            }
            ThreadState::Stopped => self.resume_stopped_thread(idx),
            _ => {}
        }
    }

    /// Keep a PE leader schedulable through in-flight syscalls and descriptor
    /// cleanup. Its final close can yield with a disk writeback guard held.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn request_windows_exit(&mut self, idx: usize, code: u32) -> Option<(u64, u64)> {
        let target = &self.threads[idx];
        if target.is_idle || self.is_idle_tid(target.tid) {
            return None;
        }
        if target.retirement_requested() || target.state == ThreadState::Terminated {
            return Some((0, 0));
        }
        let (mut running, mut wake) =
            self.request_linux_retirement(target.tid, target.page_directory?, Some(code))?;
        self.threads[idx].windows_exit_requested = Some(code);
        self.threads[idx].exit_code = Some(code);
        self.wake_for_retirement(idx, &mut running, &mut wake);
        Some((running, wake))
    }

    /// End the Linux process of task `idx` once every thread has left the
    /// kernel. Dropping a task inside a system call would leave its locks
    /// held forever, for example the one of the root filesystem.
    /// `gone` is exiting itself and cannot finish the process.
    #[cfg(target_arch = "x86_64")]
    fn request_linux_kill(&mut self, idx: usize, gone: Option<usize>, code: u32, kicks: &mut u64) -> bool {
        let task = &self.threads[idx];
        if !task.abi.is_linux() || task.state == ThreadState::Terminated {
            return false;
        }
        if task.retirement_requested() {
            return true;
        }
        let Some(pd) = task.page_directory else { return false };
        // The leader publishes the status. It may have ended before its workers.
        let owner = self.threads.iter().enumerate().position(|(i, t)| {
            Some(i) != gone && t.page_directory == Some(pd) && !t.pd_shared
                && t.state != ThreadState::Terminated
        }).unwrap_or(idx);
        if self.threads[owner].retirement_requested() {
            return true;
        }
        // Interrupt waits that only look for signals.
        super::signals::queue_signal(&mut self.threads[owner],
            crate::ipc::signal::SIGKILL, crate::ipc::signal::SignalInfo::empty());
        let Some((running, wake)) = self.request_windows_exit(owner, code) else { return false };
        if running != 0 {
            super::RETIRE_USER_CPUS.fetch_or(running, Ordering::Release);
        }
        *kicks |= running | wake;
        true
    }

    #[cfg(not(target_arch = "x86_64"))]
    fn request_linux_kill(&mut self, _: usize, _: Option<usize>, _: u32, _: &mut u64) -> bool {
        false
    }

    /// Cascade from `root` to a live Linux task. Nobody collects its status.
    /// False leaves the task to the caller.
    pub(super) fn unwind_linux_child(&mut self, root: usize, idx: usize, kicks: &mut u64) -> bool {
        if !self.request_linux_kill(idx, Some(root), 9, kicks) {
            return false;
        }
        self.threads[idx].parent_tid = 0;
        self.threads[idx].retain_exit_status = false;
        true
    }
}

/// SIGKILL for a live Linux process other than the caller's. False if the
/// target needs `kill_thread`. A native caller also ends all descendants.
pub(crate) fn kill_linux_process(tid: u32) -> bool {
    let mut kicks = 0;
    {
        let mut guard = SCHEDULER.lock();
        let Some(sched) = guard.as_mut() else { return false };
        let Some(idx) = sched.find_idx(tid) else { return false };
        let Some(caller) = sched.current_idx(get_cpu_id()) else { return false };
        if sched.threads[caller].page_directory == sched.threads[idx].page_directory
            || !sched.request_linux_kill(idx, None, super::linux_signal_exit(9), &mut kicks)
        {
            return false;
        }
        if !sched.threads[caller].abi.is_linux() {
            let tick = crate::arch::hal::timer_current_ticks();
            kicks |= sched.terminate_children(idx, tick).kicks;
        }
    }
    kick_after_exit(kicks, None);
    true
}

fn terminate_linux_siblings(current_tid: u32, old_pd: PhysAddr, group_code: Option<u32>) -> bool {
    let mut kicks = {
        let mut guard = SCHEDULER.lock();
        let Some((running, wake)) = guard.as_mut().and_then(|sched|
            sched.request_linux_retirement(current_tid, old_pd, group_code))
        else {
            return false;
        };
        #[cfg(target_arch = "x86_64")]
        if running != 0 {
            super::RETIRE_USER_CPUS.fetch_or(running, Ordering::Release);
        }
        running | wake
    };
    while kicks != 0 {
        let cpu = kicks.trailing_zeros() as usize;
        kicks &= kicks - 1;
        kick_resched_cpu(cpu);
    }
    true
}

fn terminate_same_pd_threads_for_fault(
    sched: &mut super::Scheduler,
    pd: PhysAddr,
    current_tid: u32,
    code: u32,
    tick: u32,
) {
    if let Some(idx) = sched.find_idx(current_tid) {
        sched.linux_parent_death(idx, sched.linux_adopter(idx));
    }
    for idx in 0..sched.threads.len() {
        let should_kill = {
            let t = &sched.threads[idx];
            t.tid != current_tid
                && sched.owned_pd(idx) == Some(pd)
                && !t.is_idle
                && !sched.is_idle_tid(t.tid)
        };
        if !should_kill {
            continue;
        }

        let tid = sched.threads[idx].tid;
        let waiter = sched.threads[idx].exit_waiter_tid;
        sched.linux_parent_death(idx, sched.linux_adopter(idx));
        sched.remove_from_all_queues(tid);
        if sched.threads[idx].state != ThreadState::Terminated {
            sched.threads[idx].state.set(ThreadState::Terminated);
            sched.threads[idx].exit_code = Some(code);
            sched.threads[idx].terminated_at_tick = Some(tick);
        }
        sched.threads[idx].retiring_pd = sched.threads[idx].page_directory.take();
        // A worker can crash the process. Its status belongs to the leader.
        if !sched.publish_linux_crash(idx, code) && !sched.native_crash_waited(idx) {
            sched.detach_crashed(idx);
        }
        if let Some(waiter_tid) = waiter {
            sched.wake_thread_inner(waiter_tid);
        }
        sched.threads[idx].cleanup.request(Cleanup::Resources);
    }
}

/// The record owns the request. Only publish readiness after CR3 changed.
fn complete_fault_retirement(retirement: Retirement) {
    crate::syscall::windows::cleanup_ended_process(retirement.pd);
    crate::task::env::cleanup(retirement.pd);
    retirement.switched();
}

/// The parent may use what the process held as soon as it sees the exit: the
/// leader reports it after the workers it ends with have let go of their
/// descriptors and namespaces.
fn wait_for_linux_workers(tid: u32) {
    let remaining = || {
        let guard = SCHEDULER.lock();
        let Some(sched) = guard.as_ref() else { return false };
        let Some(me) = sched.find_idx(tid).map(|i| &sched.threads[i]) else { return false };
        // Nobody waits for a leader that execve replaces.
        me.abi.is_linux() && !me.pd_shared && me.parent_tid != 0 && me.page_directory.is_some()
            && sched.threads.iter().any(|t| {
                t.tid != tid && t.page_directory == me.page_directory
                    && t.state != ThreadState::Terminated
                    && (t.linux_retire_requested || me.linux_retire_requested)
            })
    };
    let start = crate::arch::hal::timer_current_ticks();
    let limit = 10 * crate::arch::hal::timer_frequency_hz() as u32;
    while remaining() {
        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) > limit {
            crate::serial_println!("lxe exit: tid={} no longer waits for its threads", tid);
            return;
        }
        super::sleep_until(now.wrapping_add(1));
    }
}

/// Close what a Windows program left open, if the caller is its last thread.
/// This can wait for the disk with a file system locked. An ended thread never
/// continues, so it would keep that lock and nobody could use a file again.
fn close_windows_files(tid: u32) {
    #[cfg(target_arch = "x86_64")]
    {
        use crate::task::abi::AbiPersonality::{WindowsI386, WindowsX86_64};
        if !matches!(super::current_thread_abi(), WindowsI386 | WindowsX86_64) {
            return;
        }
        // Drop the scheduler again at once, the rest may wait.
        let last = lock_without_abrupt_children(tid).as_ref()
            .and_then(|sched| sched.last_pd_to_retire(sched.find_idx(tid)?));
        if let Some(pd) = last {
            crate::syscall::windows::close_files(pd.as_u64());
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = tid;
}

/// Lock the scheduler for the end of the caller. Another thread may start a
/// child for it until the lock is held, so look for them under this lock.
fn lock_without_abrupt_children(tid: u32) -> SpinlockGuard<'static, Option<super::Scheduler>> {
    let mut attempts = 0;
    loop {
        let guard = SCHEDULER.lock();
        let abrupt = guard.as_ref().is_some_and(|sched| {
            sched.find_idx(tid).is_some_and(|idx| sched.has_abrupt_descendants(idx))
        });
        if !abrupt || attempts == 8 {
            return guard;
        }
        drop(guard);
        attempts += 1;
        end_children_calmly(tid);
    }
}

/// Terminate the current thread with an exit code. Wakes any waitpid waiter.
/// Also terminates all child threads (cascade kill) and frees the page directory
/// once no live threads remain in the address space.
pub fn exit_current(mut code: u32) {
    // Release descriptors before publishing Terminated. The last close can
    // block on writeback, and a terminated thread cannot be scheduled again.
    let tid = super::accessors::current_tid();
    if tid == 0 { return; }
    #[cfg(target_arch = "x86_64")]
    crate::task::debug::exiting(code);
    cleanup_thread_resources(tid);
    // Drop this task's device group and mount pins before a waiter can observe its exit.
    // The final namespace drop can free tmpfs pages, so run it outside
    // the scheduler lock. Live sharers retain their own references.
    if super::current_thread_abi().is_linux() || crate::task::linux_identity::MountNamespace::active() {
        let pins = {
            let mut guard = SCHEDULER.lock();
            guard.as_mut().and_then(|sched| {
                let idx = sched.find_idx(tid)?;
                let identity = &mut sched.threads[idx].linux_identity;
                Some((identity.mounts.take(), identity.devices.take(), identity.ipc.take(), identity.uts.take()))
            })
        };
        drop(pins);
    }
    wait_for_linux_workers(tid);
    #[cfg(target_arch = "x86_64")]
    if let Some(pd) = super::current_exit_info().1 {
        crate::syscall::windows::thread_ends(pd.as_u64(), code);
    }
    super::wait::finish_windows_helpers();
    close_windows_files(tid);
    let parent_tid;
    let waiter;
    let abi_tag: u32;
    let pd_to_destroy: Option<PhysAddr>;
    let mut killed_children: super::cascade::ChildExits;
    let mut wake_kick_cpu: Option<usize> = None;
    crate::sched_diag::set(safe_cpu_id(get_cpu_id()), crate::sched_diag::PHASE_EXIT_CURRENT);

    {
        let mut guard = lock_without_abrupt_children(tid);
        let cpu_id = safe_cpu_id(get_cpu_id());
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => return,
        };
        let current_tid = match sched.per_cpu[cpu_id].current_tid {
            Some(t) => t,
            None => return,
        };
        debug_assert_eq!(tid, current_tid);
        let idx = match sched.current_idx(cpu_id) {
            Some(i) => i,
            None => return,
        };
        if sched.threads[idx].is_idle || sched.is_idle_tid(current_tid) {
            return;
        }
        abi_tag = sched.threads[idx].abi.event_tag();

        // A parent can terminate its PE child on another CPU while the
        // child's own exit syscall is still closing descriptors. kill_thread
        // already detached the address space, woke waiters and published
        // the job exit code. Do not overwrite or republish a reaped status.
        #[cfg(target_arch = "x86_64")]
        if sched.threads[idx].state == ThreadState::Terminated
            && matches!(
                sched.threads[idx].abi,
                crate::task::abi::AbiPersonality::WindowsI386
                    | crate::task::abi::AbiPersonality::WindowsX86_64
            )
        {
            guard.release_no_irq_restore();
            schedule();
            loop {
                crate::arch::hal::halt();
            }
        }

        // A concurrent exit_group can win while we close descriptors above.
        // Its status belongs to the leader, even if a different pthread won.
        let retiring = sched.threads[idx].linux_retire_requested;
        if sched.threads[idx].retirement_requested() {
            code = sched.threads[idx].exit_code.unwrap_or(code);
        }
        parent_tid = sched.threads[idx].parent_tid;
        waiter = sched.threads[idx].exit_waiter_tid;
        let tick = crate::arch::hal::timer_current_ticks();
        let adopter = sched.linux_adopter(idx);
        let signal_kicks = sched.linux_parent_death(idx, None);

        // A Linux pthread may start other workers (e.g. LLD's thread pool).
        // SYS_exit ends only that worker. Killing its children here leaves
        // their clear_child_tid words set and pthread_join blocked forever.
        // Transfer descendants to the live group leader before reaping the
        // worker. exit_group has already stopped siblings when requested.
        let exiting = &sched.threads[idx];
        let leader = if exiting.pd_shared
            && exiting.abi.is_linux()
        {
            exiting.page_directory.and_then(|pd| {
                sched.threads.iter().find(|t| {
                    t.page_directory == Some(pd) && !t.pd_shared
                        && t.state != ThreadState::Terminated
                }).map(|t| t.tid)
            })
        } else {
            None
        };
        if retiring {
            killed_children = Default::default();
        } else if let Some(leader) = leader {
            let ticks = exiting.cpu_ticks as u64;
            let user = exiting.user_ticks();
            for child in &mut sched.threads {
                if child.tid == leader {
                    child.linux_retired_ticks = child.linux_retired_ticks.saturating_add(ticks);
                    child.linux_retired_user = child.linux_retired_user.saturating_add(user);
                }
                if child.parent_tid == current_tid {
                    child.parent_tid = leader;
                }
            }
            killed_children = Default::default();
        } else {
            sched.adopt_linux_processes(idx, adopter);
            sched.hand_over_services(idx);
            killed_children = sched.terminate_children(idx, tick);
        }
        killed_children.kicks |= signal_kicks;
        // ── Mark self as Terminated ───────────────────────────────
        sched.threads[idx].state.set(ThreadState::Terminated);
        sched.threads[idx].exit_code = Some(code);
        sched.threads[idx].terminated_at_tick = Some(tick);
        // ── Page directory cleanup ────────────────────────────────
        // Only the group owner queues its PD. Requested siblings keep the
        // address space pinned for the reaper until their own final switch.
        pd_to_destroy = sched.last_pd_to_retire(idx);
        if sched.threads[idx].pd_shared {
            sched.threads[idx].parent_tid = 0;
            sched.threads[idx].retain_exit_status = false;
        }
        if let Some(pd) = sched.threads[idx].page_directory.take() {
            sched.threads[idx].retiring_pd = Some(pd);
        }

        // Wake any thread waiting via waitpid
        if let Some(waiter_tid) = waiter {
            wake_kick_cpu = sched.wake_thread_inner(waiter_tid);
        }
        // Not only with schedule(), there is still work before it.
        sched.wake_for_end(|cpu| killed_children.kicks |= cpu.map_or(0, |cpu| 1 << cpu));
        // Send SIGCHLD to parent
        if parent_tid != 0 && !sched.threads[idx].pd_shared {
            let child_uid = sched.threads[idx].uid as u32;
            if let Some(parent_idx) = sched.find_idx(parent_tid) {
                super::signals::queue_signal(
                    &mut sched.threads[parent_idx],
                    crate::ipc::signal::SIGCHLD,
                    crate::ipc::signal::SignalInfo {
                        code: 1, // CLD_EXITED
                        pid: current_tid,
                        uid: child_uid,
                        status: code,
                        value: 0,
                    },
                );
            }
        }
        // Restoring IF now would allow a timer to switch away forever,
        // losing the address space queued below. Only the next context
        // should restore interrupt state.
        guard.release_no_irq_restore();
    }

    kick_after_exit(killed_children.kicks, wake_kick_cpu);

    // Children have their own reaper records. Submit only the parent's PD.
    // Those who wait for a Windows program go on after this.
    if let Some(pd) = pd_to_destroy {
        crate::syscall::windows::cleanup_ended_process(pd.as_u64());
        crate::task::env::cleanup(pd.as_u64());
        let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
        crate::arch::hal::switch_page_table(kernel_cr3);
        DEFERRED_PD_DESTROY.lock().push(pd, tid);
    }

    // UART output can take milliseconds under load. Never serialize
    // every CPU behind the exit trace. The snapshot above remains valid
    // even if the waiter has consumed the status by now.
    if killed_children.count != 0 {
        crate::serial_println!(
            "  exit_current(tid={}): cascade-killed {} child thread(s)",
            tid,
            killed_children.count
        );
    }
    crate::serial_verbose_println!(
        "lxe exit: tid={} parent={} code={} waiter={} children_killed={}",
        tid,
        parent_tid,
        code,
        waiter.unwrap_or(0),
        killed_children.count
    );

    crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
        crate::ipc::event_bus::EVT_PROCESS_EXITED,
        tid,
        code,
        abi_tag,
        0,
    ));
    schedule();
    loop {
        crate::arch::hal::halt();
    }
}

/// Try to terminate the current thread (non-blocking lock acquisition).
/// Also cascade-kills all child threads.
///
/// This path is used by fault handlers. On success it does NOT re-enter the
/// generic scheduler; instead it switches directly to the per-CPU idle thread.
pub fn try_exit_current(code: u32) -> bool {
    let my_cpu = safe_cpu_id(get_cpu_id());
    let abi_tag: u32;
    let mut retire = None;
    let idle_stack_top: u64;
    let idle_ctx: Option<*const CpuContext>;
    crate::sched_diag::set(my_cpu, crate::sched_diag::PHASE_TRY_EXIT_CURRENT);
    {
        let mut guard = match SCHEDULER.try_lock() {
            Some(g) => g,
            None => return false,
        };
        let cpu_id = safe_cpu_id(get_cpu_id());
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => return false,
        };
        let current_tid = match sched.per_cpu[cpu_id].current_tid {
            Some(t) => t,
            None => return false,
        };
        let idx = match sched.current_idx(cpu_id) {
            Some(i) => i,
            None => return false,
        };
        if sched.threads[idx].is_idle || sched.is_idle_tid(current_tid) {
            return false;
        }
        abi_tag = sched.threads[idx].abi.event_tag();

        let tick = crate::arch::hal::timer_current_ticks();

        // Fault-exit must stay small and non-blocking.  We still preserve the
        // dying address space for deferred teardown; otherwise a faulting LXE
        // process can leak its entire userspace mapping.
        if let Some(pd) = sched.owned_pd(idx) {
            terminate_same_pd_threads_for_fault(
                sched,
                pd,
                current_tid,
                code,
                tick,
            );
            retire = sched.last_pd_to_retire(idx)
                .map(|pd| Retirement::begin(cpu_id, pd.as_u64()));
        }
        sched.remove_from_all_queues(current_tid);
        sched.threads[idx].state.set(ThreadState::Terminated);
        sched.threads[idx].exit_code = Some(code);
        sched.threads[idx].cleanup.request(Cleanup::Exit { code, abi_tag, retire });
        sched.threads[idx].terminated_at_tick = Some(tick);
        sched.threads[idx].retiring_pd = sched.threads[idx].page_directory.take();
        sched.report_crash(idx, code);

        let idle_idx = sched.ensure_idle_thread(cpu_id);
        let idle_tid = sched.idle_tid[cpu_id];
        let kstack_top = sched.threads[idle_idx].kernel_stack_top();
        let kstack_bottom = sched.threads[idle_idx].kernel_stack_bottom();
        crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, kstack_top);
        idle_stack_top = kstack_top;
        sched.per_cpu[cpu_id].current_tid = Some(idle_tid);
        sched.per_cpu[cpu_id].current_idx = Some(idle_idx);
        sched.threads[idle_idx].state.set(ThreadState::Running);
        PER_CPU_CURRENT_TID[cpu_id].store(idle_tid, Ordering::Relaxed);
        PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
        PER_CPU_IS_USER[cpu_id].store(false, Ordering::Relaxed);
        PER_CPU_STACK_BOTTOM[cpu_id].store(kstack_bottom, Ordering::Relaxed);
        PER_CPU_STACK_TOP[cpu_id].store(kstack_top, Ordering::Relaxed);
        PER_CPU_FPU_PTR[cpu_id].store(
            sched.threads[idle_idx].fpu_state.data.as_ptr() as u64,
            Ordering::Relaxed,
        );
        update_per_cpu_name(
            cpu_id,
            &sched.threads[idle_idx].name,
            sched.threads[idle_idx].abi,
            &sched.threads[idle_idx].linux_rootfs,
            &sched.threads[idle_idx].fd_table,
        );
        idle_ctx = Some(&sched.threads[idle_idx].context as *const CpuContext);
    } // Lock released

    let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
    crate::arch::hal::switch_page_table(kernel_cr3);
    if let Some(retirement) = retire {
        complete_fault_retirement(retirement);
    }
    crate::sched_diag::set(my_cpu, crate::sched_diag::PHASE_IDLE);
    enter_idle_recovery(my_cpu, idle_stack_top, idle_ctx);
}

/// Saved by interrupts.asm before the recovery path replaces a bad RSP.
#[no_mangle]
pub static mut BAD_RSP_SAVED: u64 = 0;

/// Recovery function called from interrupts.asm when an ISR fires with corrupt RSP.
/// Kills the faulting thread, repairs TSS.RSP0, and enters the idle loop.
/// This function never returns.
#[no_mangle]
pub extern "C" fn bad_rsp_recovery() -> ! {
    let cpu_id = safe_cpu_id(crate::arch::hal::cpu_id());
    let tid = PER_CPU_CURRENT_TID[cpu_id].load(Ordering::Relaxed);
    let mut retire = None;
    let mut killed_thread = false;
    crate::serial_verbose_println!(
        "!RSP RECOVERY on CPU {} — killing TID={}, entering idle",
        cpu_id,
        tid
    );

    let bad_rsp = unsafe { BAD_RSP_SAVED };
    let tss_rsp0 = crate::arch::hal::get_kernel_stack_for_cpu(cpu_id);
    crate::serial_verbose_println!("  bad_rsp={:#018x} TSS.RSP0={:#018x}", bad_rsp, tss_rsp0,);

    crate::arch::hal::irq_eoi();

    let (idle_stack_top, idle_ctx) = prepare_idle_recovery_context(cpu_id, |sched| {
        if let Some(current_tid) = sched.per_cpu[cpu_id].current_tid {
            if let Some(idx) = sched.find_idx(current_tid) {
                if sched.threads[idx].critical {
                    crate::serial_verbose_println!(
                        "  CRITICAL thread '{}' (TID={}) spared",
                        sched.threads[idx].name_str(),
                        current_tid,
                    );
                    sched.threads[idx].state.set(ThreadState::Ready);
                    sched.threads[idx].context.save_complete = 1;
                    let pri = sched.threads[idx].priority;
                    sched.per_cpu[cpu_id].run_queue.enqueue(current_tid, pri);
                } else if !sched.threads[idx].is_idle && !sched.is_idle_tid(current_tid) {
                    let abi_tag = sched.threads[idx].abi.event_tag();
                    if let Some(pd) = sched.owned_pd(idx) {
                        terminate_same_pd_threads_for_fault(
                            sched,
                            pd,
                            current_tid,
                            139,
                            crate::arch::hal::timer_current_ticks(),
                        );
                        retire = sched.last_pd_to_retire(idx)
                            .map(|pd| Retirement::begin(cpu_id, pd.as_u64()));
                    }
                    sched.remove_from_all_queues(current_tid);
                    sched.threads[idx].state.set(ThreadState::Terminated);
                    sched.threads[idx].exit_code = Some(139);
                    sched.threads[idx].cleanup.request(Cleanup::Exit { code: 139, abi_tag, retire });
                    sched.threads[idx].terminated_at_tick =
                        Some(crate::arch::hal::timer_current_ticks());
                    if let Some(waiter_tid) = sched.threads[idx].exit_waiter_tid {
                        sched.wake_thread_inner(waiter_tid);
                    }
                    sched.threads[idx].retiring_pd = sched.threads[idx].page_directory.take();
                    if !sched.native_crash_waited(idx) {
                        sched.detach_crashed(idx);
                    }
                    killed_thread = true;
                }
            }
            sched.per_cpu[cpu_id].current_tid = None;
            sched.per_cpu[cpu_id].current_idx = None;
        }
    });

    let kcr3 = crate::memory::virtual_mem::kernel_cr3();
    crate::arch::hal::switch_page_table(kcr3);
    if killed_thread {
        if let Some(retirement) = retire {
            complete_fault_retirement(retirement);
        }
    }
    enter_idle_recovery(cpu_id, idle_stack_top, idle_ctx);
}

/// Fallback recovery when try_exit_current fails. Kills thread and enters idle.
pub fn fault_kill_and_idle(signal: u32) -> ! {
    let cpu_id = safe_cpu_id(crate::arch::hal::cpu_id());
    let tid = PER_CPU_CURRENT_TID[cpu_id].load(Ordering::Relaxed);
    fault_kill_tid_and_idle(tid, signal)
}

/// Fallback recovery for a known faulting thread. Kills `tid` and parks this CPU
/// on its idle stack, even if per-CPU current TID metadata has already drifted.
pub fn fault_kill_tid_and_idle(tid: u32, exit_code: u32) -> ! {
    let cpu_id = safe_cpu_id(crate::arch::hal::cpu_id());
    let mut retire = None;
    crate::serial_verbose_println!(
        "  FALLBACK: manual kill TID={} exit_code={} on CPU {}",
        tid,
        exit_code,
        cpu_id
    );

    let cpu = cpu_id as u32;
    if is_scheduler_locked_by_cpu(cpu) {
        unsafe {
            force_unlock_scheduler();
        }
    }
    if crate::memory::physical::is_allocator_locked_by_cpu(cpu) {
        unsafe {
            crate::memory::physical::force_unlock_allocator();
        }
        crate::serial_verbose_println!("  RECOVERED: force-released physical allocator lock");
    }
    if crate::task::dll::is_dll_locked_by_cpu(cpu) {
        unsafe {
            crate::task::dll::force_unlock_dlls();
        }
        crate::serial_verbose_println!("  RECOVERED: force-released LOADED_DLLS lock");
    }

    let (idle_stack_top, idle_ctx) = prepare_idle_recovery_context(cpu_id, |sched| {
        if let Some(idx) = sched.find_idx(tid) {
            if !sched.threads[idx].is_idle && !sched.is_idle_tid(tid) {
                let tick = crate::arch::hal::timer_current_ticks();
                let abi_tag = sched.threads[idx].abi.event_tag();
                if let Some(pd) = sched.owned_pd(idx) {
                    terminate_same_pd_threads_for_fault(
                        sched,
                        pd,
                        tid,
                        exit_code,
                        tick,
                    );
                    retire = sched.last_pd_to_retire(idx)
                        .map(|pd| Retirement::begin(cpu_id, pd.as_u64()));
                }
                sched.remove_from_all_queues(tid);
                sched.threads[idx].state.set(ThreadState::Terminated);
                sched.threads[idx].exit_code = Some(exit_code);
                sched.threads[idx].cleanup.request(Cleanup::Exit { code: exit_code, abi_tag, retire });
                sched.threads[idx].terminated_at_tick = Some(tick);
                sched.threads[idx].retiring_pd = sched.threads[idx].page_directory.take();
                sched.report_crash(idx, exit_code);
            }
        }
        sched.per_cpu[cpu_id].current_tid = None;
        sched.per_cpu[cpu_id].current_idx = None;
    });

    let kcr3 = crate::memory::virtual_mem::kernel_cr3();
    crate::arch::hal::switch_page_table(kcr3);
    if let Some(retirement) = retire {
        complete_fault_retirement(retirement);
    }
    enter_idle_recovery(cpu_id, idle_stack_top, idle_ctx);
}

/// Request cooperative process termination through a WXE job or child handle.
#[cfg(target_arch = "x86_64")]
pub(crate) fn terminate_windows_child(tid: u32, code: u32) -> bool {
    terminate_windows(code, |sched| {
        let idx = super::wait::owned_windows_child(sched, tid)?;
        // An approved installation belongs to another account than its creator.
        let own = sched.threads[sched.current_idx(get_cpu_id())?].home_identity().0;
        (own == 0 || sched.threads[idx].home_identity().0 == own).then_some(idx)
    })
}

/// End the approved installations that somebody has asked for during this
/// sign-in, with all that they have started. Services go on. One that is still
/// loading looks for the end of the sign-in itself, see the loader.
#[cfg(target_arch = "x86_64")]
pub(crate) fn terminate_approved(asker: u32) {
    let theirs = |sched: &super::Scheduler| {
        sched.threads.iter().position(|t| {
            t.limits.asker == asker && asker != 0 && t.windows_generation != 0 && !t.pd_shared && t.page_directory.is_some()
                && t.state != ThreadState::Terminated && !t.retirement_requested()
        })
    };
    while terminate_windows(0x4001_0004, theirs) {}
}

/// The same for a process whose handle grants it, named by its first thread
/// and address space.
#[cfg(target_arch = "x86_64")]
pub(crate) fn terminate_windows_process(pid: u32, pd: u64, code: u32) -> bool {
    terminate_windows(code, |sched| {
        let idx = sched.find_idx(pid)?;
        let t = &sched.threads[idx];
        (t.windows_generation != 0 && t.page_directory.is_some_and(|p| p.as_u64() == pd)).then_some(idx)
    })
}

/// End all processes of a job and of the jobs inside it, except for the one with
/// the address space `keep`, which is ending with a status of its own.
#[cfg(target_arch = "x86_64")]
pub(crate) fn terminate_job(id: u32, code: u32, keep: Option<u64>) {
    let member = |sched: &super::Scheduler| {
        sched.threads.iter().position(|t| {
            t.limits.member != 0 && t.windows_generation != 0 && !t.pd_shared && t.page_directory.is_some()
                && t.state != ThreadState::Terminated && !t.retirement_requested()
                && t.page_directory.map(|p| p.as_u64()) != keep
                && crate::task::jobs::contains(id, t.limits.member)
        })
    };
    while terminate_windows(code, member) {}
}

/// Status that ended a process from outside. Unlike `exit_code` it stays when
/// the parent has collected its status.
#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_exit_request(pid: u32) -> Option<u32> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sched.threads[sched.find_idx(pid)?].windows_exit_requested
}

#[cfg(target_arch = "x86_64")]
fn terminate_windows(code: u32, find: impl FnOnce(&super::Scheduler) -> Option<usize>) -> bool {
    let kicks = {
        let mut guard = SCHEDULER.lock();
        let Some(sched) = guard.as_mut() else { return false };
        // Validate ownership and mark the same generation under one lock.
        let Some(idx) = find(sched) else { return false };
        let Some((running, wake)) = sched.request_windows_exit(idx, code) else { return false };
        if running != 0 {
            super::RETIRE_USER_CPUS.fetch_or(running, Ordering::Release);
        }
        running | wake
    };
    kick_after_exit(kicks, None);
    true
}

/// Force a native task exit and cascade to its descendants.
pub fn kill_thread(tid: u32) -> u32 {
    end_thread(tid, KILLED, None, || SCHEDULER.lock())
}

/// No user thread but the caller runs any more. For the way to power off,
/// with the other processors halted: nothing that the threads own is released,
/// because a halted processor may hold the lock of a connection or a pipe.
pub(crate) fn stop_user_threads() -> usize {
    let own = super::current_tid();
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return 0 };
    let mut stopped = 0;
    for i in 0..sched.threads.len() {
        let thread = &sched.threads[i];
        let tid = thread.tid;
        if !thread.is_user || thread.is_idle || tid == own || thread.state == ThreadState::Terminated {
            continue;
        }
        // No tick: the reaper leaves the thread alone.
        sched.threads[i].state.set(ThreadState::Terminated);
        sched.remove_from_all_queues(tid);
        stopped += 1;
    }
    stopped
}

/// The same for a task that may be writing to a disk. Not for callers that
/// hold a file system lock or have stopped the other processors.
pub(crate) fn kill_thread_calmly(tid: u32) -> u32 {
    if tid == super::accessors::current_tid() {
        // While it still runs: closing a file may wait for a lock, and an
        // ended thread that waits never continues. Whoever waits for this
        // thread may also rely on its files being closed.
        cleanup_thread_resources(tid);
        close_windows_files(tid);
        return end_thread(tid, KILLED, None, || lock_without_abrupt_children(tid));
    }
    end_thread(tid, KILLED, crate::fs::vfs::calm(), || SCHEDULER.lock())
}

/// What a signal does to another native program that does not handle it, also
/// while that waits for time or input. False if it does not end the program.
pub(crate) fn end_by_signal(tid: u32, sig: u32) -> bool {
    use crate::ipc::signal::{SignalState, SIG_DFL};
    let ends = SignalState::default_is_terminate(sig)
        && SCHEDULER.lock().as_mut().and_then(|s| s.thread_by_tid_mut(tid)).is_some_and(|thread| {
            !thread.abi.is_linux() && thread.signals.get_handler(sig) == SIG_DFL
        });
    ends && end_thread(tid, 128 + sig, crate::fs::vfs::calm(), || SCHEDULER.lock()) != u32::MAX
}

/// Exit code of a program that was ended from outside
const KILLED: u32 = u32::MAX - 1;

fn end_thread(
    tid: u32,
    code: u32,
    calm: Option<crate::fs::vfs::Calm>,
    lock: impl FnOnce() -> SpinlockGuard<'static, Option<super::Scheduler>>,
) -> u32 {
    if tid == 0 {
        return u32::MAX;
    }

    let pd_to_destroy: Option<PhysAddr>;
    let abi_tag: u32;
    let is_current;
    let mut killed_children: super::cascade::ChildExits;
    let mut wake_kick_cpu: Option<usize> = None;

    crate::sched_diag::set(
        safe_cpu_id(get_cpu_id()),
        crate::sched_diag::PHASE_KILL_THREAD,
    );
    let mut guard = lock();
    {
        let cpu_id = safe_cpu_id(get_cpu_id());
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => return u32::MAX,
        };

        let target_idx = match sched.find_idx(tid) {
            Some(idx) => idx,
            None => return u32::MAX,
        };
        if sched.threads[target_idx].is_idle || sched.is_idle_tid(tid) {
            return u32::MAX;
        }
        // A group owner already scheduled teardown. A duplicate kill must
        // not strand a live kernel continuation or enqueue its PD twice.
        if sched.threads[target_idx].retirement_requested()
            || (sched.threads[target_idx].state == ThreadState::Terminated
                && sched.per_cpu[cpu_id].current_tid != Some(tid))
        {
            return 0;
        }
        // It is ending by itself and closes its files right now. Stopping it
        // there would leave the rest of them open for ever.
        if calm.is_some() && sched.threads[target_idx].fd_table_released {
            return 0;
        }
        abi_tag = sched.threads[target_idx].abi.event_tag();

        is_current = sched.per_cpu[cpu_id].current_tid == Some(tid);
        let tick = crate::arch::hal::timer_current_ticks();

        // A Linux SIGKILL can also terminate a notifying parent. Keep
        // explicit termination by the native supervisor a full cascade.
        let signal_kicks = if sched.current_idx(cpu_id).is_some_and(|i| sched.threads[i].abi.is_linux()) {
            let adopter = sched.linux_adopter(target_idx);
            let kicks = sched.linux_parent_death(target_idx, adopter);
            sched.adopt_linux_processes(target_idx, adopter);
            kicks
        } else {
            0
        };
        killed_children = sched.terminate_children(target_idx, tick);
        killed_children.kicks |= signal_kicks;
        for (cpu, state) in sched.per_cpu.iter().enumerate() {
            if cpu != cpu_id && state.current_tid == Some(tid) {
                killed_children.kicks |= 1 << cpu;
            }
        }
        sched.threads[target_idx].state.set(ThreadState::Terminated);
        sched.threads[target_idx].exit_code = Some(code);
        sched.threads[target_idx].terminated_at_tick = Some(tick);
        sched.remove_from_all_queues(tid);

        pd_to_destroy = sched.detach_ended(target_idx, is_current, code, abi_tag);

        if let Some(waiter_tid) = sched.threads[target_idx].exit_waiter_tid {
            wake_kick_cpu = sched.wake_thread_inner(waiter_tid);
        }
    }

    if is_current {
        guard.release_no_irq_restore();
    } else {
        drop(guard);
    }

    kick_after_exit(killed_children.kicks, wake_kick_cpu);
    if calm.is_some() {
        wait_for_ended_threads();
    }
    drop(calm);

    if killed_children.count != 0 {
        crate::serial_println!(
            "  kill_thread(tid={}): cascade-killed {} child thread(s)",
            tid,
            killed_children.count
        );
    }

    // Files, connections and sound of the thread are closed when this returns.
    // The reaper looks again, it takes over if this thread ends here.
    cleanup_thread_resources(tid);
    if !is_current {
        return 0;
    }
    if let Some(pd) = pd_to_destroy {
        crate::syscall::windows::cleanup_ended_process(pd.as_u64());
        crate::task::env::cleanup(pd.as_u64());
        let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
        crate::arch::hal::switch_page_table(kernel_cr3);
        DEFERRED_PD_DESTROY.lock().push(pd, 0);
    }

    crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
        crate::ipc::event_bus::EVT_PROCESS_EXITED,
        tid,
        code,
        abi_tag,
        0,
    ));

    schedule();
    loop {
        crate::arch::hal::halt();
    }
}
