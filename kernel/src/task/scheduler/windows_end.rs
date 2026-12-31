// SPDX-License-Identifier: MIT
//! Ends processes of WXE from outside: through a handle, a job, or because the
//! sign-in that asked for them is over.
use super::{get_cpu_id, lifecycle::kick_after_exit, SCHEDULER};
use crate::task::thread::ThreadState;
use core::sync::atomic::Ordering;

/// Request cooperative process termination through a WXE job or child handle.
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
pub(crate) fn terminate_windows_process(pid: u32, pd: u64, code: u32) -> bool {
    terminate_windows(code, |sched| {
        let idx = sched.find_idx(pid)?;
        let t = &sched.threads[idx];
        (t.windows_generation != 0 && t.page_directory.is_some_and(|p| p.as_u64() == pd)).then_some(idx)
    })
}

/// End all processes of a job and of the jobs inside it, except for the one with
/// the address space `keep`, which is ending with a status of its own.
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
pub(crate) fn windows_exit_request(pid: u32) -> Option<u32> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sched.threads[sched.find_idx(pid)?].windows_exit_requested
}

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
