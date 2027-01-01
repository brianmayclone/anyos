//! Taking messages: input of the host, paint requests, timers of the wait, and the answer to the program.

use super::*;

/// Win64 MSGBOXPARAMSW, using the executable's own localized string table.
pub(super) fn indirect_message(arg: u64) -> Option<u64> {
    let data = helpers::copy_user_bytes(arg, 80, 80)?;
    let field = |at: usize| u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
    if field(0) as u32 != 80 {
        return None;
    }
    let base = field(16);
    let text = resources::message_string(base, field(24), "")?;
    let caption = resources::message_string(base, field(32), "Error")?;
    Some(show_message_box(field(8), &text, &caption, field(40) as u32))
}

pub(super) fn get_message(pd: u64, s: WindowState, ptr: u64, blocking: bool) -> u64 {
    // Peek every live host on this thread before sleeping. Round-robin
    // arbitration prevents an animated popup from starving its owner.
    let mut handles = [0u32; MAX_THREAD_ROOTS];
    let (count, start) = desktop(pd, |d| {
        let mut count = 0;
        let mut start = 0;
        for w in d.windows.iter().filter(|w| w.owner == s.owner && !w.close_sent).take(MAX_THREAD_ROOTS) {
            handles[count] = w.shm;
            count += 1;
            if w.last_polled { start = count; }
        }
        (count, start)
    }).unwrap_or_default();
    if count <= 1 && (count == 0 || handles[0] == s.shm) {
        if s.close_sent && !blocking { return 2; }
        return poll_window(pd, s, ptr, blocking, blocking);
    }
    loop {
        for i in 0..count {
            let hwnd = handles[(start + i) % count];
            let Some(window) = state(pd, hwnd, |w| *w) else { continue };
            let result = poll_window(pd, window, ptr, false, blocking);
            if result != 2 {
                desktop(pd, |d| {
                    for w in d.windows.iter_mut().filter(|w| w.owner == s.owner) {
                        w.last_polled = w.shm == hwnd;
                    }
                });
                return result;
            }
        }
        if !blocking { return 2; }
        if scheduler::user_retirement_requested() { return 0; }
        crate::syscall::handlers::sys_sleep(5);
    }
}

