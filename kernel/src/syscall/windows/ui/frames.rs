//! Finished pictures on their way to the window host, also from threads that do not own the window.

use super::*;

// Renderers may run outside the HWND owner thread. Never use that thread's
// command slot, dispatch guest callbacks, or access another process's DC.
pub(super) fn renderer_child(pd: u64, nr: u32, regs: &SyscallRegs) -> Option<u64> {
    let hwnd = u32::try_from(regs.r10).ok()?;
    let (root, bounds) = desktop(pd, |d| {
        let c = d.children.iter().find(|c| c.hwnd == hwnd)?;
        let w = d.windows.iter().find(|w| w.owner == c.owner &&
            hwnd.wrapping_sub(w.control_base) < CONTROL_LIMIT && w.host != 0 &&
            !w.close_sent && w.quit.is_none())?;
        Some((*w, c.bounds))
    })??;
    // The mode travels with each frame, whichever thread presents it.
    if nr == CHILD_LAYER {
        desktop(pd, |d| {
            if let Some(child) = d.children.iter_mut().find(|c| c.hwnd == hwnd) {
                child.pixel_alpha = regs.rdx == 4;
            }
        });
    }
    if root.owner == scheduler::current_tid() {
        // The owner can use the same single-publication path for large
        // custom child images instead of synchronously staging every strip.
        // Leave small images and older hosts on the existing command path.
        if nr == CONTROL_PIXELS && regs.rdx.saturating_mul(regs.r8) > (TEXT_CAP / 4) as u64 {
            return publish_child_frame(pd, root, hwnd, regs);
        }
        return None;
    }
    match nr {
        GET_DC => Some(regs.r10),
        GET_RECT => Some(copy_rect(regs.rdx, 0, 0, bounds[2] as u32, bounds[3] as u32)),
        CONTROL_PIXELS => Some(publish_child_frame(pd, root, hwnd, regs).unwrap_or(0)),
        // The other modes need the host, which only the owner may ask.
        CHILD_LAYER => Some((regs.rdx == 4) as u64),
        _ => None,
    }
}

/// A child may be larger than its root and the buffer of it. Its picture then
/// goes to the host in parts.
pub(super) fn publish_child_frame(pd: u64, root: WindowState, hwnd: u32, regs: &SyscallRegs) -> Option<u64> {
    let (w, h) = (u32::try_from(regs.rdx).ok()?, u32::try_from(regs.r8).ok()?);
    let most = child_frame_rows(w, h, root.capacity)?;
    let mut top = 0;
    while top < h {
        let rows = most.min(h - top);
        let bytes = (w * rows * 4) as usize;
        let part = ChildPart { hwnd, height: h, top };
        let sent = helpers::copy_user_bytes(regs.r9.wrapping_add((top * w * 4) as u64), bytes, root.capacity - PIXELS)
            .and_then(|pixels| publish_worker_frame(pd, root, Some(part), w, rows, &pixels, false, false));
        if sent.is_none() {
            let me = scheduler::current_tid();
            desktop(pd, |d| {
                d.windows.iter_mut().filter(|w| w.child_sender == me).for_each(|w| w.child_sender = 0);
            });
            return None;
        }
        top += rows;
    }
    Some(1)
}

/// The rows of a child picture from `top` on. `height` is that of all.
#[derive(Copy, Clone)]
pub(super) struct ChildPart {
    pub(super) hwnd: u32,
    pub(super) height: u32,
    pub(super) top: u32,
}

/// Whether to wait longer until the host takes the previous picture. It can be
/// late for long, when programs keep every processor busy or while it shows a
/// dialog. Presenting never fails on Windows for that, and programs give up or
/// stay dark when it does. Only the end of the host or of the caller counts.
pub(super) fn host_may_take(host: u32) -> bool {
    host != 0 && scheduler::thread_exists(host) && !scheduler::user_retirement_requested()
}

/// Copy a root picture into the buffer of its window and publish it. The caller
/// has the buffer for itself (FRAME_WRITING).
///
/// # Safety
/// The buffer has room for `w` x `h` pixels, and each row of the picture is
/// readable and outside of the buffer.
pub(super) unsafe fn publish_root(address: u64, w: u32, h: u32, row: impl Fn(usize) -> *const u32) {
    let surface = &*(address as *const Surface);
    let size = w | (h << 16);
    let known = surface.frame_base.swap(size, Ordering::Relaxed) == size;
    let dest = (address as usize + PIXELS) as *mut u32;
    let area = libwxeui::change::copy_changed(dest, w as usize, h as usize, known, row);
    surface.frame_area.store(area, Ordering::Relaxed);
    surface.frame_size.store(size, Ordering::Relaxed);
    surface.frame_ready.store(FRAME_ROOT, Ordering::Release);
}

