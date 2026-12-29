//! Work that one thread at a time does while all others go on without it.
//!
//! A native thread that is ended from outside never runs again, also in the
//! middle of a system call, and nothing that it holds is dropped. A flag that
//! only says "somebody does it" then says so until the next start. A role
//! knows who does it, and the next one takes it over from an ended thread.
use crate::task::scheduler::{has_ended, pinned_current_tid};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, Ordering};

/// Thread that has the role, or 0
pub struct Role(AtomicU32);

/// Gives the role back on drop. Stays with the thread that took it.
pub struct Held<'a> {
    role: &'a Role,
    tid: u32,
    /// The one before ended in the middle of the work.
    pub taken_over: bool,
    _thread: PhantomData<*const ()>,
}

impl Role {
    pub const fn new() -> Self {
        Self(AtomicU32::new(0))
    }

    /// `None` while somebody has it, also the caller itself. Only for threads,
    /// and not while the lock of the scheduler is held.
    pub fn try_enter(&self) -> Option<Held<'_>> {
        let tid = pinned_current_tid();
        if tid == 0 {
            return None;
        }
        let take = |from| self.0.compare_exchange(from, tid, Ordering::Acquire, Ordering::Relaxed);
        let taken_over = match take(0) {
            Ok(_) => false,
            // Of several who find the same ended thread only one gets it.
            Err(owner) if owner != tid && has_ended(owner) && take(owner).is_ok() => true,
            Err(_) => return None,
        };
        Some(Held { role: self, tid, taken_over, _thread: PhantomData })
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let _ = self.role.0.compare_exchange(self.tid, 0, Ordering::Release, Ordering::Relaxed);
    }
}
