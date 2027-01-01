//! Signal helpers, parent/child TID management, thread existence checks.

use super::{get_cpu_id, schedule, Scheduler, SCHEDULER};
use crate::ipc::signal::{signal_bit, SignalInfo, SI_TIMER};
use crate::task::thread::{Thread, ThreadState, WorkerStart};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

// Syscall return, including uptime_ms(), is much more frequent than
// signal delivery. Cache only the fact that a TID has no queued signals
// and no Linux wait mask to restore. Blocked signals stay queued
// because a mask change can make them deliverable at any time.
//
// All publishers and invalidators hold SCHEDULER. Readers never dereference
// a thread pointer. A hash collision evicts an entry and forces a normal
// locked lookup. Matching the entire TID also makes migration harmless.
const SIGNAL_CACHE_SLOTS: usize = 1024;
static EMPTY_SIGNAL_QUEUE: [AtomicU32; SIGNAL_CACHE_SLOTS] =
    [const { AtomicU32::new(0) }; SIGNAL_CACHE_SLOTS];

#[inline]
fn slot(tid: u32) -> &'static AtomicU32 {
    &EMPTY_SIGNAL_QUEUE[tid as usize % SIGNAL_CACHE_SLOTS]
}

#[inline]
fn cached_empty(tid: u32) -> bool {
    tid != 0 && slot(tid).load(Ordering::Acquire) == tid
}

#[inline]
fn remember_empty(tid: u32, state: &crate::ipc::signal::SignalState) {
    if state.pending() == 0 && state.wait_restore_mask.is_none() {
        slot(tid).store(tid, Ordering::Release);
    }
}

/// Whether a queued signal needs handling or is one the thread waits for.
pub(super) fn signal_ends_sleep(thread: &Thread) -> bool {
    thread.signals.interrupts_io() || thread.signals.pending() & thread.signal_wait != 0
}

/// Returns false if the receiver's queue of real-time signals is full.
pub(super) fn queue_signal(thread: &mut Thread, sig: u32, mut info: SignalInfo) -> bool {
    if thread.abi.is_linux() && info.code != SI_TIMER {
        if info.pid != 0 && thread.linux_identity.is_init(info.pid) {
            info.pid = 1;
        }
        info.uid = thread.linux_identity.shown(true, info.uid as u16);
    }
    slot(thread.tid).store(0, Ordering::Release);
    let queued = thread.signals.enqueue(sig, info, thread.abi.is_linux());
    // The next timer tick wakes the sleeper. No CPU has to be interrupted
    // here, where some callers hold further state of the scheduler.
    if thread.signal_wake && thread.state == ThreadState::Blocked && signal_ends_sleep(thread) {
        super::arm_sleeper(thread, crate::arch::hal::timer_current_ticks());
    }
    queued
}

impl super::Scheduler {
    /// Find a live subreaper without crossing PID namespace boundaries or
    /// escaping to the native supervisor. Bound even a malformed parent chain.
    fn linux_subreaper_ancestor(&self, parent: usize) -> Option<usize> {
        let exiting = &self.threads[parent];
        if exiting.pd_shared || exiting.linux_identity.is_init(exiting.tid) {
            return None;
        }
        let mut next = exiting.parent_tid;
        for _ in 0..self.threads.len() {
            let index = self.find_idx(next)?;
            let ancestor = &self.threads[index];
            if index == parent || !ancestor.abi.is_linux()
                || ancestor.linux_identity.pids.as_deref().map(core::ptr::from_ref)
                    != exiting.linux_identity.pids.as_deref().map(core::ptr::from_ref)
            {
                break;
            }
            if ancestor.linux_subreaper && !ancestor.pd_shared
                && ancestor.state != ThreadState::Terminated && !ancestor.linux_retire_requested
            {
                return Some(index);
            }
            if ancestor.linux_identity.is_init(ancestor.tid) {
                break;
            }
            next = ancestor.parent_tid;
        }
        None
    }

