//! Owners of top-level windows and windows that a program locked, after the
//! windows were created. The desktop keeps a dialog above its owner and gives
//! the input for a locked owner to the dialog.
use super::*;

const OWNER: u64 = 0;
const LOCKED: u64 = 1;
const WS_DISABLED: u32 = 0x0800_0000;
/// Longest chain of owners that is followed.
const DEPTH: usize = 16;

/// The owner that a program names. The desktop owns nothing: a window that
/// names it is as independent as one without an owner.
pub(super) fn owner(named: u64) -> u64 {
    if named == desktop_window::HANDLE { 0 } else { named }
}

/// Native host of the nearest visible owner. Programs put hidden windows
/// between a dialog and the window that the user sees. Without a visible one
/// it is the direct owner, which may appear later.
pub(super) fn host(owner: u64) -> u32 {
    let mut at = owner;
    for _ in 0..DEPTH {
        let Some((shown, host, next)) = peers::owner_step(at) else { break };
        if shown {
            return host;
        }
        at = next;
    }
    peers::host(owner)
}

/// A window appears, so its nearest visible owner counts from now on.
pub(super) fn shown(target: &WindowState, surface: &Surface) {
    if target.embedded == 0 && target.creation[3] != 0 {
        surface.owner_host.store(host(target.creation[3]), Ordering::Release);
    }
}

/// `what` is OWNER with a window handle or zero, or LOCKED with 0 or 1.
pub(super) fn change(pd: u64, target: &WindowState, surface: &Surface, what: u64, value: u64) -> u64 {
    if target.embedded != 0 || !matches!(what, OWNER | LOCKED) {
        return 0;
    }
    let value = if what == OWNER { owner(value) } else { value };
    let stored = desktop(pd, |d| {
        let Some(window) = d.windows.iter_mut().find(|w| w.shm == target.shm) else { return false };
        if what == OWNER {
            window.creation[3] = value;
        } else if value != 0 {
            window.creation[6] |= WS_DISABLED as u64;
        } else {
            window.creation[6] &= !(WS_DISABLED as u64);
        }
        true
    });
    if stored != Some(true) {
        return 0;
    }
    if what == OWNER {
        surface.owner_host.store(host(value), Ordering::Release);
        surface.window_owned.store((value != 0) as u32, Ordering::Release);
    } else if value != 0 {
        surface.window_style.fetch_or(WS_DISABLED, Ordering::AcqRel);
    } else {
        surface.window_style.fetch_and(!WS_DISABLED, Ordering::AcqRel);
    }
    1
}
