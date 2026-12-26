//! Protected processes (CREATE_PROTECTED_PROCESS). Other programs of the same
//! user cannot read or change such a process, whatever rights the user has. They
//! can wait for it, ask for its name and exit code, suspend and end it. The
//! runtime of the creator checks that the program is signed for this.

use super::{handles, restrict::RULE_PROTECTED, WXE_PROCESSES};

/// Rights that stay for others: PROCESS_TERMINATE, PROCESS_SUSPEND_RESUME,
/// PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_LIMITED_INFORMATION, SYNCHRONIZE
const PROCESS_LEFT: u32 = 0x10_3801;
/// THREAD_SUSPEND_RESUME, THREAD_SET_LIMITED_INFORMATION,
/// THREAD_QUERY_LIMITED_INFORMATION, THREAD_RESUME, SYNCHRONIZE
const THREAD_LEFT: u32 = 0x10_1c02;

fn is_protected(pid: u32) -> bool {
    WXE_PROCESSES.lock().iter().any(|p| p.rules & RULE_PROTECTED != 0 && p.identity.is_some_and(|(id, _)| id == pid))
}

fn withheld(pid: u32, extra: u32) -> bool {
    let own = handles::current_identity().map(|(own, _)| own);
    // Protected processes may work with each other.
    extra != 0 && own != Some(pid) && is_protected(pid) && !own.is_some_and(is_protected)
}

/// Does protection keep the caller from opening process `pid` with `rights`?
pub(super) fn forbids_process(pid: u32, rights: u32) -> bool {
    withheld(pid, rights & !PROCESS_LEFT)
}

/// The same for a thread of process `pid`
pub(super) fn forbids_thread(pid: u32, rights: u32) -> bool {
    withheld(pid, rights & !THREAD_LEFT)
}

/// Protects the process of `handle`, whose first thread has not run yet. Handles that
/// others already have keep only the rights above.
pub(super) fn protect(handle: u64) -> Result<(), u32> {
    let pd = handles::process_space(handle, 0x200)?; // PROCESS_SET_INFORMATION
    let mut table = WXE_PROCESSES.lock();
    let target = table.iter_mut().find(|p| p.pd == pd).ok_or(5u32)?;
    let (pid, _) = target.identity.ok_or(5u32)?;
    target.rules |= RULE_PROTECTED;
    for process in table.iter_mut().filter(|p| p.pd != pd && p.rules & RULE_PROTECTED == 0) {
        process.handles.narrow(pid, PROCESS_LEFT, THREAD_LEFT);
    }
    Ok(())
}
