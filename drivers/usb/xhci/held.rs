// SPDX-License-Identifier: MIT
//! The lock of all controllers, which tells who keeps it for too long.
//!
//! Interrupts of the processor stay off meanwhile, and no other USB device is
//! served. The detailed log names the place.
use super::Controllers;
use crate::arch::x86::pit::elapsed_100ns;
use crate::sync::spinlock::{Spinlock, SpinlockGuard};
use core::ops::{Deref, DerefMut};
use core::panic::Location;

/// One picture on the screen. A person notices more.
const TOO_LONG_MS: u64 = 16;

pub(super) struct Registry(Spinlock<Controllers>);

pub(super) struct Held {
    /// Only empty while it is given back
    guard: Option<SpinlockGuard<'static, Controllers>>,
    since: u64,
    place: &'static Location<'static>,
}

impl Registry {
    pub(super) const fn new(controllers: Controllers) -> Self {
        Self(Spinlock::new(controllers))
    }

    #[track_caller]
    pub(super) fn lock(&'static self) -> Held {
        let place = Location::caller();
        let guard = Some(self.0.lock());
        Held { guard, since: elapsed_100ns(), place }
    }
}

impl Deref for Held {
    type Target = Controllers;
    fn deref(&self) -> &Controllers {
        self.guard.as_ref().unwrap()
    }
}

impl DerefMut for Held {
    fn deref_mut(&mut self) -> &mut Controllers {
        self.guard.as_mut().unwrap()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let ms = elapsed_100ns().saturating_sub(self.since) / 10_000;
        // Print without the lock, a serial line is slow.
        drop(self.guard.take());
        if ms >= TOO_LONG_MS {
            crate::serial_verbose_println!("  xHCI: lock held {} ms at {}:{}", ms, self.place.file(), self.place.line());
        }
    }
}