    /// Before exit_group severs the pthread ancestry, transfer worker-
    /// forked processes to the same adopter a leader-forked child gets.
    /// The original task still sends the parent-death signal. Otherwise
    /// an exiting worker can cascade-kill a detached child if the leader
    /// happens to finish first.
    pub(super) fn adopt_linux_worker_children(&mut self, pd: crate::memory::address::PhysAddr) -> u64 {
        let mut kicks = 0;
        let mut reaper = None;
        for idx in 0..self.threads.len() {
            let child = &self.threads[idx];
            if child.pd_shared || !child.abi.is_linux() || child.parent_tid == 0
                || child.linux_retire_requested || child.page_directory == Some(pd)
            {
                continue;
            }
            let Some(worker) = self.find_idx(child.parent_tid) else { continue; };
            let parent = &self.threads[worker];
            if !parent.pd_shared || parent.page_directory != Some(pd) || !parent.abi.is_linux() {
                continue;
            }
            let Some(target) = *reaper.get_or_insert_with(|| {
                let leader = self.threads.iter().position(|t| {
                    t.page_directory == Some(pd) && !t.pd_shared && t.abi.is_linux()
                        && t.state != ThreadState::Terminated && !t.linux_retire_requested
                })?;
                self.linux_subreaper_ancestor(leader).or_else(|| {
                    let adopter = self.find_idx(self.linux_adopter(leader)?)?;
                    let target = &self.threads[adopter];
                    (target.page_directory != Some(pd)
                        && target.linux_identity.pids.as_deref().map(core::ptr::from_ref)
                            == self.threads[leader].linux_identity.pids.as_deref().map(core::ptr::from_ref))
                        .then_some(adopter)
                })
            }) else { break; };
            kicks |= self.notify_linux_children(worker, None, Some(target));
        }
        kicks
    }

    /// Notify the children of the exiting Linux task while the original
    /// relationship and the sender's PID namespace are still visible.
    /// Return CPUs to kick only after dropping SCHEDULER.
    pub(super) fn linux_parent_death(&mut self, parent: usize, adopt: Option<u32>) -> u64 {
        self.notify_linux_children(parent, adopt, None)
    }

    fn notify_linux_children(&mut self, parent: usize, adopt: Option<u32>, group_reaper: Option<usize>) -> u64 {
        use crate::ipc::signal::{SIGCHLD, SIGCONT, SIGKILL};
        if !self.threads[parent].abi.is_linux() {
            return 0;
        }
        let tid = self.threads[parent].tid;
        let uid = self.threads[parent].linux_real_uid as u32;
        let mut reaper = group_reaper.map(Some);
        let mut kicks = 0;
        for idx in 0..self.threads.len() {
            let child = &self.threads[idx];
            let sig = child.linux_pdeathsig as u32;
            if child.parent_tid != tid || child.pd_shared || !child.abi.is_linux()
                || child.linux_retire_requested
            {
                continue;
            }
            // Only pay for the ancestor walk once, and only on a real orphan.
            if let Some(target) = *reaper.get_or_insert_with(|| self.linux_subreaper_ancestor(parent)) {
                let new_parent = self.threads[target].tid;
                let child = &mut self.threads[idx];
                child.parent_tid = new_parent;
                child.unwatched_helper = false; // a subreaper asks for the status
                if child.exit_waiter_tid == Some(tid) {
                    child.exit_waiter_tid = None;
                }
                // An already-dead child won't send another SIGCHLD. Preserve
                // its status for wait4 and notify the new parent here.
                if child.state == ThreadState::Terminated {
                    let (reason, status) = super::linux_exit_info(child.exit_code.unwrap_or(0));
                    let info = SignalInfo {
                        code: reason as i32,
                        pid: child.tid,
                        uid: child.linux_real_uid as u32,
                        status,
                        value: 0,
                    };
                    queue_signal(&mut self.threads[target], SIGCHLD, info);
                    if self.threads[target].state == ThreadState::Blocked {
                        if let Some(cpu) = self.wake_thread_inner(new_parent) {
                            kicks |= 1u64 << cpu;
                        }
                    }
                    continue;
                }
            }
            let child = &self.threads[idx];
            if sig == 0 || child.state == ThreadState::Terminated {
                continue;
            }
            let visible = child.linux_identity.pids.as_ref().is_none_or(|ns| {
                ns.contains(self.threads[parent].linux_identity.pids.as_deref())
            });
            let child = &mut self.threads[idx];
            if let Some(adopter) = adopt.filter(|_| child.parent_tid == tid) {
                child.parent_tid = adopter;
            }
            queue_signal(child, sig, SignalInfo {
                code: 0, // SI_USER
                pid: if visible { tid } else { 0 },
                uid,
                status: 0,
                value: 0,
            });
            let child_tid = child.tid;
            if child.state == ThreadState::Stopped && matches!(sig, SIGKILL | SIGCONT) {
                self.resume_stopped_thread(idx);
            } else if child.state == ThreadState::Blocked && child.signals.interrupts_io() {
                if let Some(cpu) = self.wake_thread_inner(child_tid) {
                    kicks |= 1u64 << cpu;
                }
            }
        }
        kicks
    }

