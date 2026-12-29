//! Work that one thread at a time does while all others go on without it.
//!
//! A native thread that is ended from outside never runs again, also in the
//! middle of a system call, and nothing that it holds is dropped. A flag that
//! only says "somebody does it" then says so until the next start. A role
//! knows who does it, and the next one takes it over from an ended thread.
use crate::task::scheduler::{has_ended, pinned_current_tid};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicU64, Ordering};

/// Low half: thread that has the role, or 0. High half: how often it was
/// taken, so that a thread with the number of an ended one is not mistaken for it.
pub struct Role(AtomicU64);

/// Gives the role back on drop. Stays with the thread that took it.
pub struct Held<'a> {
    role: &'a Role,
    word: u64,
    /// The one before ended in the middle of the work.
    pub taken_over: bool,
    _thread: PhantomData<*const ()>,
}

impl Role {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    /// `None` while somebody has it, also the caller itself. Only for threads,
    /// and not while the lock of the scheduler is held.
    pub fn try_enter(&self) -> Option<Held<'_>> {
        let tid = pinned_current_tid();
        if tid == 0 {
            return None;
        }
        let seen = self.0.load(Ordering::Relaxed);
        let owner = seen as u32;
        if owner != 0 && (owner == tid || !has_ended(owner)) {
            return None;
        }
        let word = ((seen >> 32) + 1) << 32 | tid as u64;
        // Of several who find the same ended thread only one gets it.
        self.0.compare_exchange(seen, word, Ordering::Acquire, Ordering::Relaxed).ok()?;
        Some(Held { role: self, word, taken_over: owner != 0, _thread: PhantomData })
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let free = self.word >> 32 << 32;
        let _ = self.role.0.compare_exchange(self.word, free, Ordering::Release, Ordering::Relaxed);
    }
}
