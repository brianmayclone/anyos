// SPDX-License-Identifier: MIT
//! What a fence had before a program set it back. A thread that waits looks only now and
//! then, and its value may have been there in between. This stands at the end of the page of
//! the fence: behind the value a card may write something of its own.
use core::sync::atomic::{AtomicU64, Ordering};

const KEPT: u64 = 8;
const TIMES: usize = 512 - KEPT as usize - 1;

/// The page of a fence
pub struct History<'a>(&'a [AtomicU64; 512]);

impl History<'_> {
    /// # Safety
    /// A page that stays as long as this, of which everybody writes whole words.
    pub unsafe fn of(page: u64) -> Self {
        Self(unsafe { &*(page as *const [AtomicU64; 512]) })
    }
    /// How often it went back. A thread asks this before it looks at the value.
    pub fn times(&self) -> u64 {
        self.0[TIMES].load(Ordering::Acquire)
    }
    /// It goes back. The page must not have the smaller value yet.
    pub(super) fn note(&self, highest: u64) {
        let times = self.times();
        self.0[TIMES + 1 + (times % KEPT) as usize].store(highest, Ordering::Release);
        self.0[TIMES].store(times.wrapping_add(1), Ordering::Release);
    }
    /// Whether it had at least this since `times` was `first`. Only the last ones are kept.
    pub fn had(&self, first: u64, wanted: u64) -> bool {
        let times = self.times();
        (1..=times.wrapping_sub(first).min(KEPT))
            .any(|i| self.0[TIMES + 1 + (times.wrapping_sub(i) % KEPT) as usize].load(Ordering::Acquire) >= wanted)
    }
}
