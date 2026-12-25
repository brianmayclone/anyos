//! Who may use a connection.
//!
//! A program can end in the middle of a system call. It is not made to wait
//! for a server that no longer answers, so its lock stays behind. A thread
//! that only waits for the network leaves the connection in good order, and
//! the next one takes over from it.
use core::sync::atomic::{AtomicU64, Ordering};

/// The owner waits for the network and changes nothing.
const WAITING: u64 = 1 << 32;
/// Somebody ends threads and wants no changes meanwhile.
const STOPPED: u64 = 1 << 33;

pub struct Turn(AtomicU64);

impl Turn {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    /// Wait for the turn. `true` if its last owner has ended while it waited.
    pub fn take(&self) -> bool {
        let own = u64::from(crate::task::scheduler::pinned_current_tid()) + 1;
        let mut attempts = 0u32;
        loop {
            let now = self.0.load(Ordering::Relaxed);
            if now == 0 && self.replace(0, own) {
                return false;
            }
            if attempts % 64 == 63 && now & (WAITING | STOPPED) == WAITING {
                let owner = now as u32;
                if owner > 1 && crate::task::scheduler::thread_is_gone(owner - 1) && self.replace(now, own) {
                    return true;
                }
            }
            crate::task::scheduler::contention_backoff(&mut attempts);
        }
    }

    /// The turn, but only if nobody else has it
    pub fn try_take(&self) -> bool {
        self.replace(0, u64::from(crate::task::scheduler::pinned_current_tid()) + 1)
    }

    pub fn give(&self) {
        self.0.store(0, Ordering::Release);
    }

    /// Wait for the network. The connection is not touched until this returns.
    pub fn outside<T>(&self, wait: impl FnOnce() -> T) -> T {
        self.0.fetch_or(WAITING, Ordering::Release);
        let result = wait();
        let mut attempts = 0;
        loop {
            let now = self.0.load(Ordering::Relaxed);
            if now & STOPPED == 0 && self.replace(now, now & !WAITING) {
                return result;
            }
            crate::task::scheduler::contention_backoff(&mut attempts);
        }
    }

    /// Keep everybody from changing the connection. Fails while one does.
    pub fn try_stop(&self) -> bool {
        let now = self.0.load(Ordering::Relaxed);
        (now == 0 || now & (WAITING | STOPPED) == WAITING) && self.replace(now, now | STOPPED)
    }

    pub fn resume(&self) {
        self.0.fetch_and(!STOPPED, Ordering::Release);
    }

    pub fn owner(&self) -> Option<u32> {
        (self.0.load(Ordering::Relaxed) as u32).checked_sub(1)
    }

    fn replace(&self, old: u64, new: u64) -> bool {
        self.0.compare_exchange(old, new, Ordering::Acquire, Ordering::Relaxed).is_ok()
    }
}
