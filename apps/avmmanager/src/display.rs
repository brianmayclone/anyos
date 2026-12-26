//! Single-producer display mapped for the lifetime of an avm child.
//! Header words are sequence (zero = idle, odd = writing), width with
//! `libavm::OWN_POINTER`, height and
//! attached gamepad token (zero = none). The worker stores a tightly packed 32-bit image after the header.
use crate::viewport::{size_packet, wanted_size, Viewport, MAX_HEIGHT, MAX_WIDTH};
use anyos_std::{ipc, sys, Vec};
use core::sync::atomic::{fence, AtomicU32, Ordering};
use libanyui_client::{dpi, theme, Canvas};

const _: () = assert!(16 + 4 * MAX_WIDTH * MAX_HEIGHT == crate::transfer::OFFSET as u32);
const SIZE: u32 = crate::clipboard::SIZE as u32;

pub struct Display {
    pub id: u32,
    pub tray: crate::transfer::Slot,
    pub clipboard: crate::clipboard::Clipboard,
    base: *const u32,
    last: u32,
    scale: u32,
    pixels: Vec<u32>,
    pub viewport: Option<Viewport>,
    /// The picture contains the pointer of the guest.
    pub own_pointer: bool,
    pub pointer: Option<(i32, i32)>,
    pub buttons: u8,
    pub keys: [bool; 256],
    /// Size that the guest was last asked for
    asked: Option<(u32, u32)>,
    /// Size of the area and since when it has it
    area: ((u32, u32), u32),
}

impl Display {
    pub fn new() -> Result<Self, &'static str> {
        let id = ipc::shm_create(SIZE);
        if matches!(id, 0 | u32::MAX) {
            return Err("Could not allocate the guest display.");
        }
        let address = ipc::shm_map(id);
        if matches!(address, 0 | u32::MAX) {
            ipc::shm_destroy(id);
            return Err("Could not map the guest display.");
        }
        let base = address as *mut u32;
        // The worker has not been spawned yet.
        unsafe {
            core::ptr::write_bytes(base, 0, 4);
        }
        Ok(Self {
            id,
            tray: unsafe { crate::transfer::Slot::new(base) },
            clipboard: unsafe { crate::clipboard::Clipboard::new(base.cast()) },
            base,
            last: 0,
            scale: 0,
            pixels: Vec::new(),
            viewport: None,
            own_pointer: false,
            pointer: None,
            buttons: 0,
            keys: [false; 256],
            asked: None,
            area: ((0, 0), 0),
        })
    }

    pub fn gamepad(&self) -> u32 {
        unsafe { (&*(self.base.add(3) as *const AtomicU32)).load(Ordering::Acquire) }
    }
    pub fn ready(&self) -> bool {
        self.last != 0
    }

    /// Ask the guest to fill the window, but not while the user still drags its
    /// edge: every new size makes the guest rebuild its desktop.
    pub fn follow(&mut self, area: (u32, u32), send: impl FnOnce(&[u8]) -> bool) {
        let now = sys::uptime_ms();
        if self.area.0 != area {
            self.area = (area, now);
        }
        let wanted = wanted_size(area);
        let settled = self.asked.is_none() || now.wrapping_sub(self.area.1) >= 300;
        if let Some(size) = wanted.filter(|_| settled && wanted != self.asked) {
            if send(&size_packet(size)) {
                self.asked = wanted;
            }
        }
    }

    pub fn refresh(&mut self, canvas: Canvas, area: (u32, u32)) {
        // The child can change its resolution mid-frame. Always check bounds
        // before trusting dimensions, and avoid holding a reference to pixels
        // while the producer might be writing again.
        let seq = unsafe { &*(self.base as *const AtomicU32) };
        let frame = seq.load(Ordering::Acquire);
        let scale = theme::get_scale_factor();
        if frame == 0
            || (frame == self.last
                && scale == self.scale
                && self.viewport.is_some_and(|v| v.area == area))
            || frame & 1 != 0
        {
            return;
        }
        let (w, h) = unsafe {
            (
                self.base.add(1).read_volatile(),
                self.base.add(2).read_volatile(),
            )
        };
        let own_pointer = w & libavm::OWN_POINTER != 0;
        let w = w & !libavm::OWN_POINTER;
        let Some(viewport) = Viewport::fit(w, h, area) else {
            return;
        };
        let count = (w * h) as usize;
        self.pixels.resize(count, 0);
        let source = unsafe { self.base.add(4) };
        for (i, pixel) in self.pixels.iter_mut().enumerate() {
            *pixel = unsafe { source.add(i).read_volatile() } | 0xff00_0000;
        }
        fence(Ordering::Acquire);
        if seq.load(Ordering::Relaxed) != frame {
            return;
        }
        let (x, y) = viewport.origin();
        // Match anyUI's physical edge rounding at fractional scale factors.
        // On small displays a nearest-neighbour blit can drop whole strokes
        // from the installer text. Filter down to device pixels exactly once.
        let device_w = dpi::span(x, viewport.width, scale).1.max(1);
        let device_h = dpi::span(y, viewport.height, scale).1.max(1);
        let (bw, bh) = if device_w < w || device_h < h {
            (device_w, device_h)
        } else {
            (w, h)
        };
        if self.viewport != Some(viewport) || self.scale != scale {
            if !canvas.set_pixel_size(bw, bh) {
                return;
            }
            canvas.set_position(x, y);
            canvas.set_size(viewport.width, viewport.height);
            self.viewport = Some(viewport);
            self.pointer = None;
        }
        if canvas.get_stride() != bw || canvas.get_height() != bh {
            return;
        }
        let dest = canvas.get_buffer();
        if dest.is_null() {
            return;
        }
        // No UI calls between reading the backing pointer and copying.
        let dest = unsafe { core::slice::from_raw_parts_mut(dest, (bw * bh) as usize) };
        if (bw, bh) == (w, h) {
            dest.copy_from_slice(&self.pixels);
        } else if !libimage_client::scale_image(
            &self.pixels,
            w,
            h,
            dest,
            bw,
            bh,
            libimage_client::MODE_SCALE,
        ) {
            return;
        }
        // A state change invalidates this canvas without blanking it first.
        canvas.set_state(frame);
        self.own_pointer = own_pointer;
        self.last = frame;
        self.scale = scale;
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        ipc::shm_unmap(self.id);
        ipc::shm_destroy(self.id);
    }
}