    /// A remote stop and continue can both arrive before the target CPU
    /// next schedules, even during its assembly switch to this thread.
    /// Keep a still-current thread on that CPU without touching its saved
    /// registers or adding a second runnable copy.
    pub(super) fn resume_stopped_thread(&mut self, idx: usize) {
        if self.threads[idx].worker_start != WorkerStart::Normal {
            return;
        }
        let tid = self.threads[idx].tid;
        if self.per_cpu.iter().any(|cpu| cpu.current_tid == Some(tid)) {
            self.threads[idx].state.set(ThreadState::Running);
            return;
        }
        let target = self.ready_cpu_for_thread(idx);
        self.adopt_affinity_if_movable(idx, target);
        self.threads[idx].state.set(ThreadState::Ready);
        self.per_cpu[target].run_queue.enqueue(tid, self.threads[idx].priority);
    }
}

/// Send a signal to a thread by TID. Returns false if the thread does not
/// exist or has no room for another real-time signal.
pub fn send_signal_to_thread(tid: u32, sig: u32) -> bool {
    send_signal_to_thread_with_info(tid, sig, SignalInfo::empty())
}

pub(crate) fn send_signal_to_thread_with_info(tid: u32, sig: u32, info: SignalInfo) -> bool {
    SCHEDULER.lock().as_mut().is_some_and(|sched| sched.deliver_thread_signal(tid, sig, info))
}

pub(crate) enum TimerSignal {
    /// The thread ended.
    Gone,
    Queued,
    /// This queued signal leaves no room for the timer's own.
    Pending(SignalInfo),
}

/// Whether the last signal of a Linux timer has not been received yet.
pub(crate) fn timer_signal_queued(tid: u32, sig: u32, id: u32) -> bool {
    let info = SignalInfo { code: SI_TIMER, pid: id, ..SignalInfo::empty() };
    let mut guard = SCHEDULER.lock();
    let Some(thread) = guard.as_mut().and_then(|sched| sched.thread_by_tid_mut(tid)) else { return false };
    sig != 0 && thread.signals.timer_blocker(sig, info)
        .is_some_and(|queued| queued.code == SI_TIMER && queued.pid == id)
}

/// Queue the signal of a Linux timer unless another one is in its way. If that
/// is the timer's own, count the `periods` that elapsed since then in it.
pub(crate) fn offer_timer_signal(tid: u32, sig: u32, info: SignalInfo, periods: u32) -> TimerSignal {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return TimerSignal::Gone };
    let Some(idx) = sched.find_idx(tid) else { return TimerSignal::Gone };
    let thread = &mut sched.threads[idx];
    if thread.state == ThreadState::Terminated || thread.retirement_requested() {
        return TimerSignal::Gone;
    }
    if let Some(queued) = thread.signals.timer_blocker(sig, info) {
        if info.code == SI_TIMER && queued.code == SI_TIMER && queued.pid == info.pid {
            queued.uid = queued.uid.saturating_add(periods).min(i32::MAX as u32);
        }
        return TimerSignal::Pending(*queued);
    }
    sched.deliver_thread_signal(tid, sig, info);
    TimerSignal::Queued
}

