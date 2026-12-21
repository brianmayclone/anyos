//! Single-slot transport after the display pixels. Only AVM and the manager
//! see this region. The guest sees an immutable image through its DVD drive.
//! A producer publishes REQUEST with the total disc length, waits for READY,
//! then publishes one DATA frame at a time. Never expose a host path.
use core::sync::atomic::{AtomicU32, Ordering};

pub const OFFSET: usize = 16 + 4 * 1920 * 1080;
pub const CHUNK: usize = 512 * 1024;
pub const SIZE: usize = OFFSET + 4 + CHUNK;
pub const LIMIT: usize = 128 * 1024 * 1024;
pub const IDLE: u32 = 1;
pub const REQUEST: u32 = 1 << 31;
pub const READY: u32 = 2;
pub const DATA: u32 = 3;
pub const INSERTED: u32 = 4;
pub const FAILED: u32 = 5;
pub const CANCEL: u32 = 6;

/// The caller owns a display mapping of at least SIZE bytes throughout use.
pub struct Slot(*mut u32);
impl Slot {
    pub unsafe fn new(base: *mut u32) -> Self {
        Self(base.add(OFFSET / 4))
    }
    pub fn state(&self) -> u32 {
        unsafe { AtomicU32::from_ptr(self.0) }.load(Ordering::Acquire)
    }
    pub fn set(&self, value: u32) {
        unsafe { AtomicU32::from_ptr(self.0) }.store(value, Ordering::Release);
    }
    #[allow(dead_code)]
    pub fn send(&self, data: &[u8]) {
        assert!(data.len() <= CHUNK);
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), self.0.add(1).cast(), data.len());
        }
        self.set(DATA);
    }
}

#[derive(Default)]
pub struct Receiver {
    total: usize,
    image: alloc::vec::Vec<u8>,
}

impl Receiver {
    #[allow(dead_code)]
    pub fn step(&mut self, slot: &Slot, insert: impl FnOnce(alloc::vec::Vec<u8>) -> bool) {
        let state = slot.state();
        let reply = match state {
            CANCEL => {
                *self = Self::default();
                IDLE
            }
            n if n & REQUEST != 0 => {
                let size = (n & !REQUEST) as usize;
                *self = Self::default();
                if size == 0
                    || size > LIMIT
                    || size % 2048 != 0
                    || self.image.try_reserve_exact(size).is_err()
                {
                    FAILED
                } else {
                    self.total = size;
                    READY
                }
            }
            DATA if self.total > self.image.len() => {
                let pos = self.image.len();
                let n = CHUNK.min(self.total - pos);
                // Only expose initialized bytes. All lengths are derived
                // from the validated size and private receiver state.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        slot.0.add(1).cast::<u8>(),
                        self.image.as_mut_ptr().add(pos),
                        n,
                    );
                    self.image.set_len(pos + n);
                }
                if self.image.len() < self.total {
                    READY
                } else if insert(core::mem::take(self).image) {
                    INSERTED
                } else {
                    FAILED
                }
            }
            DATA => FAILED,
            _ => return,
        };
        // The producer may have cancelled while we copied this frame.
        // Leave CANCEL pending so our next step drops the partial image.
        let _ = unsafe { AtomicU32::from_ptr(slot.0) }.compare_exchange(
            state,
            reply,
            Ordering::Release,
            Ordering::Relaxed,
        );
    }
}
