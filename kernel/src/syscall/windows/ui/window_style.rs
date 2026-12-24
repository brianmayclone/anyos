//! A top-level window that changes its style after its creation. Windows
//! computes the frame again (SWP_FRAMECHANGED) and keeps the outer bounds.
use super::*;

/// `ex << 32 | style`. The visible bit stays with ShowWindow.
pub(super) fn change(pd: u64, target: &WindowState, surface: &Surface, styles: u64) -> u64 {
    let (style, ex) = (styles as u32, (styles >> 32) as u32);
    let old = &target.creation;
    if target.owner != scheduler::current_tid() || target.embedded != 0
        || (style ^ old[6] as u32) & 0x4000_0000 != 0
    {
        return 0;
    }
    // A program with its own caption keeps the whole window as its client.
    let custom = surface.client_frame.load(Ordering::Acquire) > 1;
    let frame = if custom {
        Frame::default()
    } else {
        Frame::overlapped(target.metrics((0, 0)), style, ex, old[2] != 0)
    };
    let width = target.width + 2 * target.frame.side;
    let height = target.height + target.frame.top + target.frame.bottom;
    let (w, h) = if target.fullscreen { (target.width, target.height) } else { frame.client(width, height) };
    if !surface_size(w.max(1), h.max(1)).is_some_and(|size| size <= target.capacity) {
        return 0;
    }
    // The native host follows both values and changes the decoration.
    surface.window_ex_style.store(ex, Ordering::Release);
    let _ = surface.window_style.fetch_update(Ordering::AcqRel, Ordering::Acquire, |now| {
        Some((style & !WS_VISIBLE) | (now & WS_VISIBLE))
    });
    if (w, h) != (target.width, target.height)
        && request(surface, target.shm, SET_POS, &[0, 0, w, h, 2, 0], "").unwrap_or(0) == 0
    {
        return 0;
    }
    desktop(pd, |d| {
        let Some(window) = d.windows.iter_mut().find(|w| w.shm == target.shm) else { return 0 };
        window.creation[6] = style as u64;
        window.creation[9] = ex as u64;
        window.frame = frame;
        window.width = w;
        window.height = h;
        1
    })
    .unwrap_or(0)
}
