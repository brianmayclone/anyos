//! USER32 registered clipboard format names. Share identifiers among WXE
//! processes of the same anyOS user, even before a window has been created.
//! The catalog holds no clipboard content or user pointers.
use super::*;
use alloc::sync::Arc;

const BASE: u32 = 0xc000;
const MAX_NAME: usize = 255;
const PER_USER: usize = 512;
const TOTAL: usize = 4096;

struct Format {
    uid: u16,
    name: Arc<str>,
    key: String,
}

static FORMATS: Spinlock<Vec<Format>> = Spinlock::new(Vec::new());

fn register_format(uid: u16, name: String) -> Result<u32, u32> {
    if name.is_empty() {
        return Err(87);
    }
    let key = name.to_lowercase();
    let name = Arc::from(name.as_str());
    let mut formats = FORMATS.lock();
    let mut index = 0;
    for entry in formats.iter().filter(|entry| entry.uid == uid) {
        if entry.key == key {
            return Ok(BASE + index as u32);
        }
        index += 1;
    }
    // Keep entries stable until reboot, with a bounded per-user budget.
    if index >= PER_USER || formats.len() >= TOTAL || formats.try_reserve(1).is_err() {
        return Err(8); // ERROR_NOT_ENOUGH_MEMORY
    }
    formats.push(Format { uid, name, key });
    Ok(BASE + index as u32)
}

fn get_name(uid: u16, id: u32, dest: u64, capacity: i32) -> Result<u32, u32> {
    let index = id.checked_sub(BASE).ok_or(87u32)? as usize;
    if index >= PER_USER || dest == 0 || capacity < 1 {
        return Err(87);
    }
    let name = FORMATS
        .lock()
        .iter()
        .filter(|entry| entry.uid == uid)
        .nth(index)
        .map(|entry| entry.name.clone())
        .ok_or(87u32)?;
    // Drop the spinlock before accessing the caller's memory.
    let n = crt::write_user_wide(dest, &name, capacity as usize);
    if n == 0 && capacity > 1 {
        return Err(87);
    }
    Ok(n as u32)
}

pub(super) fn dispatch(nr: u32, regs: &SyscallRegs) -> u64 {
    let uid = scheduler::current_thread_uid();
    let result = if nr == REGISTER_CLIPBOARD_FORMAT_W {
        read_user_utf16_z(regs.r10, MAX_NAME + 1)
            .ok_or(87u32)
            .and_then(|name| register_format(uid, name))
    } else {
        get_name(uid, regs.r10 as u32, regs.rdx, regs.r8 as i32)
    };
    result.unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    }) as u64
}

// No clipboard data crosses the kernel. A registration belongs to the
// window, so destroying the HWND automatically cancels the subscription.
pub(super) fn listener(pd: u64, nr: u32, hwnd: u64) -> Result<u64, u32> {
    let active = crate::syscall::handlers::sys_desktop_session(0);
    // SetClipboardViewer marks its window, whose handles never have this bit.
    let viewer = nr == CLIPBOARD_LISTEN && hwnd >> 31 == 1;
    let hwnd = if viewer { hwnd & 0x7fff_ffff } else { hwnd };
    let mut table = WXE_PROCESSES.lock();
    let p = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
    let sequence = if p.ui.session == active {
        crate::syscall::handlers::desktop_clipboard_sequence(active)
    } else {
        0
    };
    if nr == CLIPBOARD_SEQUENCE {
        return Ok(sequence as u64);
    }
    let watch = if hwnd >= HELPER_BASE {
        p.helper_windows.get_mut((hwnd - HELPER_BASE) as usize)
            .and_then(Option::as_mut)
            .map(|w| &mut w.clipboard_seen)
    } else if hwnd >= 0x4000_0000 {
        p.ui.children.iter_mut().find(|child| child.hwnd as u64 == hwnd)
            .map(|child| &mut child.clipboard_seen)
    } else {
        p.ui.windows.iter_mut()
            .find(|w| w.shm as u64 == hwnd && hwnd != 0 && !w.close_sent && w.quit.is_none())
            .map(|w| &mut w.clipboard_seen)
    }.ok_or(1400u32)?;
    if nr == CLIPBOARD_LISTEN {
        if sequence == 0 { return Err(5); }
        if watch.is_some() { return Err(87); }
        *watch = Some(sequence);
        p.ui.clipboard_watched = true;
        if viewer { p.ui.clipboard_viewer = hwnd as u32; }
    } else if watch.take().is_none() {
        return Err(87);
    } else if p.ui.clipboard_viewer as u64 == hwnd {
        p.ui.clipboard_viewer = 0;
    }
    Ok(1)
}

// The guest queues this message on the owning thread before applying
// PeekMessage filters. Bursts coalesce to the latest clipboard contents.
pub(super) fn poll(pd: u64, session: u32, ptr: u64) -> Option<u64> {
    let current = crate::syscall::handlers::desktop_clipboard_sequence(session);
    if current == 0 { return None; }
    let owner = scheduler::current_tid();
    let mut table = WXE_PROCESSES.lock();
    let p = table.iter_mut().find(|p| p.pd == pd)?;
    let roots = p.ui.windows.iter_mut()
        .filter(|w| w.owner == owner && !w.close_sent && w.quit.is_none())
        .map(|w| (w.shm, &mut w.clipboard_seen));
    let children = p.ui.children.iter_mut()
        .filter(|w| w.owner == owner)
        .map(|w| (w.hwnd, &mut w.clipboard_seen));
    let helpers = p.helper_windows.iter_mut().enumerate().filter_map(|(i, slot)| {
        let w = slot.as_mut().filter(|w| w.owner == owner)?;
        Some((HELPER_BASE as u32 + i as u32, &mut w.clipboard_seen))
    });
    let hwnd = roots.chain(children).chain(helpers).find_map(|(hwnd, seen)| {
        let last = seen.as_mut()?;
        if *last == current { return None; }
        *last = current;
        Some(hwnd)
    })?;
    // WM_DRAWCLIPBOARD or WM_CLIPBOARDUPDATE
    let message = if hwnd == p.ui.clipboard_viewer { 0x0308 } else { 0x031d };
    drop(table);
    Some(copy_message(ptr, hwnd, message, 0, 0))
}
