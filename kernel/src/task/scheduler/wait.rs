//! Waiting / sleeping: waitpid, sleep_until, block_current_thread.

use super::{get_cpu_id, schedule, PER_CPU_HAS_THREAD, SCHEDULER};
use crate::arch::hal::MAX_CPUS;
use crate::task::thread::ThreadState;
use core::sync::atomic::Ordering;

#[derive(Clone, Copy)]
struct WaitThreadSnapshot {
    tid: u32,
    state: ThreadState,
    exit: u32,
    waiter: u32,
    retain: bool,
    last_cpu: usize,
    name: [u8; 32],
    args: [u8; 64],
    linux_fs_base: u64,
}

impl WaitThreadSnapshot {
    const fn empty() -> Self {
        Self {
            tid: 0,
            state: ThreadState::Terminated,
            exit: u32::MAX,
            waiter: 0,
            retain: false,
            last_cpu: 0,
            name: [0; 32],
            args: [0; 64],
            linux_fs_base: 0,
        }
    }
}

fn cstr_debug(bytes: &[u8]) -> &str {
    let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    core::str::from_utf8(&bytes[..len]).unwrap_or("?")
}

/// A live parent already keeps an ordinary process waitable. Record its
/// poll separately so detaching can drop it without losing a foreign poll.
fn register_poll(child: &mut crate::task::thread::Thread, caller: Option<u32>) {
    if child.is_user && !child.pd_shared && child.abi == crate::task::abi::AbiPersonality::AnyOs
        && child.parent_tid != 0 && caller == Some(child.parent_tid)
    {
        child.parent_poll_tid = child.parent_tid;
    } else {
        child.retain_exit_status = true;
    }
}

#[inline]
fn consume_exit_status(thread: &mut crate::task::thread::Thread) -> u32 {
    let code = thread.exit_code.unwrap_or(0);
    thread.exit_code = None;
    thread.exit_waiter_tid = None;
    thread.retain_exit_status = false;
    thread.parent_poll_tid = 0;
    // Once waitpid/wait4 consumes a status, the child is reaped from the
    // parent's point of view. Keep the Thread object around until the deferred
    // reaper can safely drop its stack, but do not let future wait4(-1) calls
    // see it as a child and block forever.
    thread.parent_tid = 0;
    code
}

/// Emit a compact wait4 diagnostic from the scheduler's point of view.
///
/// This is intentionally serial-only and small: when shells get stuck in a
/// wait loop, the important question is whether the current thread still owns
/// any waitable children, and what state/exit-code they carry.
pub fn debug_wait4_snapshot(tag: &str, pid: i64, options: u64) {
    let mut child_count = 0u32;
    let mut waitable_count = 0u32;
    let mut current = WaitThreadSnapshot::empty();
    let mut children = [WaitThreadSnapshot::empty(); 8];
    let mut printed = 0usize;
    let cpu_id = get_cpu_id();
    let current_tid;
    {
        let guard = SCHEDULER.lock();
        let sched = match guard.as_ref() {
            Some(s) => s,
            None => {
                crate::serial_verbose_println!(
                    "lxe linux wait4-debug {}: scheduler unavailable pid={} options={:#x}",
                    tag,
                    pid,
                    options
                );
                return;
            }
        };
        current_tid = sched.per_cpu[cpu_id].current_tid.unwrap_or(0);
        if let Some(t) = sched.threads.iter().find(|t| t.tid == current_tid) {
            let mut args = [0u8; 64];
            let line = t.args.as_deref().unwrap_or("").as_bytes();
            let args_copy_len = line.len().min(args.len() - 1);
            args[..args_copy_len].copy_from_slice(&line[..args_copy_len]);
            current = WaitThreadSnapshot {
                tid: t.tid,
                state: t.state.get(),
                exit: t.exit_code.unwrap_or(u32::MAX),
                waiter: t.exit_waiter_tid.unwrap_or(0),
                retain: t.retain_exit_status,
                last_cpu: t.last_cpu,
                name: t.name,
                args,
                linux_fs_base: t.linux_fs_base,
            };
        }
        for t in sched.threads.iter() {
            if t.parent_tid == current_tid && !t.pd_shared {
                child_count += 1;
                if t.state == ThreadState::Terminated && t.exit_code.is_some() {
                    waitable_count += 1;
                }
                if printed < children.len() {
                    let mut args = [0u8; 64];
                    let line = t.args.as_deref().unwrap_or("").as_bytes();
                    let args_copy_len = line.len().min(args.len() - 1);
                    args[..args_copy_len].copy_from_slice(&line[..args_copy_len]);
                    children[printed] = WaitThreadSnapshot {
                        tid: t.tid,
                        state: t.state.get(),
                        exit: t.exit_code.unwrap_or(u32::MAX),
                        waiter: t.exit_waiter_tid.unwrap_or(0),
                        retain: t.retain_exit_status,
                        last_cpu: t.last_cpu,
                        name: t.name,
                        args,
                        linux_fs_base: t.linux_fs_base,
                    };
                    printed += 1;
                }
            }
        }
    }

    crate::serial_verbose_println!(
        "lxe linux wait4-debug {}: cpu={} current_tid={} name='{}' args='{}' fs_base={:#x} pid={} options={:#x} children={} waitable={}",
        tag,
        cpu_id,
        current_tid,
        cstr_debug(&current.name),
        cstr_debug(&current.args),
        current.linux_fs_base,
        pid,
        options,
        child_count,
        waitable_count
    );

    for child in children.iter().take(printed) {
        crate::serial_verbose_println!(
            "lxe linux wait4-debug {}: child tid={} name='{}' args='{}' fs_base={:#x} state={:?} exit={} waiter={} retain={} last_cpu={}",
            tag,
            child.tid,
            cstr_debug(&child.name),
            cstr_debug(&child.args),
            child.linux_fs_base,
            child.state,
            child.exit,
            child.waiter,
            child.retain,
            child.last_cpu
        );
    }
    if child_count as usize > children.len() {
        crate::serial_verbose_println!("lxe linux wait4-debug {}: ... more children omitted", tag);
    }
}

