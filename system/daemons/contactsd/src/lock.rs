//! Minimal spin lock for state shared between the IPC loop and the sync thread.
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

pub struct Lock<T> {
    flag: AtomicBool,
    value: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Lock<T> {}

impl<T> Lock<T> {
    pub const fn new(v: T) -> Self {
        Self { flag: AtomicBool::new(false), value: UnsafeCell::new(v) }
    }

    /// Run `f` with exclusive access. Never call `with` again from inside `f`
    /// and never do network I/O inside it.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self.flag.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            anyos_std::process::yield_cpu();
        }
        let r = f(unsafe { &mut *self.value.get() });
        self.flag.store(false, Ordering::Release);
        r
    }
}
