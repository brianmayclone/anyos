//! Yielding mutex — gives up the current time slice instead of spinning
//! with interrupts disabled, so other threads (including the compositor)
//! keep running while the caller waits.
//!
//! One atomic word publishes both ownership and lock state. When the
//! mutex is contended the thread briefly yields, then backs off to a one-tick
//! scheduler sleep if contention persists.  This avoids the lost-wakeup race
//! inherent in block/wake designs and requires zero heap allocation, while
//! preventing hot yield loops when no runnable thread can make progress.
//!
//! **Must NOT be used from interrupt handlers** — only from preemptible
//! kernel context (syscalls, kernel threads).

use core::sync::atomic::{AtomicU64, Ordering};
use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};

/// A yielding mutex that gives up its time slice when contended.
///
/// Interrupts stay enabled between retries, so timer/mouse/keyboard
/// events are processed normally even during long-held locks (e.g. VFS
/// disk I/O).
pub struct Mutex<T> {
    // Track the thread (not the CPU). A holder can migrate between retries.
    // Encode TID + 1 in 64 bits so even early boot TID 0 owns the lock.
    owner: AtomicU64,
    data: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Mutex<T> {}
unsafe impl<T: Send> Send for Mutex<T> {}

/// RAII guard for a held [`Mutex`].
///
/// Provides `Deref`/`DerefMut` access to the protected data.  Releases
/// the mutex when dropped.
pub struct MutexGuard<'a, T> {
    mutex: &'a Mutex<T>,
}

impl<T> Mutex<T> {
    /// Create a new unlocked mutex wrapping the given data.
    pub const fn new(data: T) -> Self {
        Mutex {
            owner: AtomicU64::new(0),
            data: UnsafeCell::new(data),
        }
    }

    /// Acquire the mutex, yielding the current time slice if contended.
    pub fn lock(&self) -> MutexGuard<'_, T> {
        let mut attempts = 0u32;
        loop {
            if let Some(guard) = self.try_lock() {
                return guard;
            }
            crate::task::scheduler::contention_backoff(&mut attempts);
        }
    }

    /// Try to acquire the mutex without blocking.
    ///
    /// Returns `Some(guard)` if the mutex was free, `None` if it was already
    /// held. Never blocks or yields. Safe to call from any context including
    /// panic handlers where yielding is not possible.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        if self.owner.load(Ordering::Relaxed) != 0 {
            return None;
        }
        let tid = crate::task::scheduler::pinned_current_tid();
        self.owner.compare_exchange(0, u64::from(tid) + 1, Ordering::Acquire, Ordering::Relaxed)
            .ok().map(|_| MutexGuard { mutex: self })
    }

    /// Check if this mutex is currently held (by any thread).
    pub fn is_locked(&self) -> bool {
        self.owner.load(Ordering::Acquire) != 0
    }

    /// The thread that holds it, for messages.
    pub fn owner(&self) -> Option<u32> {
        (self.owner.load(Ordering::Acquire) as u32).checked_sub(1)
    }

    /// Fault recovery cannot wait for the lock or release another thread's guard.
    pub fn is_owned_by_thread(&self, tid: u32) -> bool {
        tid != 0 && self.owner.load(Ordering::Acquire) == u64::from(tid) + 1
    }

    /// Force-release the mutex unconditionally.
    ///
    /// # Safety
    /// Only call from a fault/panic handler when the current thread is known
    /// to hold the mutex and is about to be killed. The protected data may be
    /// in a partially-modified state — no further access should occur.
    pub unsafe fn force_unlock(&self) {
        self.owner.store(0, Ordering::Release);
    }
}

impl<'a, T> Deref for MutexGuard<'a, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.mutex.data.get() }
    }
}

impl<'a, T> DerefMut for MutexGuard<'a, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.mutex.data.get() }
    }
}

impl<'a, T> Drop for MutexGuard<'a, T> {
    fn drop(&mut self) {
        self.mutex.owner.store(0, Ordering::Release);
    }
}