/// A backstop sleep deadline (~100 ms in timer ticks) for blocking waits.
///
/// `waitpid`/`waitpid_any` are woken promptly by the child's exit (see
/// `exit_current` -> `wake_thread_inner`). The deadline is purely a safety net:
/// if that wake is ever lost (a Blocked-state race, a dropped deferred wake, or
/// a kick IPI that does not land under heavy load), the sleeper-wake re-readies
/// the waiter within ~100 ms so it re-checks — turning what used to be a
/// PERMANENT hang (`wake_at_tick = None`, observed as a frozen LXE bootstrap)
/// into at most a ~100 ms delay. Re-armed every iteration, so a long-running
/// child costs only ~10 wake-ups/sec, not a busy poll.
#[inline]
fn wait_backstop_deadline() -> u32 {
    let interval = (crate::arch::hal::timer_frequency_hz() / 10).max(1) as u32;
    crate::arch::hal::timer_current_ticks().wrapping_add(interval)
}

/// A Linux thread can wait for a process forked by any member of its
/// thread group. Keep selection and reaping under a single lock so that
/// WNOWAIT observers never consume a status another thread still needs.
pub(crate) enum LinuxChildStatus {
    Missing,
    Running,
    /// A signal has to be handled first. The call may be restarted after it.
    Interrupted,
    /// `ticks`: CPU time of the child and of its own children, and the user part.
    Exited { pid: u32, uid: u32, code: u32, ticks: (u64, u64) },
    /// Stopped by this signal, or LINUX_CONTINUED
    Job { pid: u32, uid: u32, event: u32 },
}

/// The changes of state that a wait call asks for.
#[derive(Clone, Copy)]
pub(crate) struct LinuxChanges {
    pub exited: bool,
    pub stopped: bool,
    pub continued: bool,
}

impl LinuxChanges {
    /// WUNTRACED (WSTOPPED) and WCONTINUED
    pub(crate) fn from_options(options: u64, exited: bool) -> Self {
        Self { exited, stopped: options & 2 != 0, continued: options & 8 != 0 }
    }

    fn include(self, event: u32) -> bool {
        event != 0 && if event == super::LINUX_CONTINUED { self.continued } else { self.stopped }
    }
}

// Linux exit()/exit_group() already truncate the status to eight bits.
// Reserve a separate range to distinguish a signal from exit(128 + sig).
pub(crate) const fn linux_signal_exit(sig: u32) -> u32 {
    0x5343_0000 | sig
}

pub(crate) const LINUX_SECCOMP_EXIT: u32 = linux_signal_exit(31);

/// kill_thread records a sentinel outside the eight-bit exit() range.
/// Once a child has exited this cannot mean "still running".
pub(crate) fn linux_exit_info(code: u32) -> (u32, u32) {
    if (linux_signal_exit(1)..=linux_signal_exit(64)).contains(&code) {
        return (2, code & 0xff); // CLD_KILLED
    }
    if code == u32::MAX - 1 {
        (2, crate::ipc::signal::SIGKILL) // CLD_KILLED
    } else {
        (1, code & 0xff) // CLD_EXITED
    }
}

/// Which children a wait call is about, in native IDs.
#[derive(Clone, Copy)]
pub(crate) enum LinuxChildren {
    Any,
    Process(u32),
    Group(u32),
    PidFd(super::pidfd::Target),
}

impl LinuxChildren {
    /// The first argument of waitpid. None when no such child can exist.
    pub(crate) fn from_pid(pid: i32) -> Option<Self> {
        Some(match pid {
            -1 => Self::Any,
            0 => Self::Group(super::linux_job(super::current_tid())?.pgid),
            1.. => Self::Process(super::linux_pid_native(pid as u32)?),
            _ => Self::Group(super::linux_group_native(pid.unsigned_abs())?),
        })
    }
}

