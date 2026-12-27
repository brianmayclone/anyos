//! Per-thread tray host. Hidden helper HWNDs have no drawing surface.
//! Reuse the USER32 request and input queues without creating a window.
use super::*;

pub(super) fn finish(pd: u64, owner: u32) {
    if let Some(Some(s)) = desktop(pd, |d| {
        let i = d.trays.iter().position(|t| t.owner == owner)?;
        Some(d.trays.swap_remove(i))
    }) {
        release_surface(s);
    }
}

fn start(pd: u64, owner: u32) -> Option<WindowState> {
    if super::super::background::current() {
        return None; // there is no bar for the symbol
    }
    let region = shm::create_with_close_flag(PIXELS, owner, core::mem::offset_of!(Surface, closed))?;
    let address = shm::map_into_current(region);
    if address == 0 {
        shm::destroy(region, owner);
        return None;
    }
    let args = alloc::format!("wxeui tray {} {}", region, owner);
    let Ok(host) = crate::task::loader::load_and_run_with_args("/System/bin/wxeui", "wxeui", &args)
    else {
        shm::unmap_from_current(region);
        shm::destroy(region, owner);
        return None;
    };
    let s = WindowState {
        host,
        owner,
        shm: region,
        address,
        capacity: PIXELS,
        ..WindowState::default()
    };
    let installed = desktop(pd, |d| {
        d.trays.try_reserve(1).ok()?;
        d.trays.push(s);
        Some(())
    });
    if installed.flatten().is_none() {
        release_surface(s);
        return None;
    }
    Some(s)
}

fn send(pd: u64, s: WindowState, hwnd: u32, op: u32, data: &[u8]) -> u32 {
    if helpers::is_user_range_accessible(s.address, PIXELS as u64) {
        let surface = unsafe { &*(s.address as *const Surface) };
        if let Some(result) = request_bytes(surface, hwnd, op, &[], data) {
            // The high bit means there are no icons left, including hidden ones.
            if result & (1 << 31) != 0 {
                finish(pd, s.owner);
            }
            return result & 0x7fff_ffff;
        }
    }
    finish(pd, s.owner);
    1460 // Host unavailable or timed out. Never reuse a pending slot.
}

pub(super) fn remove_window(pd: u64, s: WindowState, hwnd: u32) {
    send(pd, s, hwnd, TRAY_RELEASE_WINDOW, &[]);
}

pub(super) fn notify(pd: u64, tray: Option<WindowState>, regs: &SyscallRegs) -> bool {
    let fail = |error| {
        write_user_u32(last_error_address(), error);
        false
    };
    let owner = window_owner(pd, regs.r10);
    if owner == 0 {
        return fail(1400);
    }
    if owner != scheduler::current_tid() {
        return fail(5);
    }
    let op = regs.rdx as u32;
    if !matches!(op, 0..=2 | 4) {
        return fail(50);
    }
    let Some(data) = helpers::copy_user_bytes(regs.r8, TRAY_PACKET_BYTES, TRAY_PACKET_BYTES) else {
        return fail(87);
    };
    let tray = match tray {
        Some(s) => s,
        None if op != 0 => return fail(1168),
        None => match start(pd, owner) {
            Some(s) => s,
            None => return fail(8),
        },
    };
    // Command zero is reserved for an idle slot.
    let error = send(pd, tray, regs.r10 as u32, op + 1, &data);
    error == 0 || fail(error)
}

pub(super) fn poll(pd: u64, s: WindowState, ptr: u64) -> Option<u64> {
    if !helpers::is_user_range_accessible(s.address, PIXELS as u64) {
        return None;
    }
    let surface = unsafe { &*(s.address as *const Surface) };
    let (hwnd, message, w, l) = surface.pop_target()?;
    // A window can be destroyed while a click is pending.
    if !(0x400..=0xffff).contains(&message) || window_owner(pd, hwnd as u64) != s.owner {
        return None;
    }
    Some(copy_message(ptr, hwnd, message, w, l))
}
