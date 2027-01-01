// SPDX-License-Identifier: MIT
//! From the steps of `residency` to the operations that a driver writes into a
//! paging buffer.
//!
//! The card copies through addresses, so the system has an address space of its
//! own with two windows. A copy points one at the card and one at the memory of
//! the computer. As there is one queue for all of this, two windows are enough.
use super::{
    abi::{Entry, Physical},
    residency::Step,
    space::{Range, What},
    tables::{Level, Place, Tables, Update},
    Error, Result, PAGE,
};
use alloc::vec::Vec;

/// The longest window
const LONGEST: u64 = 1 << 30;

/// New entries for one table, so that much memory needs no long list
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entries {
    Same(Entry),
    /// One page after the other from here
    Rising(Entry),
    Each(Vec<Entry>),
}

impl Entries {
    pub fn get(&self, i: u32) -> Option<Entry> {
        match self {
            Self::Same(entry) => Some(*entry),
            Self::Rising(first) => Some(Entry { address: first.address + u64::from(i), ..*first }),
            Self::Each(list) => list.get(i as usize).copied(),
        }
    }
}

/// `space` is None for the one of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    /// `address`: what the first of these entries stands for. `of`: the allocation
    /// that they show, and from which byte on.
    Update {
        space: Option<u32>, level: usize, table: Physical, address: u64, first: u32, count: u32,
        entries: Entries, of: Option<(u32, u64)>, protection: u64,
    },
    Flush { space: Option<u32>, start: u64, end: u64 },
    Copy { allocation: u32, offset: u64, bytes: u64, source: u64, target: u64, to_card: bool },
    Clear { allocation: u32, offset: u64, bytes: u64, target: u64 },
    Attach { allocation: u32, at: Place, bytes: u64 },
    Detach { allocation: u32, at: Place, bytes: u64 },
    /// The driver writes what its own memory starts with. `address`: where the
    /// system sees it.
    Init { allocation: u32, at: Place, address: u64 },
    /// The driver hears where memory is now that the card uses without page tables, or
    /// that it goes away.
    Residency { allocation: u32, at: Option<Place> },
    /// Like `Init`, with data of the driver at `private`, which it keeps meanwhile
    Context { address: u64, bytes: u64, private: u64, private_bytes: u32 },
}

/// What the kernel knows about allocations and programs
pub trait Book {
    fn bytes(&self, allocation: u32) -> Option<u64>;
    /// Address of a page of the computer that belongs to it
    fn page(&self, allocation: u32, index: u64) -> Option<u64>;
    /// Every range where a program sees it, with the number of its space
    fn uses(&self, allocation: u32) -> Vec<(u32, Range)>;
    fn leaves(&self, space: Option<u32>, at: u64, end: u64) -> Result<Vec<Update>>;
    /// A segment that only shows memory of the computer. Page tables then name these
    /// pages directly and not their place in the segment.
    fn aperture(&self, segment: u32) -> bool;
    /// Parts of the card use it without page tables, so it also has to be in the
    /// aperture itself, such as a picture for an output.
    fn physical(&self, allocation: u32) -> bool;
    /// The driver wants to hear where it is, and nobody else tells it.
    fn told(&self, _allocation: u32) -> bool {
        false
    }
    /// Where a page table lies, as the driver counts
    fn table(&self, place: Place) -> Option<Physical>;
}

pub struct Pager {
    tables: Tables,
    /// Of the first window. The second one follows it directly.
    start: u64,
    window: u64,
    buffers: u64,
}

