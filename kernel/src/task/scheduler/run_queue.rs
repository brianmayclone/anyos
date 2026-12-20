//! Bitmap-indexed multi-level FIFO priority queue for O(1) thread selection.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use super::NUM_PRIORITIES;

// Mix consecutive blocks of 1024 TIDs to avoid aliasing strided workers.
// A fixed table keeps the
// membership check allocation-free even when all runnable threads wake at
// once. Each bucket can hold at most 2^22 distinct nonzero u32 TIDs.
const TID_BUCKETS: usize = 1024;

#[inline]
fn bucket(tid: u32) -> usize {
    (tid ^ (tid >> TID_BUCKETS.trailing_zeros())) as usize % TID_BUCKETS
}

#[inline]
fn tag(tid: u32) -> u64 {
    ((tid as u64) << 32) | 1
}

/// Per-CPU multi-level priority queue with O(1) highest-priority lookup.
///
/// 128 priority levels (0 = lowest / idle, 127 = highest / real-time).
/// A 2×u64 bitmap tracks which levels have queued threads. Finding the
/// highest non-empty level is a single `leading_zeros` operation.
pub(super) struct RunQueue {
    /// One FIFO queue per priority level.
    levels: Vec<VecDeque<u32>>,
    /// Bitmap: bit `p` set ⟺ `levels[p]` is non-empty.
    /// `bits[0]` covers priorities 0–63, `bits[1]` covers 64–127.
    bits: [u64; 2],
    /// Cached total count — avoids O(128) sum on every `total_count()` call.
    count: usize,
    // Signed debt in dispatches. A negative value represents spare turns
    // earned by serving peers after the last reservation was paid off.
    wake_budget_delay: i8,
    /// Set only after a complete inspection found exclusively saved
    /// kernel continuations owned by this CPU. Removing entries preserves
    /// that fact. Every insertion must invalidate it.
    local_only: bool,
    /// A zero counter proves absence. Collisions still require an exact TID
    /// comparison in the FIFOs. Allocate once at scheduler initialization.
    occupancy: Vec<u64>,
}

/// Classify the wait when armed. Time spent waiting for CPU service after
/// the last expiry is not part of this wait. Deadlines use half-range order.
pub(super) fn short_timeout(now: u32, deadline: u32) -> bool {
    // The HAL uses millisecond ticks. A two-tick polling loop can demand
    // 500 extra turns per second, exceeding the deep-queue budget by itself.
    (deadline.wrapping_sub(now) as i32) <= 2
}

impl RunQueue {
    pub(super) fn new() -> Self {
        let mut levels = Vec::with_capacity(NUM_PRIORITIES);
        for _ in 0..NUM_PRIORITIES {
            levels.push(VecDeque::new());
        }
        RunQueue {
            levels,
            bits: [0; 2],
            count: 0,
            wake_budget_delay: 0,
            local_only: false,
            occupancy: alloc::vec![0; TID_BUCKETS],
        }
    }

    /// Enqueue a TID at the given priority level (back of FIFO).
    /// Defensive against duplicate wakeups: if the TID is already queued, move
    /// it to the new priority instead of inserting a second copy.
    pub(super) fn enqueue(&mut self, tid: u32, priority: u8) {
        if tid == 0 {
            return;
        }
        self.remove(tid);
        self.local_only = false;
        let p = (priority as usize).min(NUM_PRIORITIES - 1);
        self.levels[p].push_back(tid);
        self.bits[p / 64] |= 1u64 << (p % 64);
        self.count += 1;
        self.occupancy[bucket(tid)] = self.occupancy[bucket(tid)].wrapping_add(tag(tid));
    }

    /// Under contention let one short display wake pass equal-priority
    /// peers. Deep queues have a longer FIFO wait, so reduce the delay
    /// there. Return true only if this wake actually advanced in the queue.
    pub(super) fn enqueue_wake(&mut self, tid: u32, priority: u8, interactive: bool) -> bool {
        let p = priority as usize;
        let delay = self.wake_budget_delay.max(0) as usize;
        if interactive && tid != 0 && p > 0 && p < NUM_PRIORITIES {
            let peers = self.levels[p].len();
            // On a deep queue a burst may use two spare dispatches.
            // Charging three still places the next arrival behind the
            // first, even at full credit. Shallow queues never use credit.
            if peers > delay && (delay == 0 || (peers >= 4 && delay <= 3)) {
                self.remove(tid);
                self.local_only = false;
                self.levels[p].insert(delay, tid);
                self.bits[p / 64] |= 1u64 << (p % 64);
                self.count += 1;
                self.occupancy[bucket(tid)] = self.occupancy[bucket(tid)].wrapping_add(tag(tid));
                self.wake_budget_delay = if peers >= 4 {
                    self.wake_budget_delay + 3
                } else {
                    4
                };
                return true;
            }
        }
        self.enqueue(tid, priority);
        false
    }