impl super::Scheduler {
    pub(super) fn deliver_thread_signal(&mut self, tid: u32, sig: u32, mut info: SignalInfo) -> bool {
        use crate::ipc::signal::{SIGCONT, SIGSTOP, SIGTSTP, SIG_DFL};

        let sched = self;
        let idx = match sched.find_idx(tid) {
            Some(i) => i,
            None => return false,
        };

        // A stop after the final wake would strand the old address space.
        if sched.threads[idx].retirement_requested() {
            return true;
        }
        // Only publication and ResumeThread may release these launch gates.
        // SIGCONT must never dispatch a half-built or suspended worker.
        if sched.threads[idx].worker_start != WorkerStart::Normal
            && matches!(sig, SIGSTOP | SIGTSTP | SIGCONT)
        {
            return true;
        }
        let linux = sched.threads[idx].abi.is_linux();
        if linux && sched.linux_job_signal(idx, sig) {
            return true;
        }
        let handler = sched.threads[idx].signals.get_handler(sig);

        // SIGTSTP/SIGSTOP: stop the thread (default action)
        if !linux && (sig == SIGTSTP || sig == SIGSTOP) && handler == SIG_DFL {
            let state = sched.threads[idx].state.get();
            if state == ThreadState::Ready
                || state == ThreadState::Running
                || state == ThreadState::Blocked
            {
                // If the thread was sleeping (Blocked with wake_at_tick), save the
                // remaining ticks so SIGCONT can resume the sleep correctly.
                if state == ThreadState::Blocked {
                    if let Some(wake_tick) = sched.threads[idx].wake_at_tick {
                        let now = crate::arch::hal::timer_current_ticks();
                        let remaining = wake_tick.wrapping_sub(now);
                        // Only save if the sleep hasn't already expired
                        if remaining < 0x8000_0000 {
                            sched.threads[idx].sleep_remaining = remaining;
                        } else {
                            sched.threads[idx].sleep_remaining = 0;
                        }
                        sched.threads[idx].wake_at_tick = None;
                    }
                }
                if state == ThreadState::Ready {
                    sched.remove_from_all_queues(tid);
                }
                sched.threads[idx].state.set(ThreadState::Stopped);
                crate::serial_verbose_println!(
                    "Signal {}: stopped T{} (was {:?})",
                    sig,
                    tid,
                    state
                );
                // Wake any waitpid waiter so it can see the stopped state
                if let Some(waiter_tid) = sched.threads[idx].exit_waiter_tid {
                    sched.wake_thread_inner(waiter_tid);
                }
            }
            return true;
        }

        // SIGCONT: resume a stopped thread
        if sig == SIGCONT && !linux {
            if sched.threads[idx].state == ThreadState::Stopped {
                // If the thread had remaining sleep time, restore it as Blocked
                // with a new wake_at_tick instead of making it immediately Ready.
                let interrupted = sched.threads[idx].signal_wake
                    && signal_ends_sleep(&sched.threads[idx]);
                if interrupted {
                    sched.threads[idx].sleep_remaining = 0;
                }
                if sched.threads[idx].sleep_remaining > 0 {
                    let now = crate::arch::hal::timer_current_ticks();
                    let wake_at = now.wrapping_add(sched.threads[idx].sleep_remaining);
                    sched.threads[idx].sleep_remaining = 0;
                    sched.threads[idx].state.set(ThreadState::Blocked);
                    super::arm_sleeper(&mut sched.threads[idx], wake_at);
                    crate::serial_verbose_println!(
                        "Signal {}: continued T{} (re-sleeping)",
                        sig,
                        tid
                    );
                } else {
                    sched.resume_stopped_thread(idx);
                    crate::serial_verbose_println!("Signal {}: continued T{}", sig, tid);
                }
            }
            // SIGCONT also clears pending stop signals
            sched.threads[idx].signals.clear_pending((1 << SIGTSTP) | (1 << SIGSTOP));
            return true;
        }

        // A leader in raw SYS_exit never returns to user space. For Linux
        // kill(2) (SI_USER with a sender), prefer an unblocked worker.
        // Leave thread-directed signals, timers and native sends alone.
        let leader = &sched.threads[idx];
        let idx = if linux && leader.linux_leader_exit.is_some() && info.code == 0 && info.pid != 0 {
            let workers = sched.threads.iter().enumerate().filter(|(_, t)| {
                t.pd_shared && t.process_serial == leader.process_serial
                    && t.page_directory == leader.page_directory && t.page_directory.is_some()
                    && t.state != ThreadState::Terminated && !t.retirement_requested()
                    && !t.fd_table_released
            });
            workers.min_by_key(|(_, t)| t.signals.blocked & signal_bit(sig) != 0)
                .map_or(idx, |(i, _)| i)
        } else {
            idx
        };

        // A sender outside the receiver's PID namespace has no visible PID.
        // Translate before it can exit or be reaped.
        if let Some(ns) = sched.threads[idx].linux_identity.pids.as_ref().filter(|_| info.code != SI_TIMER) {
            if !sched.find_idx(info.pid).is_some_and(|sender| {
                ns.contains(sched.threads[sender].linux_identity.pids.as_deref())
            }) {
                info.pid = 0;
            }
        }
        queue_signal(&mut sched.threads[idx], sig, info)
    }
}

pub fn send_sigchld_to_thread(tid: u32, child_pid: u32, status: u32) -> bool {
    const CLD_EXITED: i32 = 1;

    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(thread) = sched.thread_by_tid_mut(tid) {
            queue_signal(
                thread,
                crate::ipc::signal::SIGCHLD,
                SignalInfo {
                    code: CLD_EXITED,
                    pid: child_pid,
                    uid: 0,
                    status,
                    value: 0,
                },
            );
            return true;
        }
    }
    false
}

