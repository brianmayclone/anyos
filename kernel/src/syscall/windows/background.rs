//! Programs without a desktop: the services of the machine and what they start.
//!
//! As in session 0 of Windows, their windows exist for themselves only. They
//! are neither on the desktop of the user nor in the dock, and never take the
//! keyboard. The account alone does not tell: an installation that somebody
//! approved has the same one and shows its windows.
use super::{current_process_pd, last_error_address, write_user_u32, WXE_PROCESSES};
use crate::task::users::windows_setup;

/// ERROR_REQUIRES_INTERACTIVE_WINDOWSTATION
const NO_DESKTOP: u32 = 1459;

/// Called by the creator of a process before it runs. `service`: started as
/// one, and not by a program for itself.
pub(crate) fn inherit(pd: u64, uid: u16, service: bool) {
    let parent = current_process_pd();
    let mut table = WXE_PROCESSES.lock();
    let inherited = uid == windows_setup::UID && table.iter().any(|p| Some(p.pd) == parent && p.background);
    if let Some(process) = table.iter_mut().find(|p| p.pd == pd) {
        process.background = service || inherited;
    }
}

/// Whether this is the case for the current process.
pub(super) fn current() -> bool {
    let pd = current_process_pd();
    WXE_PROCESSES.lock().iter().any(|p| Some(p.pd) == pd && p.background)
}

/// Nobody could answer a question. Sets the error if that is so.
pub(super) fn refuses_question() -> bool {
    let refused = current();
    if refused {
        write_user_u32(last_error_address(), NO_DESKTOP);
    }
    refused
}
