//! Requests of programs to keep the computer or its display awake.
//! The session decides about rest and asks here once per second. A request
//! ends with its last reference, so a program that ends cannot leave one.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const DISPLAY: u32 = 1;
pub const SYSTEM: u32 = 2;
static ACTIVE: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ONCE: AtomicU32 = AtomicU32::new(0);

/// Counts per kind, as the same request may be set several times.
#[derive(Default)]
pub struct Request([AtomicU32; 2]);

impl Request {
    pub fn set(&self, kinds: u32) {
        for (i, own) in self.0.iter().enumerate().filter(|(i, _)| kinds >> i & 1 != 0) {
            own.fetch_add(1, Relaxed);
            ACTIVE[i].fetch_add(1, Relaxed);
        }
    }

    /// False if one of the kinds was not set. Nothing changes for that kind.
    pub fn clear(&self, kinds: u32) -> bool {
        let mut all = true;
        for (i, own) in self.0.iter().enumerate().filter(|(i, _)| kinds >> i & 1 != 0) {
            if own.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok() {
                ACTIVE[i].fetch_sub(1, Relaxed);
            } else {
                all = false;
            }
        }
        all
    }

    pub fn kinds(&self) -> u32 {
        (self.0[0].load(Relaxed) != 0) as u32 | ((self.0[1].load(Relaxed) != 0) as u32) << 1
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        for (own, all) in self.0.iter().zip(&ACTIVE) {
            all.fetch_sub(own.load(Relaxed), Relaxed);
        }
    }
}

/// Count as activity once, without a lasting request.
pub fn touch(kinds: u32) {
    ONCE.fetch_or(kinds & (DISPLAY | SYSTEM), Relaxed);
}

/// What has to stay awake now. For the session, as this uses up `touch`.
pub fn take() -> u32 {
    let lasting = (0..2).filter(|&i| ACTIVE[i].load(Relaxed) != 0).fold(0, |all, i| all | 1 << i);
    lasting | ONCE.swap(0, Relaxed)
}