pub(crate) fn linux_wait_child(
    target: LinuxChildren,
    changes: LinuxChanges,
    nonblock: bool,
    keep: bool,
) -> LinuxChildStatus {
    use LinuxChildStatus::*;
    loop {
        {
            let mut guard = SCHEDULER.lock();
            let Some(sched) = guard.as_mut() else {
                return Missing;
            };
            let cpu = get_cpu_id();
            let Some(me) = sched.current_idx(cpu) else {
                return Missing;
            };
            let caller = &sched.threads[me];
            if caller.retirement_requested() {
                return Missing;
            }
            let waiter = caller.tid;
            let pd = caller.page_directory;
            let mut found = false;
            let mut waiting_for_worker = false;
            for i in 0..sched.threads.len() {
                let t = &sched.threads[i];
                let wanted = match target {
                    LinuxChildren::Any => true,
                    LinuxChildren::PidFd(handle) => handle.matches_child(t),
                    LinuxChildren::Process(tid) => tid == t.tid,
                    LinuxChildren::Group(pgid) => pgid == t.linux_job.pgid,
                };
                if t.pd_shared || t.parent_tid == 0 || !wanted {
                    continue;
                }
                if t.parent_tid != waiter
                    && !(pd.is_some()
                        && sched
                            .find_idx(t.parent_tid)
                            .is_some_and(|p| sched.threads[p].page_directory == pd))
                {
                    continue;
                }
                if t.state == ThreadState::Terminated {
                    let Some(code) = t.exit_code.filter(|_| changes.exited) else { continue };
                    // A leader can exit while a worker is still running.
                    // Even a thread pidfd must leave the process status intact.
                    if matches!(target, LinuxChildren::PidFd(_))
                        && super::pidfd::Target::child_still_live(sched, t)
                    {
                        found = true;
                        waiting_for_worker = true;
                        continue;
                    }
                    let pid = t.tid;
                    let uid = sched.threads[me]
                        .linux_identity
                        .shown(true, t.linux_real_uid);
                    let child = &sched.threads[i];
                    let ticks = (
                        child.cpu_ticks as u64 + child.linux_retired_ticks + child.linux_children_ticks.0,
                        child.user_ticks() + child.linux_retired_user + child.linux_children_ticks.1,
                    );
                    if !keep {
                        consume_exit_status(&mut sched.threads[i]);
                        let leader = sched.threads.iter()
                            .position(|t| pd.is_some() && t.page_directory == pd && !t.pd_shared)
                            .unwrap_or(me);
                        let sum = &mut sched.threads[leader].linux_children_ticks;
                        *sum = (sum.0 + ticks.0, sum.1 + ticks.1);
                    }
                    return Exited { pid, uid, code, ticks };
                }
                if changes.include(t.linux_job_event) {
                    let (pid, event) = (t.tid, t.linux_job_event);
                    let uid = sched.threads[me].linux_identity.shown(true, t.linux_real_uid);
                    if !keep {
                        sched.threads[i].linux_job_event = 0;
                    }
                    return Job { pid, uid, event };
                }
                found = true;
                if !nonblock {
                    sched.threads[i].exit_waiter_tid = Some(waiter);
                }
            }
            if !found {
                return Missing;
            }
            if nonblock {
                return Running;
            }
            // Signals are queued under this lock, so none is lost before sleeping.
            if sched.threads[me].signals.interrupts_io() {
                return Interrupted;
            }
            let backstop = wait_backstop_deadline();
            let current = &mut sched.threads[me];
            current.last_cpu = cpu;
            current.state.set(ThreadState::Blocked);
            current.context.save_complete = 0;
            super::arm_sleeper(current, backstop);
            // The leader cannot wake another waiter once it has terminated.
            // Subscribe to the worker's exit under this same lock.
            current.awaits_end = waiting_for_worker;
        }
        schedule();
    }
}

/// Wait for a thread to terminate and return its exit code.
pub fn waitpid(tid: u32) -> u32 {
    loop {
        {
            crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_WAITPID);
            let mut guard = SCHEDULER.lock();
            let cpu_id = get_cpu_id();
            let sched = match guard.as_mut() {
                Some(s) => s,
                None => return u32::MAX,
            };
            if sched.current_idx(cpu_id).is_some_and(|i| sched.threads[i].linux_retire_requested) {
                return u32::MAX;
            }
            match sched.threads.iter_mut().find(|t| t.tid == tid) {
                Some(target) => {
                    if target.state == ThreadState::Terminated {
                        return if target.exit_code.is_some() {
                            consume_exit_status(target)
                        } else {
                            u32::MAX
                        };
                    }
                }
                None => return u32::MAX,
            }
            // Register as the exit waiter and block with a backstop deadline.
            if let Some(current_tid) = sched.per_cpu[cpu_id].current_tid {
                if let Some(target) = sched.threads.iter_mut().find(|t| t.tid == tid) {
                    target.exit_waiter_tid = Some(current_tid);
                }
                if let Some(idx) = sched.current_idx(cpu_id) {
                    // CRITICAL: Set Blocked FIRST, then clear save_complete
                    // (see the original rationale: avoids a Ready+unsaved race).
                    let backstop = wait_backstop_deadline();
                    sched.threads[idx].last_cpu = cpu_id;
                    sched.threads[idx].state.set(ThreadState::Blocked);
                    sched.threads[idx].context.save_complete = 0;
                    super::arm_sleeper(&mut sched.threads[idx], backstop);
                }
            }
        }
        // Yield; woken by the child's exit OR the backstop deadline, then loop.
        schedule();
    }
}

