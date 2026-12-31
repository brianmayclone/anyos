// SPDX-License-Identifier: MIT
//! The addresses that one process uses on the card. The driver's user part picks
//! or asks for them, and maps allocations there.
use super::{up, Error, Result, PAGE};
use alloc::{collections::BTreeMap, vec::Vec};

/// Reservations start at such a boundary, so that 64 KiB pages stay possible.
pub const STEP: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// Taken, but the card must not touch it.
    Reserved,
    /// Reads give zero, writes are lost.
    Zero,
    /// From this byte of the allocation on.
    Memory { allocation: u32, offset: u64, write: bool, execute: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: u64,
    pub size: u64,
    pub what: What,
}

impl Range {
    fn end(&self) -> u64 {
        self.start + self.size
    }

    /// The part from `start` to `end`, both inside.
    fn part(&self, start: u64, end: u64) -> Self {
        let what = match self.what {
            What::Memory { allocation, offset, write, execute } => {
                What::Memory { allocation, offset: offset + (start - self.start), write, execute }
            }
            other => other,
        };
        Self { start, size: end - start, what }
    }
}

pub struct Space {
    end: u64,
    ranges: BTreeMap<u64, Range>,
}

impl Space {
    /// `bits`: how wide an address is, as the driver says. The first 64 KiB stay
    /// empty, so that an address of zero is always a mistake.
    pub fn new(bits: u32) -> Result<Self> {
        if !(17..=63).contains(&bits) {
            return Err(Error::Invalid);
        }
        Ok(Self { end: 1 << bits, ranges: BTreeMap::new() })
    }

    /// The lowest free place between `low` and `high`. A `high` of 0 means the end.
    pub fn find(&self, size: u64, align: u64, low: u64, high: u64) -> Result<u64> {
        let high = if high == 0 { self.end } else { high };
        if size == 0 || !align.is_power_of_two() || high > self.end {
            return Err(Error::Invalid);
        }
        let size = up(size, PAGE).ok_or(Error::Invalid)?;
        let align = align.max(STEP);
        let mut at = up(low.max(STEP), align).ok_or(Error::NoSpace)?;
        if let Some((_, before)) = self.ranges.range(..=at).next_back() {
            if before.end() > at {
                at = up(before.end(), align).ok_or(Error::NoSpace)?;
            }
        }
        loop {
            let end = at.checked_add(size).filter(|&e| e <= high).ok_or(Error::NoSpace)?;
            match self.ranges.range(at..end).next() {
                None => return Ok(at),
                Some((_, taken)) => at = up(taken.end(), align).ok_or(Error::NoSpace)?,
            }
        }
    }

    pub fn reserve(&mut self, at: u64, size: u64) -> Result<()> {
        let end = self.check(at, size)?;
        if self.overlapping(at, end).next().is_some() {
            return Err(Error::Conflict);
        }
        self.ranges.insert(at, Range { start: at, size: end - at, what: What::Reserved });
        Ok(())
    }

    /// Puts `what` over a range that is reserved or mapped without a gap.
    /// Returns what was there, for the page tables and the counts of allocations.
    pub fn set(&mut self, at: u64, size: u64, what: What) -> Result<Vec<Range>> {
        let end = self.check(at, size)?;
        if let What::Memory { offset, .. } = what {
            if offset % PAGE != 0 || offset.checked_add(end - at).is_none() {
                return Err(Error::Invalid);
            }
        }
        let mut next = at;
        for range in self.overlapping(at, end) {
            if range.start > next {
                return Err(Error::Conflict);
            }
            next = range.end();
        }
        if next < end {
            return Err(Error::Conflict);
        }
        let old = self.cut(at, end);
        self.ranges.insert(at, Range { start: at, size: end - at, what });
        Ok(old)
    }

    /// Gives the range back. Gaps in it are allowed, an empty range is not.
    pub fn free(&mut self, at: u64, size: u64) -> Result<Vec<Range>> {
        let end = self.check(at, size)?;
        let old = self.cut(at, end);
        if old.is_empty() {
            return Err(Error::Conflict);
        }
        Ok(old)
    }

    /// Every place where an allocation is seen, for moving or removing it.
    pub fn uses(&self, wanted: u32) -> impl Iterator<Item = &Range> {
        self.ranges.values().filter(
            move |r| matches!(r.what, What::Memory { allocation, .. } if allocation == wanted),
        )
    }

    pub fn at(&self, address: u64) -> Option<&Range> {
        self.ranges.range(..=address).next_back().map(|(_, r)| r).filter(|r| address < r.end())
    }

    fn check(&self, at: u64, size: u64) -> Result<u64> {
        let size = up(size, PAGE).filter(|&s| s != 0).ok_or(Error::Invalid)?;
        let end = at.checked_add(size).ok_or(Error::Invalid)?;
        if at % PAGE != 0 || at < STEP || end > self.end {
            return Err(Error::Invalid);
        }
        Ok(end)
    }

    fn overlapping(&self, at: u64, end: u64) -> impl Iterator<Item = &Range> {
        let first = self.at(at).map_or(at, |r| r.start);
        self.ranges.range(first..end).map(|(_, r)| r)
    }

    /// Takes the range out and leaves what lies beside it.
    fn cut(&mut self, at: u64, end: u64) -> Vec<Range> {
        let hit: Vec<Range> = self.overlapping(at, end).copied().collect();
        hit.into_iter()
            .map(|range| {
                self.ranges.remove(&range.start);
                if range.start < at {
                    self.ranges.insert(range.start, range.part(range.start, at));
                }
                if range.end() > end {
                    self.ranges.insert(end, range.part(end, range.end()));
                }
                range.part(range.start.max(at), range.end().min(end))
            })
            .collect()
    }
}
