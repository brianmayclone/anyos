//! Message boxes and other dialogs that the window host shows for a program.

use super::*;

/// The top-level window of this process that a message box for `owner` belongs
/// to, and whether the calling thread may use its command slot.
pub(in crate::syscall::windows) fn dialog_owner(owner: u64) -> Option<(u64, bool)> {
    let tid = scheduler::current_tid();
    let pd = current_process_pd()?;
    // The desktop and windows without a surface may own a dialog as well.
    // Nothing on the screen belongs to them, so the dialog stands alone.
    if owner == desktop_window::HANDLE || helper_proc(pd, owner, WINDOW_CLASS_ATOM, 1).is_some() {
        return Some((owner, false));
    }
    let window = desktop(pd, |d| {
        d.windows.iter().find(|w| {
            w.host != 0 && (owner == w.shm as u64
                || owner.wrapping_sub(w.control_base as u64) < CONTROL_LIMIT as u64)
        }).copied()
    })??;
    // The host of a hidden window cannot show a dialog in it.
    let visible = helpers::is_user_range_accessible(window.address, PIXELS as u64)
        && unsafe { &*(window.address as *const Surface) }.window_style.load(Ordering::Acquire) & WS_VISIBLE != 0;
    Some((window.shm as u64, window.owner == tid && visible))
}

/// The request acknowledges creation only. A user can take arbitrarily
/// long to respond. Keep the process table unlocked throughout both waits.
pub(in crate::syscall::windows) fn dialog(owner: u64, flags: u32, caption: &str, text: &str) -> Option<u64> {
    let (s, _, _, _, _) = snapshot(current_process_pd()?, owner)?;
    if s.host == 0
        || s.owner != scheduler::current_tid()
        || owner != s.shm as u64
        || s.quit.is_some()
        || !helpers::is_user_range_accessible(s.address, PIXELS as u64)
    {
        return None;
    }
    let surface = unsafe { &*(s.address as *const Surface) };
    let mut payload = String::from(caption);
    payload.push_str(text);
    surface
        .dialog_result
        .store(DIALOG_PENDING, Ordering::Relaxed);
    if request(
        surface,
        s.shm,
        SHOW_DIALOG,
        &[flags, caption.len() as u32],
        &payload,
    )? == 0
    {
        return None;
    }
    match wait_dialog(s, surface)? {
        id @ (1..=7 | 10 | 11) => Some(id as u64),
        _ => None,
    }
}

pub(super) fn wait_dialog(s: WindowState, surface: &Surface) -> Option<u32> {
    loop {
        let id = surface.dialog_result.load(Ordering::Acquire);
        if id != DIALOG_PENDING {
            return Some(id);
        }
        if surface.closed.load(Ordering::Acquire) != 0
            || !scheduler::thread_exists(s.host)
            || scheduler::user_retirement_requested()
        {
            return None;
        }
        crate::syscall::handlers::sys_sleep(10);
    }
}