/// Send a signal typed at a terminal to the processes of its foreground
/// group. While no shell has set one, or that group is gone, all Linux
/// processes of the terminal `pty_id` get it, except those that left it with
/// setsid.
pub(crate) fn send_terminal_signal(pty_id: u32, group: u32, sig: u32) {
    const SI_KERNEL: i32 = 0x80;
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return };
    let live = |t: &Thread| t.abi.is_linux() && !t.pd_shared && t.state != ThreadState::Terminated;
    let member = |t: &Thread| group != 0 && t.linux_job.pgid == group;
    let by_group = sched.threads.iter().any(|t| live(t) && member(t));
    // Without a parent in the same session, usually the shell, nobody could
    // continue a stopped group. POSIX calls it orphaned.
    let orphaned = !by_group || !sched.threads.iter().any(|t| live(t) && member(t)
        && sched.find_idx(t.parent_tid).map(|i| &*sched.threads[i]).is_some_and(|p| {
            live(p) && !member(p) && p.linux_job.sid == t.linux_job.sid
        }));
    let mut last = 0;
    // Walking by TID needs no allocation under the lock.
    while let Some(tid) = sched.threads.iter().filter(|t| {
        t.tid > last && live(t) && if by_group {
            member(t)
        } else {
            pty_id != 0 && t.pty_id == pty_id && !t.linux_job.detached
        }
    }).map(|t| t.tid).min() {
        last = tid;
        if sig == crate::ipc::signal::SIGTSTP && orphaned && sched.find_idx(tid).is_some_and(|i| {
            sched.threads[i].signals.get_handler(sig) == crate::ipc::signal::SIG_DFL
        }) {
            continue;
        }
        sched.deliver_thread_signal(tid, sig, SignalInfo { code: SI_KERNEL, ..SignalInfo::empty() });
    }
}

/// Whether a program with this terminal still runs. A Linux service that left
/// it does not count.
pub fn pty_in_use(pty_id: u32) -> bool {
    SCHEDULER.lock().as_ref().is_some_and(|sched| {
        sched.threads.iter().any(|t| {
            t.pty_id == pty_id && !(t.abi.is_linux() && t.linux_job.detached) && t.state != ThreadState::Terminated
        })
    })
}

/// Whether a Linux program with this terminal runs.
pub fn pty_has_linux(pty_id: u32) -> bool {
    SCHEDULER.lock().as_ref().is_some_and(|sched| {
        sched.threads.iter().any(|t| {
            t.pty_id == pty_id && t.abi.is_linux() && !t.linux_job.detached && t.state != ThreadState::Terminated
        })
    })
}

/// Send a signal to every live thread attached to the given PTY.
pub fn send_signal_to_pty(pty_id: u32, sig: u32) -> u32 {
    if pty_id == 0 {
        return 0;
    }
    let mut sent = 0u32;
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        for thread in sched
            .threads
            .iter_mut()
            // Workers know the terminal, but their program gets the signal once.
            .filter(|thread| thread.pty_id == pty_id && (thread.abi.is_linux() || !thread.pd_shared))
        {
            queue_signal(thread, sig, SignalInfo::empty());
            sent = sent.saturating_add(1);
        }
    }
    sent
}

/// Dequeue the lowest-numbered pending, unblocked signal for the current thread.
pub fn current_signal_dequeue() -> Option<u32> {
    if cached_empty(super::accessors::current_tid()) {
        return None;
    }
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            let thread = &mut sched.threads[idx];
            let sig = thread.signals.dequeue();
            remember_empty(thread.tid, &thread.signals);
            return sig;
        }
    }
    None
}

/// Get the handler address for a signal on the current thread.
pub fn current_signal_handler(sig: u32) -> u64 {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            return sched.threads[idx].signals.get_handler(sig);
        }
    }
    crate::ipc::signal::SIG_DFL
}

/// Set a signal handler on the current thread. Returns the old handler.
pub fn current_signal_set_handler(sig: u32, handler: u64) -> u64 {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            return sched.threads[idx].signals.set_handler(sig, handler);
        }
    }
    crate::ipc::signal::SIG_DFL
}

/// Get the full signal action for the current thread.
pub fn current_signal_action(sig: u32) -> (u64, u64, u64, u64) {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            return sched.threads[idx].signals.get_action(sig);
        }
    }
    (crate::ipc::signal::SIG_DFL, 0, 0, 0)
}

pub fn current_signal_info(sig: u32) -> SignalInfo {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            return sched.threads[idx].signals.get_info(sig);
        }
    }
    SignalInfo::empty()
}

/// Set the full signal action on the current thread.
pub fn current_signal_set_action(
    sig: u32,
    handler: u64,
    flags: u64,
    restorer: u64,
    mask: u64,
) -> (u64, u64, u64, u64) {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            let current = &sched.threads[idx];
            let pd = current.page_directory;
            let group = current.signals.disposition_group;
            let old = current.signals.get_action(sig);
            if current.abi.is_linux() && pd.is_some() {
                // NPTL installs its cancellation disposition lazily, after
                // another thread may already have entered a blocking syscall.
                for peer in &mut sched.threads {
                    if peer.page_directory == pd && peer.abi.is_linux()
                        && peer.signals.disposition_group == group
                    {
                        peer.signals.set_action(sig, handler, flags, restorer, mask);
                    }
                }
                return old;
            }
            return sched.threads[idx].signals.set_action(sig, handler, flags, restorer, mask);
        }
    }
    (crate::ipc::signal::SIG_DFL, 0, 0, 0)
}

