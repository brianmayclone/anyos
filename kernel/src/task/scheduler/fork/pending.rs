//! A fork frame belongs to the blocked child. Publish and consume it under
//! SCHEDULER, which also serializes cancellation and thread reclamation.

use crate::task::loader::ForkChildRegs;
use crate::task::scheduler::{get_cpu_id, SCHEDULER};
use crate::task::thread::ThreadState;

/// Called once, after installing the address space and before waking a fork.
/// CLONE_VM prepares the frame in private before publishing the child.
#[must_use]
pub(crate) fn store_pending_fork(tid: u32, regs: ForkChildRegs) -> bool {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else {
        return false;
    };
    let Some(idx) = sched.find_idx(tid) else {
        return false;
    };
    let child = &mut sched.threads[idx];
    // SIGSTOP may suspend a blocked child before its parent finishes setup.
    // The usual wake leaves it stopped and SIGCONT starts the trampoline.
    if (child.state != ThreadState::Blocked && child.state != ThreadState::Stopped)
        || !child.is_user
        || child.page_directory.is_none()
        || child.pending_fork.is_some()
    {
        return false;
    }
    child.pending_fork = Some(regs);
    true
}

/// Resolve the current CPU after taking the lock so migration cannot select
/// another child's frame. No register data outlives the thread in a TID map.
pub(crate) fn take_current_fork() -> Option<(u32, ForkChildRegs)> {
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let idx = sched.current_idx(get_cpu_id())?;
    let child = &mut sched.threads[idx];
    if child.state == ThreadState::Terminated || !child.is_user || child.page_directory.is_none() {
        return None;
    }
    Some((child.tid, child.pending_fork.take()?))
}
