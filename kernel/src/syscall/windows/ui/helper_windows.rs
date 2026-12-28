//! Windows without a surface: message-only windows and hidden helpers. They exist only here.

use super::*;

// Message-only and hidden helper windows have a WNDPROC and an HWND but no backing pixels.
// Keep these independent of the visible window and its compositor host.
pub(super) const HELPER_BASE: u64 = 0x7ffe0000;

pub(super) const HELPER_LIMIT: usize = 1024;

#[derive(Clone, Copy)]
pub(in crate::syscall::windows) struct HelperWindow {
    pub(super) class_atom: u64,
    pub(super) procedure: u64,
    pub(super) owner: u32,
    pub(super) popup: bool,
    pub(super) dpi_context: u64,
    pub(super) session_watch: bool,
    pub(super) clipboard_seen: Option<u32>,
    pub(super) pointers: Option<pointer_devices::Watch>,
    pub(super) creation: [u64; 10],
}

pub(super) fn create_helper(pd: u64, class_atom: u64, procedure: u64, creation: [u64; 10], popup: bool, caption: String) -> Option<u64> {
    let owner = scheduler::current_tid();
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let slots = &mut process.helper_windows;
    let index = slots.iter().position(Option::is_none).unwrap_or(slots.len());
    if index >= HELPER_LIMIT {
        return None;
    }
    process.ui.captions.try_reserve(1).ok()?;
    process.ui.captions.push((HELPER_BASE + index as u64, caption));
    if index == slots.len() {
        slots.push(None);
    }
    let dpi_context = awareness_context(thread_policy(&process.ui, owner));
    slots[index] = Some(HelperWindow { class_atom, procedure, owner, creation, popup, dpi_context, session_watch: false, clipboard_seen: None, pointers: None });
    Some(HELPER_BASE + index as u64)
}

// POINT contains two independent signed LONGs. Never let a carry in x
// affect y. Coordinates use the same DPI projection as GetWindowRect.
pub(super) fn client_point(ptr: u64, origin: u64, to_screen: bool) -> u64 {
    let Some(point) = read_user_u64(ptr) else {
        write_user_u32(last_error_address(), 87);
        return 0;
    };
    let translate = |v: u32, d: u32| if to_screen { v.wrapping_add(d) } else { v.wrapping_sub(d) };
    let x = translate(point as u32, origin as u32);
    let y = translate((point >> 32) as u32, (origin >> 32) as u32);
    if !write_user_u64(ptr, x as u64 | ((y as u64) << 32)) {
        write_user_u32(last_error_address(), 87);
        return 0;
    }
    1
}

pub(super) fn copy_rect(ptr: u64, x: u32, y: u32, w: u32, h: u32) -> u64 {
    let mut rect = [0; 16];
    for (dst, val) in rect.chunks_exact_mut(4).zip([x, y, x.wrapping_add(w), y.wrapping_add(h)]) {
        dst.copy_from_slice(&val.to_le_bytes());
    }
    helpers::copy_to_user_bytes(ptr, &rect, 16) as u64
}

pub(super) fn copy_creation(creation: [u64; 10], ptr: u64) -> bool {
    let mut data = [0; 80];
    for (chunk, field) in data.chunks_exact_mut(8).zip(creation) {
        chunk.copy_from_slice(&field.to_le_bytes());
    }
    helpers::copy_to_user_bytes(ptr, &data, 80)
}

/// CREATESTRUCT packs cy,cx and y,x as two little-endian pairs. Return the
/// horizontal value in the low half. CW_USEDEFAULT means zero for a helper.
pub(super) fn helper_extent(pair: u64) -> u64 {
    let known = |v: u32| if v == 0x8000_0000 { 0 } else { v as u64 };
    known((pair >> 32) as u32) | known(pair as u32) << 32
}

pub(super) fn helper_proc(pd: u64, handle: u64, nr: u32, ptr: u64) -> Option<u64> {
    let index = usize::try_from(handle.checked_sub(HELPER_BASE)?).ok()?;
    let owner = scheduler::current_tid();
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let slot = process.helper_windows.get_mut(index)?;
    let window = (*slot)?;
    // Every thread may ask where a window is. A message-only window has
    // a position and a size as well, even though nothing shows it.
    if matches!(nr, CLIENT_TO_SCREEN | SCREEN_TO_CLIENT) {
        return Some(helper_extent(window.creation[5]));
    }
    if matches!(nr, GET_RECT | GET_WINDOW_RECT) {
        drop(table);
        let size = helper_extent(window.creation[4]);
        let pos = if nr == GET_WINDOW_RECT { helper_extent(window.creation[5]) } else { 0 };
        return Some(copy_rect(ptr, pos as u32, (pos >> 32) as u32, size as u32, (size >> 32) as u32));
    }
    if window.owner != owner {
        return None;
    }
    if nr == WINDOW_CLASS_ATOM {
        // The default query is also used to detect a drawable surface.
        // Only include message-only and hidden helpers on explicit request.
        return (ptr == 1).then_some(window.class_atom);
    }
    if nr == DESTROY {
        process.ui.captions.retain(|(h, _)| *h != handle);
        *slot = None;
        // Zero means failure. A system class has no procedure to call.
        return Some(window.procedure.max(1));
    }
    drop(table);
    // A logical helper cannot be promoted to a visible surface by ShowWindow.
    // In particular, never allocate pixels from its unbounded logical size.
    if matches!(nr, SHOW | IS_VISIBLE | GET_DC | SET_POS | MOVE_WINDOW) {
        return Some(0);
    }
    if nr == CREATE_PROC && !copy_creation(window.creation, ptr) {
        return None;
    }
    Some(window.procedure)
}
