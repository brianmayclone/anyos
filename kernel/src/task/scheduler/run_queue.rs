//! Bitmap-indexed multi-level FIFO priority queue for O(1) thread selection.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use core::sync::atomic::{AtomicU32, Ordering};

use super::NUM_PRIORITIES;

// Mix consecutive blocks of 1024 TIDs to avoid aliasing strided workers.
// A fixed table keeps the
// membership check allocation-free even when all runnable threads wake at
// once. Each bucket can hold at most 2^22 distinct nonzero u32 TIDs.
const TID_BUCKETS: usize = 1024;

// Ordinary user priorities around the default (100), excluding idle,
// time-critical and boosted classes. These occupy the upper bitmap word.
const NORMAL_MIN: usize = 98;
const NORMAL_MAX: usize = 102;
const FAIR_INTERVAL: usize = 16;
// One reserved turn each for 98..=101, and one for everything below.
const FAIR_CLASSES: usize = NORMAL_MAX - NORMAL_MIN + 1;
// Threads above the normal band come first. But two of them can hand the CPU
// to each other forever while they wait for a lock of an ordinary thread that
// is queued behind them. After this many turns without a break it runs once.
const URGENT_TURNS: u8 = 64;
// The levels of the upper bitmap word up to NORMAL_MAX
const ORDINARY_HIGH: u64 = (1 << (NORMAL_MAX + 1 - 64)) - 1;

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
    /// Where others read `count` without the scheduler lock
    published: Option<&'static AtomicU32>,
    // Signed debt in dispatches. A negative value represents spare turns
    // earned by serving peers after the last reservation was paid off.
    wake_budget_delay: [i8; NUM_PRIORITIES],
    // Count only ordinary dispatches so unrelated work cannot consume a turn.
    turn: u8,
    /// Dispatches above the normal band in a row while ordinary work waited
    urgent: u8,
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
            published: None,
            wake_budget_delay: [0; NUM_PRIORITIES],
            turn: 0,
            urgent: 0,
            local_only: false,
            occupancy: alloc::vec![0; TID_BUCKETS],
        }
    }

    pub(super) fn publish(&mut self, to: &'static AtomicU32) {
        self.published = Some(to);
        self.set_count(self.count);
    }

    #[inline]
    fn set_count(&mut self, count: usize) {
        self.count = count;
        if let Some(to) = self.published {
            to.store(count as u32, Ordering::Release);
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
        self.set_count(self.count + 1);
        self.occupancy[bucket(tid)] = self.occupancy[bucket(tid)].wrapping_add(tag(tid));
    }

    /// Under contention let one short display wake pass equal-priority
    /// peers. Deep queues have a longer FIFO wait, so reduce the delay
    /// there. Return true only if this wake actually advanced in the queue.
    pub(super) fn enqueue_wake(&mut self, tid: u32, priority: u8, interactive: bool) -> bool {
        let p = priority as usize;
        if interactive && tid != 0 && p > 0 && p < NUM_PRIORITIES {
            let delay = self.wake_budget_delay[p].max(0) as usize;
            let peers = self.levels[p].len();
            // On a deep queue a burst may use two spare dispatches.
            // Charging three still places the next arrival behind the
            // first, even at full credit. Shallow queues never use credit.
            if peers > delay && (delay == 0 || (peers >= 4 && delay <= 3)) {
                self.remove(tid);
                self.local_only = false;
                self.levels[p].insert(delay, tid);
                self.bits[p / 64] |= 1u64 << (p % 64);
                self.set_count(self.count + 1);
                self.occupancy[bucket(tid)] = self.occupancy[bucket(tid)].wrapping_add(tag(tid));
                self.wake_budget_delay[p] = if peers >= 4 {
                    self.wake_budget_delay[p] + 3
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

    pub(super) fn record_dispatch(&mut self, priority: usize) {
        // A reserved turn below the normal band must end as well, or
        // background work would keep it.
        if (1..=NORMAL_MAX).contains(&priority) {
            self.turn = self.turn.wrapping_add(1);
        }
        // Without a candidate at the end of the row, start a new one.
        self.urgent = if priority > NORMAL_MAX && self.ordinary() != [0; 2] && self.urgent < URGENT_TURNS {
            self.urgent + 1
        } else {
            0
        };
        // A dispatch at a different priority cannot repay a skipped peer.
        let delay = &mut self.wake_budget_delay[priority];
        *delay = (*delay - 1).max(-2);
    }

    /// The levels up to the normal band, without the idle threads
    fn ordinary(&self) -> [u64; 2] {
        [self.bits[0] & !1, self.bits[1] & ORDINARY_HIGH]
    }

    /// Inspect the queued TIDs, preserving FIFO within a level. A skipped
    /// entry stays in its original position until its context is safe to use.
    pub(super) fn find_candidate<T>(
        &self,
        mut inspect: impl FnMut(u32) -> Option<T>,
    ) -> Option<(usize, usize, T)> {
        if self.urgent >= URGENT_TURNS {
            if let Some(found) = self.find_in(self.ordinary(), &mut inspect) {
                return Some(found);
            }
        }
        self.find_in(self.bits, &mut inspect)
    }

    fn find_in<T>(
        &self,
        bits: [u64; 2],
        inspect: &mut impl FnMut(u32) -> Option<T>,
    ) -> Option<(usize, usize, T)> {
        let reserved_turn = self.turn as usize % FAIR_INTERVAL == FAIR_INTERVAL - 1;
        let class = (self.turn as usize / FAIR_INTERVAL) % FAIR_CLASSES;
        // Background work can hold a resource that normal threads poll for.
        // If those keep this CPU busy, nobody would ever release it. The
        // time-critical classes above the normal band still come first.
        if reserved_turn && class == FAIR_CLASSES - 1 && bits[1] >> (NORMAL_MAX + 1 - 64) == 0 {
            for priority in (1..NORMAL_MIN).rev() {
                if bits[priority / 64] & (1u64 << (priority % 64)) == 0 {
                    continue;
                }
                for (offset, &tid) in self.levels[priority].iter().enumerate() {
                    if let Some(candidate) = inspect(tid) {
                        return Some((priority, offset, candidate));
                    }
                }
            }
        }
        for word_index in (0..2).rev() {
            let mut word = bits[word_index];
            // On a continuously busy CPU, a pair of above-normal workers
            // can otherwise alternate forever while depending on a pinned
            // normal-priority worker. Reserve one in 16 dispatches, rotating
            // through 98..=101 and the background classes. Keep priorities above 102 strictly ordered.
            let mut reserved = 0;
            if word_index == 1 && reserved_turn && class < FAIR_CLASSES - 1 {
                let bit = NORMAL_MIN - 64 + class;
                reserved = word & (1u64 << bit);
            }
            while word != 0 {
                let bit = if reserved != 0 && word >> (NORMAL_MAX + 1 - 64) == 0 {
                    let bit = reserved.trailing_zeros() as usize;
                    reserved = 0;
                    bit
                } else {
                    63 - word.leading_zeros() as usize
                };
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
        self.set_count(self.count - 1);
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
                let gone = len - level.len();
                if level.is_empty() {
                    self.bits[word_index] &= !(1u64 << bit);
                }
                self.set_count(self.count - gone);
            }
        }
    }

    /// Total number of queued threads across all priority levels. O(1).
    #[inline]
    pub(super) fn total_count(&self) -> usize {
        self.count
    }

    pub(super) fn contains(&self, tid: u32) -> bool {
        self.count != 0 && !self.absent(tid) && self.levels.iter().any(|l| l.contains(&tid))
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
