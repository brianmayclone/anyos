// SPDX-License-Identifier: MIT
//! The addresses that one process uses on the card. The driver's user part picks
//! or asks for them, and maps allocations there.
use super::{up, Error, Result, PAGE};
use alloc::{collections::BTreeMap, vec::Vec};

/// Reservations start at such a boundary, so that 64 KiB pages stay possible.
pub const STEP: u64 = 64 * 1024;
/// No program may fill the memory of the kernel with tiny ranges.
pub const RANGES: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// Taken, but the card must not touch it.
    Reserved,
    /// Reads give zero, writes are lost. `protection` as below.
    Zero { protection: u64 },
    /// As `Reserved`, because the program has asked for it. With `protection` the page
    /// tables say so too, as this is for the driver. Without, there may be no tables.
    Nothing { protection: u64 },
    /// From this byte of the allocation on. `protection` comes from the driver's
    /// user part and goes to its kernel part as it is.
    Memory { allocation: u32, offset: u64, write: bool, execute: bool, protection: u64 },
    /// Memory of the computer in one piece that never moves
    Computer { address: u64 },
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
            What::Memory { allocation, offset, write, execute, protection } => {
                What::Memory { allocation, offset: offset + (start - self.start), write, execute, protection }
            }
            What::Computer { address } => What::Computer { address: address + (start - self.start) },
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
        loop {
            let end = at.checked_add(size).filter(|&e| e <= high).ok_or(Error::NoSpace)?;
            // One may begin before `at`, because fixed addresses are not aligned.
            match self.overlapping(at, end).next() {
                None => return Ok(at),
                Some(taken) => at = up(taken.end(), align).ok_or(Error::NoSpace)?,
            }
        }
    }

    pub fn reserve(&mut self, at: u64, size: u64) -> Result<()> {
        let end = self.check(at, size)?;
        if self.overlapping(at, end).next().is_some() {
            return Err(Error::Conflict);
        }
        self.room()?;
        self.ranges.insert(at, Range { start: at, size: end - at, what: What::Reserved });
        Ok(())
    }

    /// Puts `what` over a range that is reserved or mapped without a gap.
    /// Returns what was there, for the page tables and the counts of allocations.
    /// `limit`: the size of the allocation. Beyond it lies memory of others.
    pub fn set(&mut self, at: u64, size: u64, what: What, limit: u64) -> Result<Vec<Range>> {
        let end = self.check(at, size)?;
        if let What::Memory { offset, .. } = what {
            let last = offset.checked_add(end - at).ok_or(Error::Invalid)?;
            if offset % PAGE != 0 || last > up(limit, PAGE).ok_or(Error::Invalid)? {
                return Err(Error::Invalid);
            }
        }
        self.room()?;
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

    /// All of it is taken, and nothing is mapped there.
    pub fn reserved(&self, at: u64, end: u64) -> bool {
        self.covered(at, end) && self.overlapping(at, end).all(|r| r.what == What::Reserved)
    }
    /// All of it is taken.
    pub fn covered(&self, at: u64, end: u64) -> bool {
        let mut next = at;
        for range in self.overlapping(at, end) {
            if range.start > next {
                return false;
            }
            next = range.end();
        }
        next >= end
    }
    /// Some of it is taken.
    pub fn taken(&self, at: u64, end: u64) -> bool {
        at < end && self.overlapping(at, end).next().is_some()
    }
    /// What is between these, cut to it
    pub fn parts(&self, at: u64, end: u64) -> impl Iterator<Item = Range> + '_ {
        self.overlapping(at, end).map(move |r| r.part(r.start.max(at), r.end().min(end)))
    }

    /// The whole empty range around an address, or None if it is taken. Tables
    /// can go only when all they cover is empty, so `Tables::drop_empty` gets this.
    pub fn gap(&self, address: u64) -> Option<(u64, u64)> {
        if address >= self.end || self.at(address).is_some() {
            return None;
        }
        let low = self.ranges.range(..address).next_back().map_or(0, |(_, r)| r.end());
        Some((low, self.ranges.range(address..).next().map_or(self.end, |(&start, _)| start)))
    }

    /// One change adds two ranges at most. Freeing always works.
    fn room(&self) -> Result<()> {
        if self.ranges.len() + 2 > RANGES { Err(Error::NoSpace) } else { Ok(()) }
    }

    fn check(&self, at: u64, size: u64) -> Result<u64> {
        let size = up(size, PAGE).filter(|&s| s != 0).ok_or(Error::Invalid)?;
        let end = at.checked_add(size).ok_or(Error::Invalid)?;
        if at % PAGE != 0 || at == 0 || end > self.end {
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