/// Wait for ANY child of the current thread to terminate.
/// Returns (child_tid, exit_code), or (u32::MAX, u32::MAX) if no children.
pub fn waitpid_any() -> (u32, u32) {
    let current_tid;
    {
        crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_WAITPID_ANY);
        let mut guard = SCHEDULER.lock();
        let cpu_id = get_cpu_id();
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => return (u32::MAX, u32::MAX),
        };
        current_tid = match sched.per_cpu[cpu_id].current_tid {
            Some(t) => t,
            None => return (u32::MAX, u32::MAX),
        };
        if sched.current_idx(cpu_id).is_some_and(|i| sched.threads[i].linux_retire_requested) {
            return (u32::MAX, u32::MAX);
        }

        // Check for already-terminated children
        if let Some(child_idx) = sched.threads.iter().position(|t| {
            t.parent_tid == current_tid
                && !t.pd_shared
                && t.state == ThreadState::Terminated
                && t.exit_code.is_some()
        }) {
            let child_tid = sched.threads[child_idx].tid;
            let code = consume_exit_status(&mut sched.threads[child_idx]);
            return (child_tid, code);
        }

        // Check if any wait-relevant children exist at all. A terminated child
        // whose exit_code is already consumed is no longer waitable.
        let has_children = sched.threads.iter().any(|t| {
            t.parent_tid == current_tid
                && !t.pd_shared
                && (t.state != ThreadState::Terminated || t.exit_code.is_some())
        });
        if !has_children {
            return (u32::MAX, u32::MAX);
        }

        // Set blocking waiters on all non-terminated children so exit_current wakes us.
        for t in sched.threads.iter_mut() {
            if t.parent_tid == current_tid && !t.pd_shared && t.state != ThreadState::Terminated {
                t.exit_waiter_tid = Some(current_tid);
            }
        }

        // Block current thread with a backstop deadline — Blocked first so no
        // CPU picks it, then clear save_complete (see waitpid for rationale).
        if let Some(idx) = sched.current_idx(get_cpu_id()) {
            let backstop = wait_backstop_deadline();
            sched.threads[idx].last_cpu = get_cpu_id();
            sched.threads[idx].state.set(ThreadState::Blocked);
            sched.threads[idx].context.save_complete = 0;
            super::arm_sleeper(&mut sched.threads[idx], backstop);
        }
    }
    // Yield; woken by a child's exit OR the backstop deadline, then re-check.
    schedule();
    loop {
        {
            crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_WAITPID_ANY);
            let mut guard = SCHEDULER.lock();
            let sched = match guard.as_mut() {
                Some(s) => s,
                None => return (u32::MAX, u32::MAX),
            };
            if sched.current_idx(get_cpu_id()).is_some_and(|i| sched.threads[i].linux_retire_requested) {
                return (u32::MAX, u32::MAX);
            }
            if let Some(child_idx) = sched.threads.iter().position(|t| {
                t.parent_tid == current_tid
                    && !t.pd_shared
                    && t.state == ThreadState::Terminated
                    && t.exit_code.is_some()
            }) {
                let child_tid = sched.threads[child_idx].tid;
                let code = consume_exit_status(&mut sched.threads[child_idx]);
                // Only this blocking call registered on every live sibling.
                // A later fault must not wake an unrelated wait by the parent.
                for sibling in &mut sched.threads {
                    if sibling.parent_tid == current_tid && !sibling.pd_shared
                        && sibling.exit_waiter_tid == Some(current_tid)
                    {
                        sibling.exit_waiter_tid = None;
                    }
                }
                return (child_tid, code);
            }
            // No children at all → ECHILD
            let has_children = sched.threads.iter().any(|t| {
                t.parent_tid == current_tid
                    && !t.pd_shared
                    && (t.state != ThreadState::Terminated || t.exit_code.is_some())
            });
            if !has_children {
                return (u32::MAX, u32::MAX);
            }
            // Re-register exit waiters and re-block with a fresh backstop
            // deadline so a lost child-exit wake recovers within ~100 ms.
            for t in sched.threads.iter_mut() {
                if t.parent_tid == current_tid
                    && !t.pd_shared
                    && t.state != ThreadState::Terminated
                {
                    t.exit_waiter_tid = Some(current_tid);
                }
            }
            if let Some(idx) = sched.current_idx(get_cpu_id()) {
                let backstop = wait_backstop_deadline();
                sched.threads[idx].last_cpu = get_cpu_id();
                sched.threads[idx].state.set(ThreadState::Blocked);
                sched.threads[idx].context.save_complete = 0;
                super::arm_sleeper(&mut sched.threads[idx], backstop);
            }
        }
        schedule();
    }
}

