// SPDX-License-Identifier: MIT
//! Threads of programs that wait for fences. They look once a tick, and the engine wakes
//! them as soon as a fence has got there.
use super::scheduler;
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

/// The thread, and numbers of the engine with the values that it wants
struct Entry(u32, Vec<(u32, u64)>);
static WAITING: Spinlock<Vec<Entry>> = Spinlock::new(Vec::new());
/// So that an engine for which nobody waits needs no lock
static MANY: AtomicUsize = AtomicUsize::new(0);

/// The calling thread is in the list as long as this lives. It looks at its fences once
/// more after this was made, or it sleeps for a tick that it did not need.
pub(super) struct Waiting(u32);
impl Waiting {
    pub(super) fn new(fences: Vec<(u32, u64)>) -> Self {
        let thread = scheduler::current_tid();
        WAITING.lock().push(Entry(thread, fences));
        MANY.fetch_add(1, Ordering::SeqCst);
        Self(thread)
    }
}
impl Drop for Waiting {
    fn drop(&mut self) {
        let mut all = WAITING.lock();
        if let Some(i) = all.iter().position(|e| e.0 == self.0) {
            let gone = all.swap_remove(i);
            MANY.fetch_sub(1, Ordering::SeqCst);
            drop(all);
            drop(gone);
        }
    }
}

/// A fence has this value now. Numbers of two cards may be the same: then a thread looks
/// once too often. Threads stay in the list while they are woken, so none is woken out of
/// something else.
pub(in super::super) fn reached(fence: u32, value: u64) {
    if MANY.load(Ordering::SeqCst) == 0 {
        return;
    }
    for Entry(thread, fences) in WAITING.lock().iter() {
        if fences.iter().any(|(id, wanted)| *id == fence && value >= *wanted) {
            scheduler::wake_thread(*thread);
        }
    }
}
