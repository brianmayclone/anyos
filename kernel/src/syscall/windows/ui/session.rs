//! WTS registrations follow a process-local HWND and its desktop generation.
//! The compositor revokes that generation on logout, including when a new
//! login immediately reuses the same UID.
use super::*;

impl Desktop {
    pub(in crate::syscall::windows) fn new() -> Self {
        let session = crate::syscall::handlers::sys_desktop_session(0);
        let mut desktop = Self::default();
        if session as u16 == scheduler::current_thread_uid() {
            desktop.session = session;
        }
        desktop
    }
}

pub(super) fn update(pd: u64, nr: u32, regs: &SyscallRegs) -> Result<u64, u32> {
    let register = matches!(nr, SESSION_REGISTER | SESSION_REGISTER_EX);
    let (hwnd, flags) = if matches!(nr, SESSION_REGISTER_EX | SESSION_UNREGISTER_EX) {
        if regs.r10 != 0 {
            return Err(50); // Only WTS_CURRENT_SERVER_HANDLE.
        }
        (regs.rdx, regs.r8 as u32)
    } else {
        (regs.r10, regs.rdx as u32)
    };
    if register && flags != 0 {
        // Never subscribe to sessions belonging to other users.
        return Err(if flags == 1 { 50 } else { 87 });
    }
    let active = crate::syscall::handlers::sys_desktop_session(0);
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
    let desktop = &mut process.ui;
    let watch = if hwnd >= HELPER_BASE {
        process
            .helper_windows
            .get_mut((hwnd - HELPER_BASE) as usize)
            .and_then(Option::as_mut)
            .map(|w| &mut w.session_watch)
    } else {
        desktop
            .windows
            .iter_mut()
            .find(|w| hwnd != 0 && w.shm as u64 == hwnd && w.quit.is_none() && !w.close_sent)
            .map(|w| &mut w.session_watch)
    }
    .ok_or(1400u32)?;
    if register {
        if desktop.session == 0 || desktop.session != active {
            return Err(7022); // ERROR_CTX_WINSTATION_NOT_FOUND
        }
        desktop.session_watched = true;
    } else if !*watch {
        return Err(1168);
    }
    *watch = register;
    Ok(1)
}

// The Win32 message queue reserves a slot before TRY_MESSAGE. Deliver one
// WM_WTSSESSION_CHANGE per live registration on the window owner's thread.
pub(super) fn poll(pd: u64, session: u32, ptr: u64) -> Option<u64> {
    if crate::syscall::handlers::sys_desktop_session(0) == session {
        return None;
    }
    let owner = scheduler::current_tid();
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let hwnd = if let Some(window) = process
        .ui
        .windows
        .iter_mut()
        .find(|w| w.owner == owner && w.session_watch && !w.close_sent && w.quit.is_none())
    {
        window.session_watch = false;
        window.shm
    } else {
        let (index, window) =
            process
                .helper_windows
                .iter_mut()
                .enumerate()
                .find_map(|(i, slot)| {
                    slot.as_mut()
                        .filter(|w| w.owner == owner && w.session_watch)
                        .map(|w| (i, w))
                })?;
        window.session_watch = false;
        HELPER_BASE as u32 + index as u32
    };
    drop(table);
    Some(copy_message(ptr, hwnd, 0x02b1, 6, session >> 16)) // WTS_SESSION_LOGOFF
}