impl Pager {
    /// `start`: a free address, see `room`. `window`: how much goes in one copy. Before anything else, the root has to be
    /// emptied with `empty`, and what comes back here goes through `pointers`.
    /// `buffers`: room behind the windows for the paging buffers and more, see `buffer`.
    pub fn new(
        levels: &[Level], bits: u32, root: Place, start: u64, (window, buffers): (u64, u64),
        make: impl FnMut(u64) -> Result<Place>, undo: impl FnMut(Place, u64),
    ) -> Result<(Self, Vec<Update>)> {
        if window == 0 || window % PAGE != 0 || window > LONGEST || buffers % PAGE != 0 || buffers > LONGEST {
            return Err(Error::Invalid);
        }
        let mut tables = Tables::new(levels, bits, root)?;
        let made = tables.cover(start, start + Self::room(window, buffers), make, undo)?;
        Ok((Self { tables, start, window, buffers }, made))
    }
    /// How many addresses it needs in one piece, with the same numbers as for `new`
    pub fn room(window: u64, buffers: u64) -> u64 {
        2 * window + buffers
    }
    pub fn windows(&self) -> (u64, u64) {
        (self.start, self.start + Self::room(self.window, self.buffers))
    }
    /// They belong to the windows, and to nothing of the driver.
    pub fn touches(&self, at: u64, end: u64) -> bool {
        let (start, stop) = self.windows();
        at < stop && start < end
    }

    /// Lets the system see a whole allocation, which both windows have to hold.
    pub fn show(&self, book: &impl Book, allocation: u32, place: Place) -> Result<(u64, Vec<Operation>)> {
        let bytes = size(book, allocation)?;
        if bytes > 2 * self.window {
            return Err(Error::NoSpace);
        }
        let mut list = Vec::new();
        self.point(&mut list, book, (allocation, 0), self.start, bytes, |i, count| {
            shown(book, allocation, place, i, count, (true, false))
        })?;
        list.push(Operation::Flush { space: None, start: self.start, end: self.start + bytes });
        Ok((self.start, list))
    }

    /// The driver writes addresses of the paging buffer into it, so the card has to
    /// see it. Returns where, and the changes. `memory` is in one piece. `after`: so many
    /// bytes behind the windows, for something else that the system always has to see.
    pub fn buffer(&self, after: u64, memory: Physical, bytes: u64, book: &impl Book) -> Result<(u64, Vec<Operation>)> {
        if after.checked_add(bytes).map_or(true, |end| end > self.buffers) {
            return Err(Error::Invalid);
        }
        let at = self.start + 2 * self.window + after;
        let first = Entry::page(memory, true, false).ok_or(Error::Invalid)?;
        let mut list = Vec::new();
        for update in self.tables.leaves(at, at + bytes)? {
            let index = (update.base + u64::from(update.first) * PAGE - at) / PAGE;
            let entries = Entries::Rising(ahead(first, index));
            list.push(change(book, None, &update, at + index * PAGE, entries, None, 0)?);
        }
        Ok((at, list))
    }

    /// Memory for the tables, to give back when the card stops
    pub fn tables(&self) -> &Tables {
        &self.tables
    }
    /// For more addresses of the system. The windows stay.
    pub fn tables_mut(&mut self) -> &mut Tables {
        &mut self.tables
    }

    /// All operations for these steps. `Gone` needs none. After an error nothing
    /// may run, but `Memory` has moved the allocation already: the caller gives
    /// all steps to `Memory::forget`, as after a reset. To keep the books together,
    /// it also takes `Space::set` back when `Tables::cover` fails.
    pub fn operations(&self, steps: &[Step], book: &impl Book) -> Result<Vec<Operation>> {
        let mut list = Vec::new();
        for step in steps {
            match *step {
                Step::Hide { allocation } => {
                    for (space, range) in book.uses(allocation) {
                        view(&mut list, book, Some(space), &range, None)?;
                    }
                    if book.told(allocation) {
                        list.push(Operation::Residency { allocation, at: None });
                    }
                }
                Step::Show { allocation, at } => {
                    for (space, range) in book.uses(allocation) {
                        view(&mut list, book, Some(space), &range, Some(at))?;
                    }
                }
                Step::Save { allocation, from } => self.copy(&mut list, book, allocation, from, Some(false))?,
                Step::Load { allocation, to } => self.copy(&mut list, book, allocation, to, Some(true))?,
                Step::Clear { allocation, to } => self.copy(&mut list, book, allocation, to, None)?,
                Step::Attach { allocation, .. } | Step::Detach { allocation, .. } if !book.physical(allocation) => {}
                Step::Attach { allocation, to } => {
                    list.push(Operation::Attach { allocation, at: to, bytes: size(book, allocation)? });
                }
                Step::Detach { allocation, from } => {
                    list.push(Operation::Detach { allocation, at: from, bytes: size(book, allocation)? });
                }
                Step::Gone { .. } => {}
            }
            // After its content is there
            if let Step::Load { allocation, to } | Step::Clear { allocation, to } | Step::Attach { allocation, to } = *step {
                if book.told(allocation) {
                    list.push(Operation::Residency { allocation, at: Some(to) });
                }
            }
        }
        Ok(list)
    }

