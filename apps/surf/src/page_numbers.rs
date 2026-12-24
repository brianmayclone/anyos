// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Every page gets a number of its own, and what is loaded for it carries
//! that number. A number is valid until its tab moves on or is closed. What
//! other tabs do has no influence on it.

use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

pub(crate) struct PageNumbers {
    lock: AtomicBool,
    /// The newest number and those that are valid.
    pages: UnsafeCell<(u32, Vec<u32>)>,
}

// The numbers are accessed only while holding the lock.
unsafe impl Sync for PageNumbers {}

pub(crate) static PAGES: PageNumbers = PageNumbers::new();

impl PageNumbers {
    pub(crate) const fn new() -> Self {
        Self { lock: AtomicBool::new(false), pages: UnsafeCell::new((0, Vec::new())) }
    }

    fn with<R>(&self, f: impl FnOnce(&mut (u32, Vec<u32>)) -> R) -> R {
        while self.lock.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        let result = f(unsafe { &mut *self.pages.get() });
        self.lock.store(false, Ordering::Release);
        result
    }

    /// The number for the page that follows `previous` in its tab.
    pub(crate) fn follow(&self, previous: u32) -> u32 {
        self.with(|(newest, valid)| {
            valid.retain(|&number| number != previous);
            *newest += 1;
            valid.push(*newest);
            *newest
        })
    }

    pub(crate) fn end(&self, number: u32) {
        self.with(|(_, valid)| valid.retain(|&other| other != number));
    }

    pub(crate) fn is_valid(&self, number: u32) -> bool {
        self.with(|(_, valid)| valid.contains(&number))
    }
}
