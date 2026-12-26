//! Exchange between the threads of a machine. Whoever opens it is alone with
//! the content, so nobody may do slow work in there.
use anyos_std::process;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering::*},
};

pub(super) struct Mailbox<T> {
    busy: AtomicBool,
    content: UnsafeCell<T>,
}
// Only the owner of `busy` reaches the content.
unsafe impl<T: Send> Sync for Mailbox<T> {}

impl<T> Mailbox<T> {
    pub const fn new(content: T) -> Self {
        Self { busy: AtomicBool::new(false), content: UnsafeCell::new(content) }
    }

    pub fn open<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self.busy.compare_exchange_weak(false, true, Acquire, Relaxed).is_err() {
            process::yield_cpu();
        }
        // SAFETY: this thread owns the mailbox, and `f` keeps no reference.
        let result = f(unsafe { &mut *self.content.get() });
        self.busy.store(false, Release);
        result
    }
}
