//! The desktop as a window: GetDesktopWindow returns the pseudo-handle 1.
//! Its children are the top-level windows of the asking process.
use super::*;

pub(super) const HANDLE: u64 = 1;

/// Answer a query about the desktop. None leaves the service to the caller.
pub(super) fn query(pd: u64, nr: u32, command: u32) -> Option<u64> {
    match nr {
        IS_VISIBLE | IS_ENABLED => Some(1),
        // It was visible before, and no program can change that.
        SHOW => Some(1),
        TOP_WINDOW => Some(first_window(pd)),
        RELATED_WINDOW if command == 5 => Some(first_window(pd)),
        // Neither siblings nor an owner.
        RELATED_WINDOW if command <= 4 => Some(0),
        _ => None,
    }
}

/// The window on top. New and raised windows are last in the list.
pub(super) fn first_window(pd: u64) -> u64 {
    desktop(pd, |d| {
        d.windows.iter().rev().find(|w| !w.close_sent && w.quit.is_none()).map_or(0, |w| w.shm as u64)
    })
    .unwrap_or(0)
}
