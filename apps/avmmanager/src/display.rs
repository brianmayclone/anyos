//! Single-producer display mapped for the lifetime of an avm child.
//! Header words are sequence (zero = idle, odd = writing), width, height and
//! reserved. The worker stores a tightly packed 32-bit image after the header.
use crate::viewport::{Viewport, MAX_HEIGHT, MAX_WIDTH};
use anyos_std::{ipc, Vec};
use core::sync::atomic::{fence, AtomicU32, Ordering};
use libanyui_client::Canvas;

const SIZE: u32 = 16 + 4 * MAX_WIDTH * MAX_HEIGHT;

pub struct Display {
    pub id: u32,
    base: *const u32,
    last: u32,
    pixels: Vec<u32>,
    pub viewport: Option<Viewport>,
    pub pointer: Option<(i32, i32)>,
    pub buttons: u8,
    pub keys: [bool; 256],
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
            base,
            last: 0,
            pixels: Vec::new(),
            viewport: None,
            pointer: None,
            buttons: 0,
            keys: [false; 256],
        })
    }

    pub fn ready(&self) -> bool {
        self.last != 0
    }

    pub fn refresh(&mut self, canvas: Canvas) {
        // The child can change its resolution mid-frame. Always check bounds
        // before trusting dimensions, and avoid holding a reference to pixels
        // while the producer might be writing again.
        let seq = unsafe { &*(self.base as *const AtomicU32) };
        let frame = seq.load(Ordering::Acquire);
        if frame == 0 || frame == self.last || frame & 1 != 0 {
            return;
        }
        let (w, h) = unsafe {
            (
                self.base.add(1).read_volatile(),
                self.base.add(2).read_volatile(),
            )
        };
        let Some(viewport) = Viewport::fit(w, h) else {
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
        if self.viewport != Some(viewport) {
            // Preserve the full source image. anyUI samples it directly
            // into physical pixels, including after a desktop DPI change.
            if !canvas.set_pixel_size(w, h) {
                return;
            }
            let (x, y) = viewport.origin();
            canvas.set_position(x, y);
            canvas.set_size(viewport.width, viewport.height);
            self.viewport = Some(viewport);
            self.pointer = None;
        }
        if canvas.get_stride() != w || canvas.get_height() != h {
            return;
        }
        let dest = canvas.get_buffer();
        if dest.is_null() {
            return;
        }
        // No UI calls between reading the backing pointer and copying.
        unsafe {
            core::ptr::copy_nonoverlapping(self.pixels.as_ptr(), dest, count);
        }
        // A state change invalidates this canvas without blanking it first.
        canvas.set_state(frame);
        self.last = frame;
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        ipc::shm_unmap(self.id);
        ipc::shm_destroy(self.id);
    }
}