// A rendering thread can hold a window DC while the UI thread resizes
// or destroys the window. Snapshot caller pixels outside the desktop lock,
// then validate the live target under that lock before each publication.
pub(super) fn publish_worker_frame(
    pd: u64,
    root: WindowState,
    child: Option<ChildPart>,
    w: u32,
    h: u32,
    pixels: &[u8],
    bottom_up: bool,
    layer: bool,
) -> Option<u64> {
    let len = PIXELS + pixels.len();
    let me = scheduler::current_tid();
    let news = super::waits::News::of_thread(me);
    while host_may_take(root.host) {
        let seen = news.count();
        if !helpers::is_user_range_writable(root.address, len as u64) {
            return None;
        }
        // Recheck the live mapping and the child after each sleep. The owner
        // removes the root under this lock before unmapping its shared buffer.
        let result = desktop(pd, |d| {
            if !d.windows.iter().any(|live| live.shm == root.shm && live.owner == root.owner &&
                live.address == root.address && live.capacity >= len &&
                (child.is_some() || (live.width == w && live.height == h)) &&
                !live.close_sent && live.quit.is_none()) ||
                child.is_some_and(|part| !d.children.iter().any(|c| c.hwnd == part.hwnd && c.owner == root.owner))
            {
                return None;
            }
            let surface = unsafe { &*(root.address as *const Surface) };
            if surface.closed.load(Ordering::Acquire) != 0 {
                return None;
            }
            // Once a program supplies the opacity, ordinary drawing is ignored.
            if child.is_none() && !layer && surface.layered.load(Ordering::Relaxed) != 0 {
                return Some(1);
            }
            // CreateWindow may return while wxeui is still negotiating
            // the caption. Let the host initialize before its first frame.
            if surface.frame_protocol.load(Ordering::Acquire) != 1 {
                return Some(0);
            }
            let live = d.windows.iter_mut().find(|live| live.shm == root.shm)?;
            // The parts of one child picture follow each other. The sender always
            // comes back from here, even when it is to end.
            let others = child.is_some() && live.child_sender != 0 && live.child_sender != me;
            if others || surface.frame_ready.compare_exchange(0, FRAME_WRITING,
                Ordering::Acquire, Ordering::Relaxed).is_err()
            {
                live.frame_waiter = me;
                return Some(0);
            }
            if layer { surface.layered.store(1, Ordering::Relaxed); }
            let Some(part) = child else {
                let stride = w as usize * 4;
                unsafe {
                    publish_root(root.address, w, h, |y| {
                        let y = if bottom_up { h as usize - 1 - y } else { y };
                        pixels[y * stride..][..stride].as_ptr() as *const u32
                    });
                }
                return Some(1);
            };
            surface.frame_base.store(0, Ordering::Relaxed);
            let dest = (root.address as usize + PIXELS) as *mut u8;
            unsafe { core::ptr::copy_nonoverlapping(pixels.as_ptr(), dest, pixels.len()); }
            surface.frame_child.store(part.hwnd, Ordering::Relaxed);
            surface.frame_size.store(w | (part.height << 16), Ordering::Relaxed);
            surface.frame_rows.store(part.top | (h << 16), Ordering::Relaxed);
            live.child_sender = if part.top + h < part.height { me } else { 0 };
            let alpha = d.children.iter().any(|c| c.hwnd == part.hwnd && c.pixel_alpha);
            surface.frame_ready.store(if alpha { FRAME_CHILD_ALPHA } else { FRAME_CHILD }, Ordering::Release);
            Some(1)
        })??;
        if result == 1 {
            host_news::tell_host(root.host);
            return Some(result);
        }
        news.wait(seen, 2);
    }
    None
}

/// An entire BI_RGB 32-bit DIB that covers the client area.
pub(super) struct Dib {
    pub(super) bits: u64,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) bottom_up: bool,
}

impl Dib {
    /// Copy the part inside a `w` x `h` client area. Keeps the row order.
    pub(super) fn client_pixels(&self, w: u32, h: u32) -> Option<Vec<u8>> {
        let (row, pitch) = (w as usize * 4, self.width as u64 * 4);
        // The upper edge of the image is at the end of a bottom-up DIB.
        let first = if self.bottom_up { (self.height - h) as u64 } else { 0 };
        let start = self.bits + first * pitch;
        if self.width == w {
            return helpers::copy_user_bytes(start, row * h as usize, row * h as usize);
        }
        let mut out = Vec::new();
        out.try_reserve_exact(row * h as usize).ok()?;
        for y in 0..h as u64 {
            out.extend_from_slice(&helpers::copy_user_bytes(start + y * pitch, row, row)?);
        }
        Some(out)
    }
}