/// Non-blocking wait for any child (used by WNOHANG).
/// Returns (child_tid, exit_code), or (u32::MAX-1, u32::MAX-1) if children exist but none terminated.
pub fn try_waitpid_any() -> (u32, u32) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_TRY_WAITPID_ANY);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return (u32::MAX, u32::MAX),
    };
    let current_tid = match sched.per_cpu[get_cpu_id()].current_tid {
        Some(t) => t,
        None => return (u32::MAX, u32::MAX),
    };
    if let Some(child_idx) = sched.threads.iter().position(|t| {
        t.parent_tid == current_tid
            && !t.pd_shared
            && t.state == ThreadState::Terminated
            && t.exit_code.is_some()
    }) {
        let child_tid = sched.threads[child_idx].tid;
        let code = consume_exit_status(&mut sched.threads[child_idx]);
        return (child_tid, code);
    }
    let has_children = sched.threads.iter().any(|t| {
        t.parent_tid == current_tid
            && !t.pd_shared
            && (t.state != ThreadState::Terminated || t.exit_code.is_some())
    });
    if !has_children {
        (u32::MAX, u32::MAX)
    } else {
        for t in sched.threads.iter_mut() {
            if t.parent_tid == current_tid && !t.pd_shared && t.state != ThreadState::Terminated {
                register_poll(t, Some(current_tid));
            }
        }
        (u32::MAX - 1, u32::MAX - 1) // STILL_RUNNING equivalent
    }
}

/// Non-blocking check if a thread has terminated.
/// Also marks the target as retainable so the auto-reaper won't
/// discard the exit code before the caller can retrieve it.
pub fn try_waitpid(tid: u32) -> u32 {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_TRY_WAITPID);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return u32::MAX,
    };
    let caller = sched.per_cpu[get_cpu_id()].current_tid;
    if let Some(target) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        if target.state == ThreadState::Terminated {
            return if target.exit_code.is_some() {
                consume_exit_status(target)
            } else {
                u32::MAX
            };
        }
        if target.state == ThreadState::Stopped || target.linux_stopped {
            return u32::MAX - 2; // Stopped by signal
        }
        register_poll(target, caller);
        return u32::MAX - 1; // Still running
    }
    u32::MAX // Not found
}

/// Resolve an active PE process under the scheduler lock. A worker can
/// exit without ending the lifetime of handles in the other threads.
#[cfg(target_arch = "x86_64")]
fn windows_owner(sched: &super::Scheduler, caller: usize) -> Option<(u32, u64)> {
    let current = &sched.threads[caller];
    let pd = current.page_directory?;
    let leader = if current.pd_shared {
        sched.threads.iter().find(|t| {
            !t.pd_shared && t.page_directory == Some(pd) && t.state != ThreadState::Terminated
        })?
    } else {
        current
    };
    (leader.windows_generation != 0).then_some((leader.tid, leader.windows_generation))
}

/// Assign ownership before a newly loaded PE process becomes runnable.
/// Native launchers keep ordinary waitpid semantics.
#[cfg(target_arch = "x86_64")]
pub(crate) fn register_windows_process(tid: u32, windows_parent: bool) -> Option<()> {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let caller = sched.current_idx(get_cpu_id())?;
    let creator = sched.threads[caller].tid;
    let (owner, generation) = if windows_parent {
        windows_owner(sched, caller)?
    } else {
        (creator, 0)
    };
    let child = sched.thread_by_tid_mut(tid)?;
    if child.parent_tid != creator || child.pd_shared || child.state != ThreadState::Blocked {
        return None;
    }
    child.windows_generation =
        NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1)).ok()?;
    child.windows_parent_generation = generation;
    child.parent_tid = owner;
    Some(())
}

/// Called under SCHEDULER for both observing and terminating a child.
/// A reused parent TID or a sibling worker must not qualify as a child.
#[cfg(target_arch = "x86_64")]
pub(super) fn owned_windows_child(sched: &super::Scheduler, tid: u32) -> Option<usize> {
    let (owner, generation) = windows_owner(sched, sched.current_idx(get_cpu_id())?)?;
    let index = sched.find_idx(tid)?;
    let child = &sched.threads[index];
    if child.parent_tid != owner || child.windows_parent_generation != generation {
        return None;
    }
    use crate::task::abi::AbiPersonality::{WindowsI386, WindowsX86_64};
    if child.pd_shared || !matches!(child.abi, WindowsI386 | WindowsX86_64) {
        return None;
    }
    Some(index)
}

/// Descriptors and rights of a Windows process at the point of a handle
/// transfer. The caller verified its user and pins the WXE process identity
/// across this check, so a recycled address space cannot receive a handle.
#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_resources(
    tid: u32, pd: u64,
) -> Option<(super::Arc<super::Spinlock<super::FdTable>>, crate::task::capabilities::CapSet)> {
    use crate::task::abi::AbiPersonality::{WindowsI386, WindowsX86_64};
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let child = &sched.threads[sched.find_idx(tid)?];
    (matches!(child.abi, WindowsI386 | WindowsX86_64) && child.state != ThreadState::Terminated
        && !child.fd_table_released
        && child.page_directory.is_some_and(|p| p.as_u64() == pd))
        .then(|| (child.fd_table.clone(), child.capabilities))
}

