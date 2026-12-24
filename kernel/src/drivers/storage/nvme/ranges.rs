//! Sectors that are on their way.
//!
//! The drive runs commands of several processors at the same time and in any
//! order. Reading sectors while they are written could give a mixture of old
//! and new ones. The file system would write such a mixture back later, so a
//! write has its sectors for itself.

use crate::sync::spinlock::Spinlock;

const MAX: usize = 128;

#[derive(Clone, Copy)]
struct Range {
    start: u64,
    /// Zero marks an unused entry.
    end: u64,
    write: bool,
}

pub(super) struct Ranges(Spinlock<[Range; MAX]>);

pub(super) struct Claim<'a> {
    ranges: &'a Ranges,
    index: usize,
}

impl Ranges {
    pub(super) const fn new() -> Self {
        Self(Spinlock::new([Range { start: 0, end: 0, write: false }; MAX]))
    }

    pub(super) fn try_claim(&self, start: u64, count: u32, write: bool) -> Option<Claim<'_>> {
        let new = Range { start, end: start + u64::from(count.max(1)), write };
        let mut all = self.0.lock();
        let conflict = |r: &Range| (r.write || write) && r.start < new.end && new.start < r.end;
        if all.iter().any(conflict) {
            return None;
        }
        let index = all.iter().position(|r| r.end == 0)?;
        all[index] = new;
        Some(Claim { ranges: self, index })
    }

    pub(super) fn claim(&self, start: u64, count: u32, write: bool) -> Claim<'_> {
        let mut attempts = 0;
        loop {
            if let Some(claim) = self.try_claim(start, count, write) {
                return claim;
            }
            super::pause(&mut attempts);
        }
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.ranges.0.lock()[self.index].end = 0;
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_ranges(ctx: &mut crate::kunit::TestContext) {
    let ranges = Ranges::new();
    let read = ranges.try_claim(100, 8, false);
    ctx.expect_true(read.is_some(), "first read");
    let second = ranges.try_claim(104, 8, false);
    ctx.expect_true(second.is_some(), "reads may overlap");
    ctx.expect_true(ranges.try_claim(107, 1, true).is_none(), "a write waits for both");
    drop(read);
    ctx.expect_true(ranges.try_claim(111, 4, true).is_none(), "and for the second");
    drop(second);
    let write = ranges.try_claim(100, 8, true);
    ctx.expect_true(write.is_some(), "then it runs");
    ctx.expect_true(ranges.try_claim(107, 1, false).is_none(), "no read of its last sector");
    ctx.expect_true(ranges.try_claim(108, 1, false).is_some(), "the next one is free");
    ctx.expect_true(ranges.try_claim(99, 1, true).is_some(), "the one before too");
    drop(write);
    let all: alloc::vec::Vec<_> = (0..MAX as u64).map_while(|i| ranges.try_claim(i, 1, true)).collect();
    ctx.expect_eq(all.len(), MAX, "every entry is usable again");
    ctx.expect_true(ranges.try_claim(900, 1, false).is_none(), "a full table makes wait");
}
