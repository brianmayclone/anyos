//! A value that the window and the threads share. Held for a moment only.
use anyos_std::process;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};

pub struct Lock<T>(AtomicBool, UnsafeCell<T>);

// SAFETY: `with` hands out the value to one thread at a time.
unsafe impl<T: Send> Sync for Lock<T> {}

impl<T> Lock<T> {
    pub const fn new(value: T) -> Self {
        Self(AtomicBool::new(false), UnsafeCell::new(value))
    }
    /// Must not be used inside of itself.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self.0.swap(true, Ordering::Acquire) {
            process::sleep(1);
        }
        // SAFETY: the flag is ours until it is cleared below.
        let result = f(unsafe { &mut *self.1.get() });
        self.0.store(false, Ordering::Release);
        result
    }
}