/// Read or replace the calling thread's Linux alternate signal stack.
pub fn current_altstack(new: Option<(u64, u64)>) -> (u64, u64) {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(get_cpu_id()) {
            let slot = &mut sched.threads[idx].signals.altstack;
            let old = *slot;
            if let Some(stack) = new {
                *slot = stack;
            }
            return old;
        }
    }
    (0, 0)
}

/// Get the current thread's blocked signal mask.
pub fn current_signal_get_blocked() -> u64 {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            return sched.threads[idx].signals.blocked;
        }
    }
    0
}

/// Set the current thread's blocked signal mask. Returns the old mask.
pub fn current_signal_set_blocked(new_mask: u64) -> u64 {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            let old = sched.threads[idx].signals.blocked;
            sched.threads[idx].signals.blocked = new_mask;
            return old;
        }
    }
    0
}

/// The signal sets of any thread.
pub fn signal_sets(tid: u32) -> Option<crate::ipc::signal::SignalSets> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    Some(sched.threads[sched.find_idx(tid)?].signals.sets())
}

/// Linux rt_sigpending exposes the blocked subset, including signals which
/// have not yet been consumed by a masked wait.
pub fn current_signal_pending_blocked() -> u64 {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return 0 };
    let Some(i) = sched.current_idx(get_cpu_id()) else { return 0 };
    let state = &sched.threads[i].signals;
    state.pending() & state.blocked
}

/// signalfd is a view of the calling task's pending set, never a queue
/// owned by the descriptor's creator. Do not mix in other parents' SIGCHLD.
pub(crate) fn current_signalfd_ready(mask: u64) -> (bool, u64) {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return (false, 0) };
    let Some(i) = sched.current_idx(get_cpu_id()) else { return (false, 0) };
    let state = &sched.threads[i].signals;
    if state.pending() & mask == 0 {
        return (false, 0);
    }
    let mut bits = mask;
    let mut sequence = 0u64;
    while bits != 0 {
        sequence += state.arrivals[bits.trailing_zeros() as usize] as u64;
        bits &= bits - 1;
    }
    (true, sequence)
}

/// Select, copy metadata, and remove one signal under a single lock.
pub(crate) fn current_signalfd_dequeue(mask: u64) -> Option<(u32, SignalInfo)> {
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let i = sched.current_idx(get_cpu_id())?;
    let t = &mut sched.threads[i];
    let record = t.signals.take_matching(mask)?;
    remember_empty(t.tid, &t.signals);
    Some(record)
}

fn defer_mask_restore(thread: &mut Thread, mask: u64) {
    slot(thread.tid).store(0, Ordering::Release);
    thread.signals.wait_restore_mask = Some(mask);
}

pub fn restore_mask_after_linux_wait(mask: u64) {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(i) = sched.current_idx(get_cpu_id()) {
            defer_mask_restore(&mut sched.threads[i], mask);
        }
    }
}

#[inline]
pub(crate) fn no_signal_for_return() -> bool {
    cached_empty(super::accessors::current_tid())
}

/// Select under the temporary mask before restoring the original mask for
/// the signal frame. Reversing this order can lose the interrupt in ppoll.
pub fn linux_signal_for_return() -> Option<(u32, u64, u64)> {
    if cached_empty(super::accessors::current_tid()) {
        return None;
    }
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let i = sched.current_idx(get_cpu_id())?;
    select_return_signal(&mut sched.threads[i])
}

fn select_return_signal(thread: &mut Thread) -> Option<(u32, u64, u64)> {
    if thread.linux_retire_requested {
        return None;
    }
    let state = &mut thread.signals;
    let active = state.blocked;
    let sig = state.dequeue();
    if let Some(mask) = state.wait_restore_mask.take() {
        state.blocked = mask;
    }
    remember_empty(thread.tid, state);
    Some((sig?, active, state.blocked))
}

/// Check if the current thread has any pending, unblocked signals.
pub fn current_has_pending_signal() -> bool {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            return sched.threads[idx].linux_retire_requested || sched.threads[idx].signals.has_pending();
        }
    }
    false
}

pub fn current_signal_interrupts_io() -> bool {
    let guard = SCHEDULER.lock();
    guard.as_ref().is_some_and(|sched| {
        sched.current_idx(get_cpu_id()).is_some_and(|idx| {
            sched.threads[idx].linux_retire_requested || sched.threads[idx].signals.interrupts_io()
        })
    })
}

