// SPDX-License-Identifier: MIT
//! The page tables of one address space, as a tree of tables that the driver
//! fills. Only the driver knows how an entry looks, so this says which entries of
//! which table change (DXGK_OPERATION_UPDATE_PAGE_TABLE), lowest tables first.
use super::{Error, Result, PAGE};
use alloc::{collections::BTreeMap, vec::Vec};

/// DXGK_PAGE_TABLE_LEVEL_DESC, the leaf level first.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub index_bits: u32,
    pub bytes: u64,
}

/// Where a table lies. What it means is up to the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub segment: u32,
    pub offset: u64,
}

/// Entries `first` and the `count - 1` after it of one table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update {
    pub level: usize,
    pub table: Place,
    /// The first address that the table covers.
    pub base: u64,
    pub first: u32,
    pub count: u32,
    /// The table below, for one entry of a higher level. None on the leaf level,
    /// where the caller knows the memory, and for entries that become invalid.
    pub below: Option<Place>,
}

/// The most leaf tables for one call, 128 GiB with the usual 512 entries. More
/// has to come in parts, so that no program keeps the kernel busy.
pub const AT_ONCE: u64 = 65_536;

pub struct Tables {
    levels: Vec<Level>,
    /// Level and first address. The root is the only one of the last level.
    tables: BTreeMap<(usize, u64), Place>,
    /// Bytes of all but the root
    taken: u64,
}

impl Tables {
    pub fn new(levels: &[Level], bits: u32, root: Place) -> Result<Self> {
        let sum = levels.iter().try_fold(0u32, |sum, l| {
            (1..=20).contains(&l.index_bits).then_some(())?;
            (l.bytes != 0 && l.bytes % PAGE == 0).then_some(sum + l.index_bits)
        });
        if levels.len() < 2 || bits > 63 || sum != bits.checked_sub(12) {
            return Err(Error::Invalid);
        }
        let mut tables = BTreeMap::new();
        tables.insert((levels.len() - 1, 0), root);
        Ok(Self { levels: levels.to_vec(), tables, taken: 0 })
    }

    pub fn root(&self) -> Place {
        self.tables[&(self.levels.len() - 1, 0)]
    }

    /// How many bytes one entry of this level covers.
    pub(super) fn entry(&self, level: usize) -> u64 {
        self.levels[..level].iter().fold(PAGE, |size, l| size << l.index_bits)
    }

    /// How many entries a table of this level has.
    pub(super) fn entries(&self, level: usize) -> u32 {
        1 << self.levels[level].index_bits
    }

    pub(super) fn top(&self) -> usize {
        self.levels.len() - 1
    }

    fn table(&self, level: usize) -> u64 {
        self.entry(level) << self.levels[level].index_bits
    }

    fn missing(&self, level: usize, at: u64, end: u64) -> impl Iterator<Item = u64> + '_ {
        let size = self.table(level);
        (at & !(size - 1)..end).step_by(size as usize).filter(move |&b| !self.tables.contains_key(&(level, b)))
    }

    /// Makes the tables for a range and points to them. `make` gets memory of the
    /// size of that level. If it fails, everything it gave comes back for `undo`,
    /// and nothing has changed. The new tables have to be emptied first.
    pub fn cover(
        &mut self,
        at: u64,
        end: u64,
        mut make: impl FnMut(u64) -> Result<Place>,
        mut undo: impl FnMut(Place, u64),
    ) -> Result<Vec<Update>> {
        self.check(at, end)?;
        self.bounded(at, end)?;
        let top = self.levels.len() - 1;
        let mut new = Vec::new();
        for level in 0..top {
            for base in self.missing(level, at, end) {
                match make(self.levels[level].bytes) {
                    Ok(place) => new.push((level, base, place)),
                    Err(error) => {
                        for (level, _, place) in new {
                            undo(place, self.levels[level].bytes);
                        }
                        return Err(error);
                    }
                }
            }
        }
        for &(level, base, place) in &new {
            self.tables.insert((level, base), place);
            self.taken += self.levels[level].bytes;
        }
        Ok(new
            .into_iter()
            .map(|(level, base, below)| self.pointer(level + 1, base, Some(below)))
            .collect())
    }

    /// What points to every table below the root, for a card that has lost them all.
    pub fn again(&self) -> Vec<Update> {
        let below = self.tables.iter().filter(|((level, _), _)| *level != self.top());
        below.map(|(&(level, base), &place)| self.pointer(level + 1, base, Some(place))).collect()
    }

    /// The entries of the leaf tables for a range that has tables.
    pub fn leaves(&self, at: u64, end: u64) -> Result<Vec<Update>> {
        self.check(at, end)?;
        self.bounded(at, end)?;
        let size = self.table(0);
        let mut updates = Vec::new();
        let mut at = at;
        while at < end {
            let base = at & !(size - 1);
            let table = *self.tables.get(&(0, base)).ok_or(Error::Conflict)?;
            let stop = end.min(base + size);
            updates.push(Update {
                level: 0,
                table,
                base,
                first: ((at - base) / PAGE) as u32,
                count: ((stop - at) / PAGE) as u32,
                below: None,
            });
            at = stop;
        }
        Ok(updates)
    }

    /// Takes out the tables that lie wholly in a range that is empty now. The
    /// caller makes the entries invalid and lets the card forget them before it
    /// uses the memory for anything else.
    pub fn drop_empty(&mut self, at: u64, end: u64) -> Result<(Vec<Update>, Vec<(Place, u64)>)> {
        self.check(at, end)?;
        let (mut updates, mut gone) = (Vec::new(), Vec::new());
        for level in (0..self.levels.len() - 1).rev() {
            let size = self.table(level);
            let bases: Vec<u64> = self
                .tables
                .range((level, at)..(level, end))
                .map(|(&(_, base), _)| base)
                .filter(|base| base + size <= end)
                .collect();
            for base in bases {
                let place = self.tables.remove(&(level, base)).ok_or(Error::Conflict)?;
                self.taken -= self.levels[level].bytes;
                gone.push((place, self.levels[level].bytes));
                // A table above that goes as well needs no change.
                if self.tables.contains_key(&(level + 1, base & !(self.table(level + 1) - 1))) {
                    updates.push(self.pointer(level + 1, base, None));
                }
            }
        }
        Ok((updates, gone))
    }

    /// Everything but the root, when the process ends.
    pub fn all(&self) -> impl Iterator<Item = (Place, u64)> + '_ {
        let top = self.levels.len() - 1;
        self.tables.iter().filter(move |((l, _), _)| *l != top).map(|((l, _), p)| (*p, self.levels[*l].bytes))
    }

    pub fn taken(&self) -> u64 {
        self.taken
    }

    fn pointer(&self, level: usize, address: u64, below: Option<Place>) -> Update {
        let base = address & !(self.table(level) - 1);
        let first = ((address - base) / self.entry(level)) as u32;
        Update { level, table: self.tables[&(level, base)], base, first, count: 1, below }
    }

    fn bounded(&self, at: u64, end: u64) -> Result<()> {
        if (end - at) / self.table(0) >= AT_ONCE { Err(Error::Invalid) } else { Ok(()) }
    }

    fn check(&self, at: u64, end: u64) -> Result<()> {
        let all = self.table(self.levels.len() - 1);
        if at % PAGE != 0 || end % PAGE != 0 || at >= end || end > all {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}
