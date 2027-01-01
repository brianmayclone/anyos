//! Windows without a surface: message-only windows and hidden helpers. They exist only here.

use super::*;

// Message-only and hidden helper windows have a WNDPROC and an HWND but no backing pixels.
// Keep these independent of the visible window and its compositor host.
pub(super) const HELPER_BASE: u64 = 0x7ffe0000;

pub(super) const HELPER_LIMIT: usize = 1024;

/// Handles of all processes together. Their low words differ as well.
const HELPER_HANDLES: u32 = 0x1_0000;

pub(super) fn is_helper(handle: u64) -> bool {
    (HELPER_BASE..HELPER_BASE + HELPER_HANDLES as u64).contains(&handle)
}

pub(super) fn helper(windows: &[Option<HelperWindow>], handle: u64) -> Option<&HelperWindow> {
    windows.iter().flatten().find(|w| w.handle == handle)
}

pub(super) fn helper_mut(windows: &mut [Option<HelperWindow>], handle: u64) -> Option<&mut HelperWindow> {
    windows.iter_mut().flatten().find(|w| w.handle == handle)
}

/// Of these one account gets a part only, so that it cannot take them all.
const ACCOUNT_HANDLES: usize = 0x4000;

/// Which handles are in use, one bit each. Made anew for every window from the
/// windows themselves, so nothing has to be given back when they end.
pub(crate) struct Taken(Vec<u64>);

impl Taken {
    const WORDS: usize = HELPER_HANDLES as usize / 64;

    pub(crate) fn new() -> Option<Self> {
        let mut words = Vec::new();
        words.try_reserve_exact(Self::WORDS).ok()?;
        words.resize(Self::WORDS, 0);
        Some(Self(words))
    }

    pub(crate) fn mark(&mut self, number: u32) {
        let number = number % HELPER_HANDLES;
        self.0[number as usize / 64] |= 1 << (number % 64);
    }

    /// The first free number from `start` on, around the end. Looks at each
    /// word once, and at the first one twice.
    pub(crate) fn free_from(&self, start: u32) -> Option<u32> {
        let start = start % HELPER_HANDLES;
        let (first, later) = (start as usize / 64, !0u64 << (start % 64));
        (0..=Self::WORDS).find_map(|i| {
            let word = (first + i) % Self::WORDS;
            let wanted = if i == 0 { later } else if i == Self::WORDS { !later } else { !0 };
            let free = !self.0[word] & wanted;
            (free != 0).then(|| word as u32 * 64 + free.trailing_zeros())
        })
    }
}

/// Programs hand these handles to each other, so no two processes have the
/// same one. A handle comes back only after the others were used.
fn new_handle(table: &[WxeProcessState], pd: u64, mut taken: Taken) -> Option<u64> {
    static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let account = |p: &WxeProcessState| p.identity.map(|(_, uid)| uid);
    let own = account(table.iter().find(|p| p.pd == pd)?);
    let mut count = 0;
    for process in table {
        let mine = account(process) == own;
        for window in process.helper_windows.iter().flatten() {
            taken.mark((window.handle - HELPER_BASE) as u32);
            count += mine as usize;
        }
    }
    if count >= ACCOUNT_HANDLES {
        return None;
    }
    let number = taken.free_from(NEXT.load(Ordering::Relaxed))?;
    NEXT.store(number + 1, Ordering::Relaxed);
    Some(HELPER_BASE + number as u64)
}

#[derive(Clone, Copy)]
pub(in crate::syscall::windows) struct HelperWindow {
    pub(super) handle: u64,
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
    let taken = Taken::new()?;
    let mut table = WXE_PROCESSES.lock();
    let handle = new_handle(&table, pd, taken)?;
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let slots = &mut process.helper_windows;
    let index = slots.iter().position(Option::is_none).unwrap_or(slots.len());
    if index >= HELPER_LIMIT {
        return None;
    }
    process.ui.captions.try_reserve(1).ok()?;
    process.ui.captions.push((handle, caption));
    if index == slots.len() {
        slots.push(None);
    }
    let dpi_context = awareness_context(thread_policy(&process.ui, owner));
    slots[index] = Some(HelperWindow { handle, class_atom, procedure, owner, creation, popup, dpi_context, session_watch: false, clipboard_seen: None, pointers: None });
    Some(handle)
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
    let owner = scheduler::current_tid();
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let slot = process.helper_windows.iter_mut().find(|slot| slot.is_some_and(|w| w.handle == handle))?;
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
