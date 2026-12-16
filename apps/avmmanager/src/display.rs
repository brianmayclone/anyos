//! Single-producer display mapped for the lifetime of an avm child.
//! Header words are sequence (zero = idle, odd = writing), width, height and
//! reserved. The worker stores a tightly packed 32-bit image after the header.
use anyos_std::{ipc, Vec};
use core::sync::atomic::{fence, AtomicU32, Ordering};
use libanyui_client::Canvas;

const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;
const SIZE: u32 = (16 + 4 * WIDTH * HEIGHT) as u32;

pub struct Display {
    pub id: u32,
    base: *const u32,
    last: u32,
    pixels: Vec<u32>,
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
                self.base.add(1).read_volatile() as usize,
                self.base.add(2).read_volatile() as usize,
            )
        };
        if !(1..=WIDTH).contains(&w) || !(1..=HEIGHT).contains(&h) {
            return;
        }
        let cw = canvas.get_stride() as usize;
        let ch = canvas.get_height() as usize;
        if cw == 0 || ch == 0 {
            return;
        }
        let dw = cw.min(w * ch / h).max(1);
        let dh = ch.min(h * cw / w).max(1);
        let left = (cw - dw) / 2;
        let top = (ch - dh) / 2;
        self.pixels.resize(dw * dh, 0);
        for y in 0..dh {
            let start = 4 + (y * h / dh) * w;
            for x in 0..dw {
                self.pixels[y * dw + x] =
                    unsafe { self.base.add(start + x * w / dw).read_volatile() } | 0xff00_0000;
            }
        }
        fence(Ordering::Acquire);
        if seq.load(Ordering::Relaxed) != frame {
            return;
        }
        canvas.clear(0xff000000);
        let dest = canvas.get_buffer();
        if dest.is_null() {
            return;
        }
        for y in 0..dh {
            // The canvas backing is stable between UI calls. Both dimensions
            // were bounded by the current backing above.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.pixels.as_ptr().add(y * dw),
                    dest.add((y + top) * cw + left),
                    dw,
                );
            }
        }
        self.last = frame;
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        ipc::shm_unmap(self.id);
        ipc::shm_destroy(self.id);
    }
}