/// Registration and delivery are serialized with exit and reparenting.
pub(crate) fn current_linux_pdeathsig(new: Option<u8>) -> u8 {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return 0 };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return 0 };
    let sig = &mut sched.threads[idx].linux_pdeathsig;
    if let Some(value) = new {
        *sig = value;
    }
    *sig
}

/// Registration is serialized with fork, pthread publication and reparenting.
pub(crate) fn current_linux_subreaper(new: Option<bool>) -> bool {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return false };
    if let Some(enabled) = new {
        let Some(pd) = sched.threads[idx].page_directory else { return false };
        for t in &mut sched.threads {
            if t.page_directory == Some(pd) {
                t.linux_subreaper = enabled;
            }
        }
    }
    sched.threads[idx].linux_subreaper
}

/// Set parent_tid on a thread (for fork/spawn child).
pub fn set_thread_parent_tid(tid: u32, parent: u32) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(thread) = sched.thread_by_tid_mut(tid) {
            thread.parent_tid = parent;
        }
    }
}

/// Nobody asks for the exit status of this helper, see `Thread::unwatched_helper`.
/// It serves the whole process, so it outlives the thread that started it.
pub fn mark_unwatched_helper(tid: u32) {
    if let Some(sched) = SCHEDULER.lock().as_mut() {
        sched.adopt_helper(tid);
    }
}

impl Scheduler {
    pub(super) fn adopt_helper(&mut self, tid: u32) {
        let Some(helper) = self.find_idx(tid) else { return };
        self.threads[helper].unwatched_helper = true;
        let starter = self.find_idx(self.threads[helper].parent_tid).map(|i| &self.threads[i]);
        let Some(pd) = starter.filter(|t| t.pd_shared).and_then(|t| t.page_directory) else { return };
        let leader = self.threads.iter().find(|t| {
            t.page_directory == Some(pd) && !t.pd_shared && t.state != ThreadState::Terminated
        });
        if let Some(leader) = leader.map(|t| t.tid) {
            self.threads[helper].parent_tid = leader;
        }
    }
}

/// Detach a child from its parent. Only succeeds if `parent_tid` matches.
/// Sets the child's parent_tid to 0 so it won't be cascade-killed.
/// Returns 0 on success, u32::MAX on error.
pub fn detach_child(parent_tid: u32, child_tid: u32) -> u32 {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(thread) = sched.thread_by_tid_mut(child_tid) {
            if thread.parent_tid == parent_tid {
                thread.parent_poll_tid = 0;
                thread.parent_tid = 0;
                return 0;
            }
        }
    }
    u32::MAX
}

/// Get the current thread's parent TID.
pub fn current_parent_tid() -> u32 {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            return sched.threads[idx].parent_tid;
        }
    }
    0
}

/// Set signal state on a thread (for fork child — inherits handler table, clears pending).
pub fn set_thread_signals(tid: u32, signals: crate::ipc::signal::SignalState) {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(thread) = sched.thread_by_tid_mut(tid) {
            // Fork child inherits handler table and blocked mask, but pending signals are cleared
            thread.signals.altstack = signals.altstack;
            thread.signals.handlers = signals.handlers;
            thread.signals.flags = signals.flags;
            thread.signals.restorers = signals.restorers;
            thread.signals.masks = signals.masks;
            thread.signals.blocked = signals.blocked;
            thread.signals.clear_pending(u64::MAX);
        }
    }
}

/// Reset caught signal handlers on successful execve().
///
/// Ignored dispositions and the blocked mask intentionally survive exec, but
/// user handler addresses belong to the old executable image.
pub fn current_signal_reset_caught_for_exec() {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        let cpu = get_cpu_id();
        if let Some(idx) = sched.current_idx(cpu) {
            sched.threads[idx].signals.reset_caught_for_exec();
        }
    }
}

/// Check if a thread exists (for kill(pid, 0) semantics).
pub fn thread_exists(tid: u32) -> bool {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        return sched
            .threads
            .iter()
            .any(|t| t.tid == tid && t.state != ThreadState::Terminated);
    }
    false
}

/// The thread has ended and no processor runs it any more. An ended thread
/// goes on in the kernel until its processor takes notice.
pub fn thread_is_gone(tid: u32) -> bool {
    SCHEDULER.lock().as_ref().is_some_and(|sched| {
        !sched.threads.iter().any(|t| t.tid == tid && t.state != ThreadState::Terminated)
            && !sched.per_cpu.iter().any(|cpu| cpu.current_tid == Some(tid))
    })
}

/// Get the parent_tid for a specific thread (for SIGCHLD delivery on exit).
pub fn get_thread_parent_tid(tid: u32) -> u32 {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        if let Some(thread) = sched.thread_by_tid(tid) {
            return thread.parent_tid;
        }
    }
    0
}