pub(super) fn poll_window(pd: u64, s: WindowState, ptr: u64, blocking: bool, consume: bool) -> u64 {
    // A non-removing PeekMessage stages the native event in wxegdi.
    // Keep its damage until removal or explicit validation. Existing
    // PE32 and blocking callers consume the event immediately.
    let stage = !consume
        && scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386;
    let mut target = s.shm;
    let registered_child = |hwnd: u32| {
        hwnd.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && desktop(pd, |d| d.children.iter().any(|c| c.hwnd == hwnd && c.owner == s.owner))
                .unwrap_or(false)
    };
    let (message, w, l) = loop {
        if let Some(code) = s.quit {
            break (0x12, code, 0);
        }
        if let Some((ch, hwnd, system)) = s.pending_char {
            state(pd, s.shm, |s| s.pending_char = None);
            if hwnd != s.shm && !registered_child(hwnd) {
                return 2;
            }
            target = hwnd;
            break if system { (WM_SYSCHAR, ch, 1 | keys::ALT_HELD) } else { (WM_CHAR, ch, 1) };
        }
        if s.close_sent {
            // The window host has already exited. Do not send an unbounded
            // stream of WM_CLOSE messages when a default procedure ignores it.
            break (0x12, 0, 0);
        }
        if !helpers::is_user_range_accessible(s.address, PIXELS as u64) {
            return u32::MAX as u64;
        }
        let surface = unsafe { &*(s.address as *const Surface) };
        let outdated = surface.next_precedes_placement();
        if let Some((hwnd, message, w, l)) = surface.pop_target() {
            if message == NATIVE_RESIZE && outdated {
                // SetWindowPos has replaced this size since. Report the
                // current one instead of restoring the old client area.
                let Some(size) = state(pd, s.shm, |owner| owner.width | (owner.height << 16)) else {
                    continue;
                };
                break (WM_SIZE, size_state(surface), size);
            }
            if message == NATIVE_RESIZE {
                let (width, height) = (l & 0xffff, l >> 16);
                if !surface_size(width, height).is_some_and(|len| len <= s.capacity) {
                    continue;
                }
                state(pd, s.shm, |owner| {
                    owner.width = width;
                    owner.height = height;
                    owner.fullscreen = w != 0;
                });
                break (WM_SIZE, size_state(surface), l);
            }
            if message == WM_ACTIVATE {
                // Alt was held to change the window, its end opens no menu.
                state(pd, s.shm, |s| s.alt_alone = false);
            }
            if matches!(message, WM_KEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
                record_input(pd);
            }
            if matches!(message, WM_KEYDOWN | WM_KEYUP) && hwnd != 0 {
                if !registered_child(hwnd) {
                    continue;
                }
                target = hwnd;
            }
            if message == WM_KEYDOWN {
                // Check *at dequeue*. The user may already have pressed
                // Ctrl+S while a long document was still streaming. Never
                // forward a save key to a PE with an incomplete editor.
                let (vk, place) = keys::pressed(w & 0xffff);
                let flags = w >> 16;
                if vk == b'S' as u32
                    && flags & (8 | 16) == 8
                    && surface.incomplete_edit.load(Ordering::Acquire) != 0
                {
                    state(pd, s.shm, |s| s.key = None);
                    dialog(
                        s.shm as u64,
                        0x30,
                        "WXE - Save unavailable",
                        "The complete document could not be loaded. Ctrl+S is disabled. \
                         WXE supports plain text smaller than 64 KiB in UTF-8.",
                    );
                    continue;
                }
                let system = keys::system(vk, flags);
                state(pd, s.shm, |s| {
                    s.key = Some((vk, l, flags, target));
                    s.modifiers = flags;
                    s.alt_alone = vk == keys::ALT && system;
                });
                break (if system { WM_SYSKEYDOWN } else { message }, vk, place | keys::context(vk, flags));
            }
            if message == WM_KEYUP {
                let (vk, place) = keys::pressed(w & 0xffff);
                let flags = w >> 16;
                // The end of Alt is an ordinary key when it was held for another one.
                let system = if vk == keys::ALT { s.alt_alone } else { keys::system(vk, flags) };
                state(pd, s.shm, |s| s.alt_alone = false);
                let held = if vk == keys::ALT { 0 } else { keys::context(vk, flags) };
                break (if system { WM_SYSKEYUP } else { message }, vk, place | held | 0xc0000000);
            }
            if message == WM_MOUSEWHEEL {
                let origin = s.client_origin(surface);
                let x = (l as i16 as i32).wrapping_add(origin as i32);
                let y = ((l >> 16) as i16 as i32).wrapping_add((origin >> 32) as i32);
                break (message, w, x as u16 as u32 | (y as u32) << 16);
            }
            if matches!(message, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
                | WM_MBUTTONDOWN | WM_MBUTTONUP) {
                state(pd, s.shm, |s| {
                    static ORDER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
                    s.pointer = Some((l, w, ORDER.fetch_add(1, Ordering::Relaxed)));
                    s.modifiers = w & (4 | 8);
                });
            } else if message == WM_PAINT {
                if !surface_shown(surface) {
                    // A hidden window is painted when it is shown.
                    let bounds = [0, 0, s.width as i32, s.height as i32];
                    desktop(pd, |d| d.damage.update(s.shm, bounds, None, false));
                    continue;
                }
                desktop(pd, |d| {
                    d.damage.clear(s.shm);
                    if stage {
                        let bounds = [0, 0, s.width as i32, s.height as i32];
                        let _ = d.damage.update(s.shm, bounds, None, false);
                    }
                });
                if s.staged_paint {
                    continue;
                }
            }
            // WM_CLOSE requests a decision. A dialog can cancel it. Only
            // DestroyWindow, PostQuitMessage or a dead host ends the loop.
            break (message, w, l);
        }
        if surface.closed.load(Ordering::Acquire) != 0 || !scheduler::thread_exists(s.host) {
            state(pd, s.shm, |s| s.close_sent = true);
            break (WM_CLOSE, 0, 0);
        }
        // Paint is low-priority. Coalesce invalidations without adding a
        // second producer to the native host's single-writer input queue.
        if desktop(pd, |d| {
            if !s.staged_paint && surface_shown(surface) && d.damage.ready(s.shm) {
                if !stage { d.damage.clear(s.shm); }
                true
            } else {
                // Latch the first empty poll even when later events arrive.
                d.input_idle = true;
                false
            }
        }).unwrap_or(false) {
            break (WM_PAINT, 0, 0);
        }
        // A registered child has its own update region. Staged messages
        // stay in the PE queue until removal or explicit validation.
        let destination = s.lent != 0 && peers::visible_container(s.embedded).is_some();
        if let Some(hwnd) = desktop(pd, |d| {
            d.children.iter().find(|c| {
                c.hwnd.wrapping_sub(s.control_base) < CONTROL_LIMIT &&
                    !c.staged_paint && d.damage.ready(c.hwnd) &&
                    child_shown(&d.children, c, surface_shown(surface), s.lent, destination)
            }).map(|c| c.hwnd)
        }).flatten() {
            let result = copy_message(ptr, hwnd, WM_PAINT, 0, 0);
            if result == 1 {
                desktop(pd, |d| {
                    if !stage {
                        d.damage.clear(hwnd);
                    } else if let Some(child) = d.children.iter_mut().find(|c| c.hwnd == hwnd) {
                        child.staged_paint = true;
                    }
                });
            }
            return result;
        }
        if !blocking {
            return 2; // No native event available.
        }
        if scheduler::user_retirement_requested() {
            return 0;
        }
        crate::syscall::handlers::sys_sleep(5);
    };
    let result = copy_message(ptr, target, message, w, l);
    if result == 1 && stage && message == WM_PAINT {
        state(pd, s.shm, |window| window.staged_paint = true);
    }
    result
}

pub(super) fn copy_message(ptr: u64, window: u32, message: u32, w: u32, l: u32) -> u64 {
    let mut msg = [0u8; 48];
    if message != 0x12 {
        msg[..4].copy_from_slice(&window.to_le_bytes());
    }
    msg[8..12].copy_from_slice(&message.to_le_bytes());
    msg[16..20].copy_from_slice(&w.to_le_bytes());
    msg[24..28].copy_from_slice(&l.to_le_bytes());
    if !helpers::copy_to_user_bytes(ptr, &msg, 48) {
        return u32::MAX as u64;
    }
    (message != 0x12) as u64
}
