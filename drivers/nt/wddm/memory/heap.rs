// SPDX-License-Identifier: MIT
//! Which parts of a memory segment of the card are free.
use super::{up, Error, Result, PAGE};
use alloc::collections::BTreeMap;

pub struct Heap {
    size: u64,
    /// Start and length. Neighbours are always joined.
    free: BTreeMap<u64, u64>,
}

impl Heap {
    pub fn new(size: u64) -> Self {
        let size = size & !(PAGE - 1);
        let mut free = BTreeMap::new();
        if size != 0 {
            free.insert(0, size);
        }
        Self { size, free }
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn available(&self) -> u64 {
        self.free.values().sum()
    }

    /// The smallest gap that fits, so that large ones stay whole.
    pub fn take(&mut self, size: u64, align: u64) -> Result<u64> {
        if size == 0 || !align.is_power_of_two() {
            return Err(Error::Invalid);
        }
        let size = up(size, PAGE).ok_or(Error::Invalid)?;
        let align = align.max(PAGE);
        let (_, at) = self
            .free
            .iter()
            .filter_map(|(&start, &len)| {
                let at = up(start, align)?;
                (at.checked_add(size)? <= start + len).then_some((len, at))
            })
            .min()
            .ok_or(Error::NoSpace)?;
        self.claim(at, size)?;
        Ok(at)
    }

    /// Takes exactly this range, such as the picture of the firmware or memory
    /// that the driver reports as faulty.
    pub fn claim(&mut self, at: u64, size: u64) -> Result<()> {
        let end = self.range(at, size)?;
        let (&start, &len) = self.free.range(..=at).next_back().ok_or(Error::Conflict)?;
        if start + len < end {
            return Err(Error::Conflict);
        }
        self.free.remove(&start);
        if start < at {
            self.free.insert(start, at - start);
        }
        if end < start + len {
            self.free.insert(end, start + len - end);
        }
        Ok(())
    }

    /// Fails and changes nothing if a part of the range is free already.
    pub fn give(&mut self, at: u64, size: u64) -> Result<()> {
        let mut end = self.range(at, size)?;
        let mut start = at;
        if let Some((&before, &len)) = self.free.range(..end).next_back() {
            if before + len > at {
                return Err(Error::Conflict);
            }
            if before + len == at {
                start = before;
            }
        }
        if let Some(len) = self.free.remove(&end) {
            end += len;
        }
        self.free.insert(start, end - start);
        Ok(())
    }

    fn range(&self, at: u64, size: u64) -> Result<u64> {
        let size = up(size, PAGE).filter(|&s| s != 0).ok_or(Error::Invalid)?;
        let end = at.checked_add(size).ok_or(Error::Invalid)?;
        if at % PAGE != 0 || end > self.size {
            return Err(Error::Invalid);
        }
        Ok(end)
    }
}