/// The parent of a thread, its user, and whether it is a Linux program.
pub fn origin(tid: u32) -> Option<(u32, u16, bool)> {
    let guard = SCHEDULER.lock();
    let thread = guard.as_ref()?.thread_by_tid(tid)?;
    Some((thread.parent_tid, thread.uid, thread.abi.is_linux()))
}

/// Stop the current thread (SIGTSTP/SIGSTOP default action).
/// Sets state to Stopped and yields the CPU. The thread will not be
/// scheduled again until it receives SIGCONT.
pub fn stop_current_thread(sig: u32) {
    {
        let mut guard = SCHEDULER.lock();
        let cpu_id = get_cpu_id();
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => return,
        };
        if let Some(idx) = sched.current_idx(cpu_id) {
            if sched.threads[idx].retirement_requested()
                || sched.threads[idx].worker_start != WorkerStart::Normal
            {
                return;
            }
            if sched.threads[idx].abi.is_linux() {
                sched.linux_set_stopped(idx, Some(sig));
                return; // stops on the way back to user mode
            }
            crate::serial_verbose_println!(
                "Signal {}: stopping current T{}",
                sig,
                sched.threads[idx].tid
            );
            sched.threads[idx].state.set(ThreadState::Stopped);
            sched.threads[idx].context.save_complete = 0;
            // Wake any waitpid waiter so it can see the stopped state
            if let Some(waiter_tid) = sched.threads[idx].exit_waiter_tid {
                sched.wake_thread_inner(waiter_tid);
            }
        }
    }
    schedule();
}

/// Check if a thread is in Stopped state.
pub fn is_thread_stopped(tid: u32) -> bool {
    let guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_ref() {
        if let Some(thread) = sched.thread_by_tid(tid) {
            return thread.state == ThreadState::Stopped || thread.linux_stopped;
        }
    }
    false
}

#[cfg(feature = "kunit")]
pub fn kunit_signal_return_cache(ctx: &mut crate::kunit::TestContext) {
    use crate::ipc::signal::{SIGCHLD, SIGUSR1};

    let mut t = super::kunit_make_movable_user_thread(ThreadState::Running, 0, 0);
    let tid = t.tid;
    let collision = tid + SIGNAL_CACHE_SLOTS as u32;
    let mask = signal_bit(SIGUSR1);
    let _guard = SCHEDULER.lock();
    ctx.expect_true(select_return_signal(&mut t).is_none(), "empty return");
    ctx.expect_true(cached_empty(tid), "remembered empty queue");
    ctx.expect_false(cached_empty(collision), "collision needs locked lookup");
    t.signals.blocked = mask;
    queue_signal(&mut t, SIGUSR1, SignalInfo::empty());
    ctx.expect_false(cached_empty(tid), "send invalidates the empty queue");
    ctx.expect_true(select_return_signal(&mut t).is_none(), "blocked signal waits");
    ctx.expect_false(cached_empty(tid), "blocked signal remains visible");
    t.signals.blocked = 0;
    defer_mask_restore(&mut t, mask);
    ctx.expect_true(
        select_return_signal(&mut t) == Some((SIGUSR1, 0, mask)),
        "select before restoring the old mask",
    );
    ctx.expect_true(cached_empty(tid), "last signal consumed");
    defer_mask_restore(&mut t, 0);
    ctx.expect_false(cached_empty(tid), "mask-only return needs a locked lookup");
    ctx.expect_true(select_return_signal(&mut t).is_none(), "mask-only return");
    ctx.expect_eq(t.signals.blocked, 0, "mask restored without a signal");
    queue_signal(&mut t, SIGCHLD, SignalInfo::empty());
    remember_empty(collision, &crate::ipc::signal::SignalState::new());
    ctx.expect_false(cached_empty(tid), "colliding TID cannot hide a signal");
    ctx.expect_true(
        select_return_signal(&mut t) == Some((SIGCHLD, 0, 0)),
        "child exit wakes signal delivery",
    );
    // sigwait sleeps with its signals blocked. Only those may end it.
    t.signals.blocked = !0;
    t.signal_wait = mask;
    queue_signal(&mut t, SIGCHLD, SignalInfo::empty());
    ctx.expect_false(signal_ends_sleep(&t), "another blocked signal does not end sigwait");
    queue_signal(&mut t, SIGUSR1, SignalInfo::empty());
    ctx.expect_true(signal_ends_sleep(&t), "an awaited signal ends sigwait");
    t.signal_wait = 0;
    ctx.expect_false(signal_ends_sleep(&t), "a blocked signal ends no other sleep");
    slot(tid).store(0, Ordering::Release);
}
