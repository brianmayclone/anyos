// SPDX-License-Identifier: MIT
//! Trace work from dequeue to return. The driver may already have freed the item.
//! Each worker handles just one callback at a time.
use alloc::vec::Vec;

#[derive(Default)]
pub(super) struct Active(Vec<(u32, u64)>);

impl Active {
    pub(super) const fn new() -> Self {
        Self(Vec::new())
    }

    pub(super) fn begin(&mut self, thread: u32, now: u64) {
        self.end(thread);
        self.0.push((thread, now));
    }

    pub(super) fn end(&mut self, thread: u32) {
        if let Some(i) = self.0.iter().position(|&(id, _)| id == thread) {
            self.0.swap_remove(i);
        }
    }

    /// Number still out, oldest worker and elapsed time in the caller's units.
    pub(super) fn sample(&self, now: u64) -> (usize, u32, u64) {
        self.0.iter().min_by_key(|&&(_, start)| start).map_or(
            (0, 0, 0),
            |&(id, start)| (self.0.len(), id, now.saturating_sub(start)),
        )
    }
}
