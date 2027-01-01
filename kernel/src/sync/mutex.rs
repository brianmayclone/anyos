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
//! A thread that uses the mutex all the time would take it again long before
//! a sleeping one looks. Somebody who writes a large file kept others away from
//! the file system for seconds that way. So whoever has to sleep reserves the
//! mutex, and all others leave it to that thread. A reservation that nobody
//! renews ends soon: its thread may have been ended. The end of the lock wakes
//! the thread with the reservation at once, the tick is only the safety net.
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
    /// Who gets the mutex next: TID + 1 below, tick of the last look above.
    next: AtomicU64,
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

/// `contention_backoff` only yields this often, then it sleeps.
const YIELDS: u32 = 3;
/// A waiting thread looks every tick. One that was away longer than this many
/// ticks loses its reservation.
const RESERVED_TICKS: u32 = 20;

/// Whether the thread `me` (TID + 1) may take or reserve a mutex.
pub(crate) fn reservation_open(next: u64, me: u32, now: u32) -> bool {
    let (thread, since) = (next as u32, (next >> 32) as u32);
    thread == 0 || thread == me || now.wrapping_sub(since) > RESERVED_TICKS
}

impl<T> Mutex<T> {
    /// Create a new unlocked mutex wrapping the given data.
    pub const fn new(data: T) -> Self {
        Mutex {
            owner: AtomicU64::new(0),
            next: AtomicU64::new(0),
            data: UnsafeCell::new(data),
        }
    }

    /// Acquire the mutex, yielding the current time slice if contended.
    pub fn lock(&self) -> MutexGuard<'_, T> {
        if self.next.load(Ordering::Relaxed) == 0 {
            if let Some(guard) = self.try_lock() {
                return guard;
            }
        }
        self.wait()
    }

    #[cold]
    fn wait(&self) -> MutexGuard<'_, T> {
        let me = crate::task::scheduler::current_tid() + 1;
        let mut attempts = 0u32;
        loop {
            let now = crate::arch::hal::timer_current_ticks() as u32;
            let next = self.next.load(Ordering::Relaxed);
            let open = reservation_open(next, me, now);
            if open {
                if let Some(guard) = self.try_lock() {
                    // The own reservation, or one that has expired.
                    if next != 0 {
                        let _ = self.next.compare_exchange(next, 0, Ordering::Relaxed, Ordering::Relaxed);
                    }
                    return guard;
                }
                if attempts >= YIELDS {
                    let mine = u64::from(now) << 32 | u64::from(me);
                    if self.next.compare_exchange(next, mine, Ordering::SeqCst, Ordering::Relaxed).is_ok() {
                        let taken = || self.owner.load(Ordering::SeqCst) != 0;
                        crate::task::scheduler::sleep_for_lock(self as *const Self as *const () as usize, taken);
                        continue;
                    }
                }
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
        let tid = crate::task::scheduler::current_tid();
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

    /// End a lock whose guard was forgotten, and wake whoever is next.
    ///
    /// # Safety
    /// Only for the thread that holds the mutex.
    pub unsafe fn unlock(&self) {
        drop(MutexGuard { mutex: self });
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
        let mutex = self.mutex;
        mutex.owner.store(0, Ordering::Release);
        // A reservation that comes just now is not seen here. It then waits
        // for the tick, which is cheaper than a barrier at the end of each lock.
        let next = mutex.next.load(Ordering::Relaxed) as u32;
        if next != 0 {
            crate::task::scheduler::released(next - 1, mutex as *const Mutex<T> as *const () as usize);
        }
    }
}