    pub(super) fn mark_local_only(&mut self) {
        self.local_only = true;
    }

    pub(super) fn steal_load(&self) -> usize {
        if self.local_only {
            0
        } else {
            self.count
        }
    }

    pub(super) fn record_dispatch(&mut self) {
        self.wake_budget_delay = (self.wake_budget_delay - 1).max(-2);
    }

    /// Inspect each queued TID at most once in priority/FIFO order. A skipped
    /// entry stays in its original position until its context is safe to use.
    pub(super) fn find_candidate<T>(
        &self,
        mut inspect: impl FnMut(u32) -> Option<T>,
    ) -> Option<(usize, usize, T)> {
        for word_index in (0..2).rev() {
            let mut word = self.bits[word_index];
            while word != 0 {
                let bit = 63 - word.leading_zeros() as usize;
                word &= !(1u64 << bit);
                let priority = word_index * 64 + bit;
                for (offset, &tid) in self.levels[priority].iter().enumerate() {
                    if let Some(candidate) = inspect(tid) {
                        return Some((priority, offset, candidate));
                    }
                }
            }
        }
        None
    }

    /// The caller holds the scheduler lock across inspection and removal.
    pub(super) fn take_candidate(&mut self, priority: usize, offset: usize) -> Option<u32> {
        let tid = self.levels[priority].remove(offset)?;
        if self.levels[priority].is_empty() {
            self.bits[priority / 64] &= !(1u64 << (priority % 64));
        }
        self.count -= 1;
        self.occupancy[bucket(tid)] = self.occupancy[bucket(tid)].wrapping_sub(tag(tid));
        Some(tid)
    }

    /// The low word counts members. Their wrapping sum in the high
    /// word identifies a singleton exactly even after a collision.
    #[inline]
    fn absent(&self, tid: u32) -> bool {
        let entry = self.occupancy[bucket(tid)];
        entry as u32 <= 1 && entry != tag(tid)
    }

    /// Remove all copies of a specific TID from the run queue.
    /// Most calls come from waking a thread that is not already queued.
    #[inline(always)]
    pub(super) fn remove(&mut self, tid: u32) {
        if self.count == 0 || tid == 0 || self.absent(tid) {
            return;
        }
        self.remove_matching(tid);
    }

    #[inline(never)]
    fn remove_matching(&mut self, tid: u32) {
        // Only scan non-empty levels (bitmap-guided)
        let remaining = self.bits;
        for word_idx in 0..2 {
            let mut word = remaining[word_idx];
            while word != 0 {
                let bit = word.trailing_zeros() as usize;
                let p = word_idx * 64 + bit;
                word &= word - 1; // clear lowest set bit
                while let Some(pos) = self.levels[p].iter().position(|&t| t == tid) {
                    self.take_candidate(p, pos);
                    if self.absent(tid) {
                        return;
                    }
                }
            }
        }
    }

    /// Remove all members of a terminating subtree in a single pass.
    pub(super) fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        for word_index in 0..2 {
            let mut word = self.bits[word_index];
            while word != 0 {
                let bit = word.trailing_zeros() as usize;
                word &= word - 1;
                let level = &mut self.levels[word_index * 64 + bit];
                let len = level.len();
                level.retain(|&tid| {
                    if keep(tid) {
                        return true;
                    }
                    self.occupancy[bucket(tid)] =
                        self.occupancy[bucket(tid)].wrapping_sub(tag(tid));
                    false
                });
                self.count -= len - level.len();
                if level.is_empty() {
                    self.bits[word_index] &= !(1u64 << bit);
                }
            }
        }
    }

    /// Total number of queued threads across all priority levels. O(1).
    #[inline]
    pub(super) fn total_count(&self) -> usize {
        self.count
    }

    pub(super) fn is_empty(&self) -> bool {
        self.bits[0] == 0 && self.bits[1] == 0
    }

    #[cfg(feature = "kunit")]
    pub(super) fn count_tid(&self, tid: u32) -> usize {
        let mut count = 0usize;
        let remaining = self.bits;
        for word_idx in 0..2 {
            let mut word = remaining[word_idx];
            while word != 0 {
                let bit = word.trailing_zeros() as usize;
                let p = word_idx * 64 + bit;
                word &= word - 1;
                count += self.levels[p]
                    .iter()
                    .filter(|&&queued| queued == tid)
                    .count();
            }
        }
        count
    }
}