    /// `to_card`: None clears it.
    fn copy(
        &self, list: &mut Vec<Operation>, book: &impl Book, allocation: u32, place: Place, to_card: Option<bool>,
    ) -> Result<()> {
        let all = size(book, allocation)?;
        let (card, computer) = (self.start, self.start + self.window);
        let mut offset = 0;
        while offset < all {
            let bytes = self.window.min(all - offset);
            let at = Place { offset: place.offset + offset, ..place };
            let first = Entry::page(Physical::card(at).ok_or(Error::Invalid)?, true, false).ok_or(Error::Invalid)?;
            self.point(list, book, (allocation, offset), card, bytes, |i, _| Some(Entries::Rising(ahead(first, i))))?;
            let mut end = card + bytes;
            if to_card.is_some() {
                let page = |i| Entry::page(Physical::computer(book.page(allocation, offset / PAGE + i)?), true, false);
                self.point(list, book, (allocation, offset), computer, bytes, |i, count| {
                    Some(Entries::Each((i..i + count).map(page).collect::<Option<Vec<_>>>()?))
                })?;
                end = computer + bytes;
            }
            list.push(Operation::Flush { space: None, start: card, end });
            list.push(match to_card {
                None => Operation::Clear { allocation, offset, bytes, target: card },
                Some(true) => Operation::Copy { allocation, offset, bytes, source: computer, target: card, to_card: true },
                Some(false) => Operation::Copy { allocation, offset, bytes, source: card, target: computer, to_card: false },
            });
            offset += bytes;
        }
        Ok(())
    }

    /// Lets a window show something. `entries` gets the first page and the number.
    fn point(
        &self, list: &mut Vec<Operation>, book: &impl Book, of: (u32, u64), at: u64, bytes: u64,
        entries: impl Fn(u64, u64) -> Option<Entries>,
    ) -> Result<()> {
        for update in self.tables.leaves(at, at + bytes)? {
            let index = (update.base + u64::from(update.first) * PAGE - at) / PAGE;
            let entries = entries(index, update.count.into()).ok_or(Error::Invalid)?;
            let of = Some((of.0, of.1 + index * PAGE));
            list.push(change(book, None, &update, at + index * PAGE, entries, of, 0)?);
        }
        Ok(())
    }
}

/// Empties the root of a new space, before the card gets to know it. Its memory
/// may hold anything, and the card would follow it.
pub fn empty(tables: &Tables, space: Option<u32>, book: &impl Book) -> Result<Operation> {
    let (level, table) = (tables.top(), tables.root());
    let all = Update { level, table, base: 0, first: 0, count: tables.entries(level), below: None };
    change(book, space, &all, 0, Entries::Same(Entry::INVALID), None, 0)
}

