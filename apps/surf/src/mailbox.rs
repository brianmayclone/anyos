//! Hand-over between the UI thread and threads that own a connection.
use alloc::collections::VecDeque;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};

#[path = "event_source_queue.rs"]
mod queue;

/// Bounded queue from a connection thread to the UI thread.
pub(crate) struct Mailbox<T> {
    lock: AtomicBool,
    pub(crate) cancelled: AtomicBool,
    notices: UnsafeCell<VecDeque<T>>,
}

// The queue is accessed only while holding lock.
unsafe impl<T: Send> Sync for Mailbox<T> {}

impl<T> Mailbox<T> {
    pub(crate) const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            notices: UnsafeCell::new(VecDeque::new()),
        }
    }

    pub(crate) fn with_queue<R>(&self, f: impl FnOnce(&mut VecDeque<T>) -> R) -> R {
        while self.lock.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        let result = f(unsafe { &mut *self.notices.get() });
        self.lock.store(false, Ordering::Release);
        result
    }

    pub(crate) fn push(&self, mut notice: T) -> bool {
        while !self.cancelled.load(Ordering::Acquire) {
            match self.with_queue(|pending| queue::enqueue(pending, notice)) {
                Ok(()) => return true,
                Err(pending) => notice = pending,
            }
            anyos_std::process::sleep(20);
        }
        false
    }
}