/// Poll an owned PE child without conflating a DWORD exit code with a
/// waitpid sentinel. The WXE runtime caches the result for both handles.
#[cfg(target_arch = "x86_64")]
pub(crate) fn poll_windows_child(tid: u32, release: bool) -> Option<Option<u32>> {
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let index = owned_windows_child(sched, tid)?;
    let child = &mut sched.threads[index];
    if child.state == ThreadState::Terminated {
        child.exit_code?;
        return Some(Some(consume_exit_status(child)));
    }
    child.retain_exit_status = !release;
    if release {
        child.parent_tid = 0;
    }
    Some(None)
}

/// Mark the current thread Blocked with a wake deadline, but do NOT
/// invoke the scheduler. The caller must call [`schedule`] afterwards,
/// after dropping any subsystem locks.
///
/// This exists to close the missed-wakeup race in subsystems like
/// `tcp::recv`: the thread can publish its `waiting_tid` AND transition
/// to `Blocked` while still holding the subsystem lock, so an IRQ-driven
/// `try_wake_thread` call (which serializes through that same lock)
/// cannot observe a Ready thread.
pub fn prepare_to_block_until(wake_at: u32) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SLEEP_UNTIL);
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(idx) = sched.current_idx(cpu_id) {
        // Close the race between a group wake and arming a long futex or
        // syscall deadline. Unconditional I/O completion waits below must
        // still run to completion before a borrowed buffer can be released.
        if sched.threads[idx].retirement_requested() {
            return;
        }
        sched.threads[idx].last_cpu = cpu_id;
        sched.threads[idx].state.set(ThreadState::Blocked);
        sched.threads[idx].context.save_complete = 0;
        super::arm_sleeper(&mut sched.threads[idx], wake_at);
    }
}

/// Block the current thread until a tick, unless `ready` holds. It runs under
/// the lock that waking needs, so no wake can come between the two, and gets a
/// function that tells whether a thread still exists. The end of any thread or
/// process wakes the caller too. After true, call [`schedule`].
pub(crate) fn block_unless(wake_at: u32, ready: impl FnOnce(&dyn Fn(u32) -> bool) -> bool) -> bool {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(idx) = sched.current_idx(cpu_id) else { return false };
    if ready(&|tid| sched.find_idx(tid).is_some_and(|i| sched.threads[i].state != ThreadState::Terminated)) {
        return false;
    }
    arm_end_wait(&mut sched.threads[idx], cpu_id, wake_at);
    true
}

fn arm_end_wait(thread: &mut crate::task::thread::Thread, cpu_id: usize, wake_at: u32) {
    let wake_at = if thread.retirement_requested() {
        crate::arch::hal::timer_current_ticks().wrapping_add(1)
    } else {
        wake_at
    };
    // Same order as in sleep_until().
    thread.last_cpu = cpu_id;
    thread.state.set(ThreadState::Blocked);
    thread.context.save_complete = 0;
    super::arm_sleeper(thread, wake_at);
    thread.awaits_end = true;
}

/// Mark the leader before clearing its child TID can wake a joining worker.
pub(crate) fn begin_linux_leader_exit(code: u32) -> bool {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return false };
    let me = &mut sched.threads[idx];
    if me.pd_shared || !me.abi.is_linux() || me.retirement_requested() {
        return false;
    }
    me.linux_leader_exit = Some(code);
    true
}

/// Raw SYS_exit affects only the calling thread. Keep the leader available
/// for status publication until the last worker exits or requests group
/// retirement. Register under the same lock used by wake_for_end.
pub(crate) fn finish_linux_leader() {
    loop {
        {
            let mut guard = SCHEDULER.lock();
            let cpu = get_cpu_id();
            let Some(sched) = guard.as_mut() else { return };
            let Some(idx) = sched.current_idx(cpu) else { return };
            let me = &sched.threads[idx];
            if me.pd_shared || !me.abi.is_linux() || me.retirement_requested()
                || me.state != ThreadState::Running || me.page_directory.is_none()
            {
                return;
            }
            if !sched.threads.iter().any(|t| {
                t.pd_shared && t.process_serial == me.process_serial
                    && t.page_directory == me.page_directory && t.state != ThreadState::Terminated
            }) {
                return;
            }
            arm_end_wait(&mut sched.threads[idx], cpu, wait_backstop_deadline());
        }
        schedule();
    }
}

fn finishing_helper(child: &crate::task::thread::Thread, parent: u32) -> bool {
    child.parent_tid == parent && child.unwatched_helper && child.fd_table_released
        && child.is_user && !child.pd_shared && child.abi == crate::task::abi::AbiPersonality::AnyOs
        && child.state != ThreadState::Terminated
}

