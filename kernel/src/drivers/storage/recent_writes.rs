//! Which sectors of a disk changed since a read began.
//!
//! A read that ran next to a write must not enter the cache with old bytes.
//! Only an overlap matters: while an archive is unpacked something is always
//! being written, and dropping every read then disables read-ahead.

use crate::sync::spinlock::Spinlock;

/// Writes that fit between the start of a read and its last check.
const KEPT: usize = 128;

pub(super) struct RecentWrites {
    generation: u64,
    ranges: [(u32, u64); KEPT],
}

impl RecentWrites {
    pub(super) const fn new() -> Self {
        Self { generation: 0, ranges: [(0, 0); KEPT] }
    }

    fn add(&mut self, lba: u32, count: u64) {
        self.generation += 1;
        self.ranges[self.generation as usize % KEPT] = (lba, lba as u64 + count);
    }

    /// Unknown, because too many writes followed, counts as changed.
    fn changed(&self, since: u64, lba: u32, count: u32) -> bool {
        let newer = self.generation.wrapping_sub(since);
        if newer > KEPT as u64 {
            return true;
        }
        let end = lba as u64 + count as u64;
        (0..newer).any(|n| {
            let (from, to) = self.ranges[(self.generation - n) as usize % KEPT];
            (from as u64) < end && (lba as u64) < to
        })
    }
}

static DISKS: [Spinlock<RecentWrites>; super::MAX_DISKS] =
    [const { Spinlock::new(RecentWrites::new()) }; super::MAX_DISKS];

pub(crate) fn note_disk_write(disk: u8, lba: u32, count: u64) {
    if let Some(d) = DISKS.get(disk as usize) {
        d.lock().add(lba, count);
    }
}

pub(crate) fn disk_write_generation(disk: u8) -> u64 {
    DISKS.get(disk as usize).map_or(0, |d| d.lock().generation)
}

pub(crate) fn changed_since(disk: u8, since: u64, lba: u32, count: u32) -> bool {
    DISKS.get(disk as usize).is_some_and(|d| d.lock().changed(since, lba, count))
}

#[cfg(feature = "kunit")]
pub(crate) fn test_recent_writes(ctx: &mut crate::kunit::TestContext) {
    let mut w = RecentWrites::new();
    let start = w.generation;
    w.add(100, 8);
    ctx.expect_true(!w.changed(start, 108, 8) && !w.changed(start, 92, 8), "neighbours are unchanged");
    ctx.expect_true(w.changed(start, 107, 1) && w.changed(start, 0, 101), "an overlap is a change");
    ctx.expect_true(!w.changed(w.generation, 100, 8), "older writes do not count");
    w.add(u32::MAX, 1);
    ctx.expect_true(w.changed(start, u32::MAX, 1), "last sector");
    for _ in 0..KEPT - 2 {
        w.add(5000, 1);
    }
    ctx.expect_true(w.changed(start, 100, 1) && !w.changed(start, 200, 1), "full list is still exact");
    w.add(5000, 1);
    ctx.expect_true(w.changed(start, 200, 1), "a forgotten write counts as a change");
}