/// The operations for tables that `tables` made or took away. New ones are
/// all emptied first, because the lowest pointers come first and lie in new tables.
/// After taking some away the card forgets the old pointers. Only when that has
/// run may the memory of these tables serve anything else.
pub fn pointers(
    tables: &Tables, updates: &[Update], space: Option<u32>, book: &impl Book,
) -> Result<Vec<Operation>> {
    let (mut list, mut points) = (Vec::new(), Vec::new());
    let mut gone: Option<(u64, u64)> = None;
    for update in updates {
        let mut entry = Entry::INVALID;
        let start = update.base + u64::from(update.first) * tables.entry(update.level);
        if update.below.is_none() {
            let end = start + u64::from(update.count) * tables.entry(update.level);
            gone = Some(gone.map_or((start, end), |(a, b)| (a.min(start), b.max(end))));
        }
        if let (Some(table), Some(level)) = (update.below, update.level.checked_sub(1)) {
            let new = Update { level, table, base: start, first: 0, count: tables.entries(level), below: None };
            list.push(change(book, space, &new, start, Entries::Same(Entry::INVALID), None, 0)?);
            entry = book.table(table).and_then(Entry::table).ok_or(Error::Invalid)?;
        }
        points.push(change(book, space, update, start, Entries::Same(entry), None, 0)?);
    }
    list.append(&mut points);
    if let Some((start, end)) = gone {
        list.push(Operation::Flush { space, start, end });
    }
    Ok(list)
}

/// Makes one range of a program show memory at `place`, or nothing. Also for a
/// new mapping of an allocation, with the place where it is at that time.
pub fn view(
    list: &mut Vec<Operation>, book: &impl Book, space: Option<u32>, range: &Range, place: Option<Place>,
) -> Result<()> {
    let end = range.start + range.size;
    let mut mapped = None;
    let first = match (range.what, place) {
        (What::Zero { .. }, _) => Entries::Same(Entry::EMPTY),
        (What::Computer { address }, _) => {
            Entries::Rising(Entry::page(Physical::computer(address), true, false).ok_or(Error::Invalid)?)
        }
        (What::Memory { offset, write, execute, .. }, Some(place)) => {
            mapped = Some((place, offset / PAGE, (write, execute)));
            Entries::Same(Entry::INVALID)
        }
        _ => Entries::Same(Entry::INVALID),
    };
    for update in book.leaves(space, range.start, end)? {
        let index = (update.base + u64::from(update.first) * PAGE - range.start) / PAGE;
        let entries = match (&first, mapped, range.what) {
            (_, Some((place, first, rights)), What::Memory { allocation, .. }) => {
                shown(book, allocation, place, first + index, update.count.into(), rights).ok_or(Error::Invalid)?
            }
            (Entries::Rising(first), ..) => Entries::Rising(ahead(*first, index)),
            (other, ..) => other.clone(),
        };
        let (of, protection) = match range.what {
            What::Memory { allocation, offset, protection, .. } => (Some((allocation, offset + index * PAGE)), protection),
            What::Zero { protection } | What::Nothing { protection } => (None, protection),
            _ => (None, 0),
        };
        list.push(change(book, space, &update, range.start + index * PAGE, entries, of, protection)?);
    }
    list.push(Operation::Flush { space, start: range.start, end });
    Ok(())
}

fn change(
    book: &impl Book, space: Option<u32>, update: &Update, address: u64, entries: Entries, of: Option<(u32, u64)>,
    protection: u64,
) -> Result<Operation> {
    let table = book.table(update.table).ok_or(Error::Invalid)?;
    let Update { level, first, count, .. } = *update;
    Ok(Operation::Update { space, level, table, address, first, count, entries, of, protection })
}

/// Entries for some pages of an allocation that lies at `place`. `rights`: to write
/// and to execute
fn shown(
    book: &impl Book, allocation: u32, place: Place, first: u64, count: u64, (write, execute): (bool, bool),
) -> Option<Entries> {
    if book.aperture(place.segment) {
        let page = |i| Entry::page(Physical::computer(book.page(allocation, i)?), write, execute);
        return Some(Entries::Each((first..first + count).map(page).collect::<Option<Vec<_>>>()?));
    }
    let at = Place { offset: place.offset.checked_add(first.checked_mul(PAGE)?)?, ..place };
    Some(Entries::Rising(Entry::page(Physical::card(at)?, write, execute)?))
}

fn ahead(first: Entry, pages: u64) -> Entry {
    Entry { address: first.address + pages, ..first }
}

fn size(book: &impl Book, allocation: u32) -> Result<u64> {
    super::up(book.bytes(allocation).ok_or(Error::Invalid)?, PAGE).ok_or(Error::Invalid)
}