/// A pipe can reach EOF during descriptor cleanup, before the helper publishes
/// Terminated. Give only our already exiting helpers time to finish before
/// the normal child cascade. All children share one deadline.
pub(super) fn finish_windows_helpers() {
    if !super::current_thread_abi().is_windows() { return; }
    use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
    let start = timer_current_ticks();
    let limit = (timer_frequency_hz() as u32 / 10).max(1);
    loop {
        {
            let mut guard = SCHEDULER.lock();
            let cpu = get_cpu_id();
            let Some(sched) = guard.as_mut() else { return };
            let Some(idx) = sched.current_idx(cpu) else { return };
            let me = &sched.threads[idx];
            if me.pd_shared || me.state != ThreadState::Running || me.retirement_requested()
                || !sched.threads.iter().any(|child| finishing_helper(child, me.tid))
                || timer_current_ticks().wrapping_sub(start) >= limit
            {
                return;
            }
            arm_end_wait(&mut sched.threads[idx], cpu, start.wrapping_add(limit));
        }
        schedule();
    }
}

#[cfg(feature = "kunit")]
pub fn kunit_finishing_helper(ctx: &mut crate::kunit::TestContext) {
    let mut t = super::kunit_make_pinned_user_thread(ThreadState::Running, 0, 0);
    t.parent_tid = 123;
    t.unwatched_helper = true;
    ctx.expect_true(!finishing_helper(&t, 123), "a working helper still follows the cascade");
    t.fd_table_released = true;
    ctx.expect_true(finishing_helper(&t, 123), "native helper closing its pipe");
    ctx.expect_true(!finishing_helper(&t, 124), "another process owns the helper");
    t.unwatched_helper = false;
    ctx.expect_true(!finishing_helper(&t, 123), "ordinary child");
    t.unwatched_helper = true;
    t.state.set(ThreadState::Terminated);
    ctx.expect_true(!finishing_helper(&t, 123), "already finished");
}

/// Block the current thread until the given PIT tick is reached.
pub fn sleep_until(wake_at: u32) {
    {
        crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SLEEP_UNTIL);
        let mut guard = SCHEDULER.lock();
        let cpu_id = get_cpu_id();
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => return,
        };
        if let Some(idx) = sched.current_idx(cpu_id) {
            // CRITICAL: Set Blocked first, then clear save_complete
            // (same rationale as waitpid — no window where state==Ready
            // with save_complete==0).
            let wake_at = if sched.threads[idx].retirement_requested() {
                crate::arch::hal::timer_current_ticks().wrapping_add(1)
            } else {
                wake_at
            };
            sched.threads[idx].last_cpu = cpu_id;
            sched.threads[idx].state.set(ThreadState::Blocked);
            sched.threads[idx].context.save_complete = 0;
            super::arm_sleeper(&mut sched.threads[idx], wake_at);
        }
    }
    schedule();
}

/// Sleep like [`sleep_until`], but end early when a signal needs handling.
/// Returns whether one does. The check and the block share one lock hold, so
/// a signal cannot arrive unnoticed between them.
pub(crate) fn sleep_until_signal(wake_at: u32) -> bool {
    sleep_exactly_until_signal(wake_at, None)
}

/// Like [`sleep_until_signal`], but wake up at `exact` already, a value of
/// `local_timer::end_of`. The tick after it stays as a safety net.
pub(crate) fn sleep_exactly_until_signal(wake_at: u32, exact: Option<u64>) -> bool {
    if arm_exact_sleep(wake_at, exact) {
        return true;
    }
    schedule();
    arm_signal_sleep(None)
}

/// The first half of [`sleep_exactly_until_signal`], like [`arm_signal_sleep`].
pub(crate) fn arm_exact_sleep(wake_at: u32, exact: Option<u64>) -> bool {
    arm_sleep(Some(wake_at), 0, exact)
}

/// The end of a short wait, called by the timer interrupt. None if the
/// scheduler is busy, otherwise whether this CPU should choose a thread now.
#[cfg(target_arch = "x86_64")]
pub(crate) fn end_short_wait(tid: u32, exact: u64) -> Option<bool> {
    let mut guard = SCHEDULER.try_lock()?;
    let woken = guard.as_mut().and_then(|sched| {
        let idx = sched.find_idx(tid)?;
        let thread = &sched.threads[idx];
        // It may wait for something else by now, or be frozen. Then the tick
        // counts.
        if thread.short_wait != exact || thread.wake_at_tick.is_none()
            || (thread.is_user && super::frost::timers_wait())
        {
            return None;
        }
        let batch = thread.batch;
        Some((sched.wake_thread_inner(tid), batch))
    });
    drop(guard);
    let Some((kick, batch)) = woken else { return Some(false) };
    let cpu = get_cpu_id();
    match kick {
        Some(other) if other != cpu => {
            crate::arch::x86::smp::resched_cpu(other);
            Some(false)
        }
        // Batch threads wait for the next tick of a busy CPU.
        _ => Some(!batch || crate::task::scheduler::cpu_idle(cpu)),
    }
}

/// Sleep like [`sleep_until_signal`], but also end for a signal of `set`, even
/// if it is blocked. The caller finds out which one with
/// `current_signalfd_dequeue`.
pub(crate) fn sleep_until_signal_of(set: u64, wake_at: u32) {
    if !arm_sleep(Some(wake_at), set, None) {
        schedule();
        arm_sleep(None, 0, None);
    }
}