/// SetDIBitsToDevice for an entire DIB at the origin. A DIB larger than the
/// client area is clipped, as a window DC does. The sign of biHeight
/// distinguishes a top-down DIB from Windows' default bottom-up format.
pub(super) fn dib_source(s: WindowState, regs: &SyscallRegs) -> Option<Dib> {
    if s.width == 0 || s.height == 0 || surface_size(s.width, s.height)? > s.capacity {
        return None;
    }
    let bits = stack_arg(regs, 10)?;
    let info = helpers::copy_user_bytes(stack_arg(regs, 11)?, 20, 20)?;
    let field = |i: usize| u32::from_le_bytes(info[i..i + 4].try_into().unwrap());
    let h = field(8) as i32;
    let (width, height) = (field(4), h.unsigned_abs());
    if regs.rdx as u32 != 0
        || regs.r8 as u32 != 0
        || regs.r9 as u32 != width
        || stack_arg(regs, 5)? as u32 != height
        || stack_arg(regs, 6)? as u32 != 0
        || stack_arg(regs, 7)? as u32 != 0
        || stack_arg(regs, 8)? as u32 != 0
        || stack_arg(regs, 9)? as u32 != height
        || stack_arg(regs, 12)? as u32 != 0
        || field(0) < 40
        || !(s.width..=32767).contains(&width)
        || !(s.height..=32767).contains(&height)
        || field(12) != 0x00200001
        || field(16) != 0
    {
        return None;
    }
    let stride = s.width as usize * 4;
    let bytes = stride * s.height as usize;
    let source = width as u64 * 4 * height as u64;
    let dest = s.address + PIXELS as u64;
    if !helpers::is_user_range_accessible(bits, source)
        || !helpers::is_user_range_accessible(dest, bytes as u64)
        || (bits < dest + bytes as u64 && bits + source > s.address)
    {
        return None;
    }
    Some(Dib { bits, width, height, bottom_up: h > 0 })
}

pub(super) fn blit(s: WindowState, regs: &SyscallRegs, surface: &Surface) -> Option<u64> {
    let dib = dib_source(s, regs)?;
    let pitch = dib.width as usize * 4;
    while host_may_take(s.host) {
        if surface.closed.load(Ordering::Acquire) != 0 {
            return None;
        }
        let ready = if surface.frame_protocol.load(Ordering::Acquire) == 1 {
            surface.frame_ready.compare_exchange(0, FRAME_WRITING,
                Ordering::Acquire, Ordering::Relaxed).is_ok()
        } else {
            surface.frame_ready.load(Ordering::Acquire) == 0
        };
        if ready {
            unsafe {
                publish_root(s.address, s.width, s.height, |y| {
                    let y = if dib.bottom_up { dib.height as usize - 1 - y } else { y };
                    (dib.bits as usize + y * pitch) as *const u32
                });
            }
            host_news::tell_host(s.host);
            return Some(dib.height as u64);
        }
        host_news::wait_frame(surface);
    }
    None
}

/// WxeGpuFill(pixels, pitch_bytes, height, RECT*, bgra). A failed call
/// requests software fallback. Never submit the PE's pointer to a driver.
pub(super) fn gpu_fill(regs: &SyscallRegs) -> Option<bool> {
    use crate::drivers::gpu::{fill::Fill, probe_renderer, with_renderer};
    use libgpu_abi::{grid, GPU_COMPUTE_GRID};
    let (pixels, pitch, height) = (regs.r10, regs.rdx as u32, regs.r8 as u32);
    let bytes = helpers::copy_user_bytes(regs.r9, 16, 16)?;
    let rect = core::array::from_fn(|i| {
        u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
    });
    let fill = Fill::new(pitch, height, rect)?;
    let color = stack_arg(regs, 5)? as u32;
    if probe_renderer(|g| g.compute_caps())? & GPU_COMPUTE_GRID == 0
        || !helpers::is_user_range_writable(pixels, pitch as u64 * height as u64)
    {
        return None;
    }
    Some(fill.render(
        color,
        |job, data| with_renderer(|g| g.compute_grid(job, data)) == Some(true),
        |offset, row| helpers::copy_to_user_bytes(pixels + offset as u64, row, grid::MAX_BYTES),
    ))
}
