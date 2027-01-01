// SPDX-License-Identifier: MIT
//! Memory for page tables. Most cards have them in their own memory, where they lie
//! in one allocation that never moves. A card without memory of its own names an
//! aperture for them. Then they are pages of the computer, and the driver hears their
//! true addresses: segment 0 always means those, and only the processor writes them.
use super::{
    super::memory::{self, abi::Physical, heap::Heap, tables::Place, PAGE},
    Ground, Pages,
};
use alloc::collections::BTreeMap;
use core::cell::RefCell;

/// So much memory of the computer is taken at once. It stays until the card ends.
const PIECE: u64 = 64 << 10;

enum Where<P> {
    /// Where the processor sees all of it
    Card(u64),
    /// By place, and by address of the computer where the processor sees each piece
    Computer(RefCell<(BTreeMap<u64, P>, BTreeMap<u64, u64>)>),
}

pub(super) struct Room<P> {
    heap: RefCell<Heap>,
    base: Place,
    place: Where<P>,
}

impl<P: Pages> Room<P> {
    pub(super) fn on_card(base: Place, bytes: u64, window: u64) -> Self {
        Self { heap: RefCell::new(Heap::new(bytes)), base, place: Where::Card(window) }
    }
    /// `segment`: the aperture that the driver names. They take no place in it.
    pub(super) fn in_computer(segment: u32, bytes: u64) -> Self {
        let place = Where::Computer(RefCell::new((BTreeMap::new(), BTreeMap::new())));
        Self { heap: RefCell::new(Heap::new(bytes)), base: Place { segment, offset: 0 }, place }
    }

    /// For one table. It may hold anything.
    pub(super) fn take(&self, ground: &impl Ground<Pages = P>, bytes: u64) -> memory::Result<Place> {
        let offset = self.heap.borrow_mut().take(bytes, PAGE.max(bytes.next_power_of_two()))?;
        if let Where::Computer(pieces) = &self.place {
            let (pages, seen) = &mut *pieces.borrow_mut();
            let piece = offset / PIECE;
            if !pages.contains_key(&piece) {
                let Some(new) = ground.pages(PIECE) else {
                    self.heap.borrow_mut().give(offset, bytes)?;
                    return Err(memory::Error::NoSpace);
                };
                seen.insert(new.physical(), new.address());
                pages.insert(piece, new);
            }
        }
        Ok(Place { offset: self.base.offset + offset, ..self.base })
    }
    pub(super) fn give(&self, place: Place, bytes: u64) {
        let done = self.heap.borrow_mut().give(place.offset - self.base.offset, bytes);
        debug_assert!(done.is_ok());
    }

    /// How the driver hears of it
    pub(super) fn physical(&self, place: Place) -> Option<Physical> {
        match &self.place {
            Where::Card(_) => Physical::card(place),
            Where::Computer(pieces) => {
                let page = pieces.borrow().0.get(&(place.offset / PIECE))?.physical();
                Some(Physical::computer(page + place.offset % PIECE))
            }
        }
    }
    /// Where the processor sees what `physical` has named
    pub(super) fn seen(&self, table: Physical) -> Option<u64> {
        match &self.place {
            Where::Card(window) => window.checked_add(table.offset().checked_sub(self.base.offset)?),
            Where::Computer(pieces) => {
                let pieces = pieces.borrow();
                let (start, address) = pieces.1.range(..=table.offset()).next_back()?;
                let inside = table.offset() - start;
                (inside < PIECE).then_some(address + inside)
            }
        }
    }
    /// 8 bytes of it as they are now, or None where nothing is. `at` counts from the
    /// start of the room.
    pub(super) fn read(&self, at: u64) -> Option<u64> {
        let table = self.physical(Place { offset: self.base.offset + at, ..self.base })?;
        // SAFETY: it lies in memory that this room holds.
        self.seen(table).map(|address| unsafe { (address as *const u64).read_volatile() })
    }

    pub(super) fn base(&self) -> Place {
        self.base
    }
    pub(super) fn size(&self) -> u64 {
        self.heap.borrow().size()
    }
    pub(super) fn empty(&self) -> bool {
        self.heap.borrow().available() == self.size()
    }
    /// The address of `on_card`, to give back
    pub(super) fn window(&self) -> Option<u64> {
        if let Where::Card(window) = self.place { Some(window) } else { None }
    }
}