/// The two halves of [`sleep_until_signal`], for callers that register
/// themselves as waiting under a lock. After `Some` returned false, call
/// `schedule()` and then this function with `None`.
pub(crate) fn arm_signal_sleep(until: Option<u32>) -> bool {
    arm_sleep(until, 0, None)
}

/// The same, where one of `set` ends the sleep even if it is blocked.
pub(crate) fn arm_sleep_with_signals(until: u32, set: u64) -> bool {
    arm_sleep(Some(until), set, None)
}

fn arm_sleep(until: Option<u32>, set: u64, exact: Option<u64>) -> bool {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let Some(sched) = guard.as_mut() else { return true };
    let Some(idx) = sched.current_idx(cpu_id) else { return true };
    let thread = &mut sched.threads[idx];
    thread.signal_wait = set;
    let interrupted = thread.retirement_requested() || super::signals::signal_ends_sleep(thread);
    thread.signal_wake = until.is_some() && !interrupted;
    if let (Some(wake_at), false) = (until, interrupted) {
        // Same order as in sleep_until().
        thread.last_cpu = cpu_id;
        thread.state.set(ThreadState::Blocked);
        thread.context.save_complete = 0;
        super::arm_sleeper(thread, wake_at);
        #[cfg(target_arch = "x86_64")]
        if let Some(exact) = exact {
            thread.short_wait = exact;
            crate::arch::x86::local_timer::wait(thread.tid, exact);
        }
        #[cfg(not(target_arch = "x86_64"))]
        let _ = exact;
    }
    interrupted
}

/// Back off while waiting for a lock or resource without burning a core.
///
/// `schedule()` is a pure yield: the caller remains runnable and can be picked
/// again immediately when no better candidate exists. That is correct for
/// `SYS_YIELD`, but it is too hot for lock contention loops. This helper yields
/// briefly for low latency, then sleeps until the next timer tick so the CPU can
/// enter the idle path if everyone is just waiting.
pub fn contention_backoff(attempts: &mut u32) {
    *attempts = (*attempts).saturating_add(1);
    if *attempts <= 3 {
        schedule();
        return;
    }

    let cpu_id = get_cpu_id();
    let has_non_idle_thread =
        cpu_id < MAX_CPUS && PER_CPU_HAS_THREAD[cpu_id].load(Ordering::Relaxed);
    if has_non_idle_thread {
        let wake_at = crate::arch::hal::timer_current_ticks().wrapping_add(1);
        sleep_until(wake_at);
    } else {
        schedule();
    }
}

/// Sleep until the next tick, or until [`released`] is called for this lock.
/// Goes on at once if the lock is not `taken` any more.
pub(crate) fn sleep_for_lock(lock: usize, taken: impl FnOnce() -> bool) {
    {
        let mut guard = SCHEDULER.lock();
        let cpu = get_cpu_id();
        let Some(sched) = guard.as_mut() else { return };
        let Some(idx) = sched.current_idx(cpu) else { return };
        // From here on `released` finds this thread or fails to get the
        // scheduler. Then the tick ends the wait.
        if !taken() {
            return;
        }
        let thread = &mut sched.threads[idx];
        thread.last_cpu = cpu;
        thread.state.set(ThreadState::Blocked);
        thread.context.save_complete = 0;
        super::arm_sleeper(thread, crate::arch::hal::timer_current_ticks().wrapping_add(1));
        thread.short_wait = lock as u64;
    }
    schedule();
}

/// The lock that this thread sleeps for is free. Does nothing if the scheduler
/// is busy, maybe on this very CPU, or if the thread waits for something else
/// by now.
pub(crate) fn released(tid: u32, lock: usize) {
    let Some(mut guard) = SCHEDULER.try_lock() else { return };
    let kick = guard.as_mut().and_then(|sched| {
        let thread = &sched.threads[sched.find_idx(tid)?];
        if thread.short_wait != lock as u64 || thread.wake_at_tick.is_none() {
            return None;
        }
        sched.wake_thread_inner(tid)
    });
    drop(guard);
    if let Some(cpu) = kick {
        #[cfg(target_arch = "x86_64")]
        crate::arch::x86::smp::resched_cpu(cpu);
        #[cfg(target_arch = "aarch64")]
        crate::arch::hal::send_ipi(cpu, 1);
    }
}

/// Block the current thread unconditionally (no wake condition).
pub fn prepare_to_block_current() {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_BLOCK_CURRENT);
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(idx) = sched.current_idx(cpu_id) {
        // CRITICAL: Set Blocked first, then clear save_complete
        // (same rationale as waitpid).
        sched.threads[idx].last_cpu = cpu_id;
        sched.threads[idx].wake_at_tick = None;
        sched.threads[idx].state.set(ThreadState::Blocked);
        sched.threads[idx].context.save_complete = 0;
    }
}

/// Block the current thread unconditionally (no wake condition).
pub fn block_current_thread() {
    prepare_to_block_current();
    schedule();
}
