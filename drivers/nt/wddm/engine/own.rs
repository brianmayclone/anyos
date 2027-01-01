// SPDX-License-Identifier: MIT
//! Memory that the driver wants for the context of the system. That context moves all
//! memory, so nothing can be brought to the card, shown or filled by the card before it
//! is there. The processor does it, and what the driver itself writes follows as the
//! first work.
//!
//! It is asked for only while the context is made, and stays as long as the card runs.
use super::{
    super::memory::{
        self,
        abi::{AllocationInfo, DriverMap, DriverUpdate},
        paging::{self, Operation},
        space::{Range, What},
        tables::Place,
        PAGE,
    },
    super::schedule::abi::list,
    driver::{what_of, SYSTEM},
    Engine, Ground, Pages, Result, INVALID, MOST_PRIVATE, NO_SPACE,
};
use alloc::{collections::BTreeMap, vec, vec::Vec};

/// Distance of the addresses, so that the card may use large pages one day
const APART: u64 = 1 << 16;

/// Data of the driver for each allocation, and its length in bytes. It is needed once
/// more after a reset.
pub(super) type Own = BTreeMap<u32, Option<(Vec<u64>, u32)>>;

impl<G: Ground> Engine<G> {
    fn beginning(&self) -> Result<()> {
        if self.books.context == 0 && self.books.pager.is_some() { Ok(()) } else { Err(INVALID) }
    }

    pub(super) fn own_allocation(&mut self, info: &AllocationInfo) -> Result<u32> {
        self.beginning()?;
        let id = self.hold_pages(SYSTEM as u32, info, &mut None)?;
        if let Some(a) = self.books.allocations.get_mut(&id) {
            a.inner = true;
            a.visible = false;
        }
        if let Err(why) = self.bring_own(id) {
            self.books.allocations.remove(&id);
            let _ = self.memory.end(id);
            return Err(why);
        }
        self.own.insert(id, None);
        Ok(id)
    }

    /// Gives it a place and empties it.
    fn bring_own(&mut self, id: u32) -> Result<()> {
        // Nothing else is on the card yet, so nothing has to leave for it.
        self.memory.want(id)?;
        let Place { segment, offset } = self.memory.place(id).ok_or(INVALID)?;
        let a = &self.books.allocations[&id];
        if self.books.card.segments[segment as usize].aperture() {
            a.pages.iter().for_each(|p| unsafe { (p.address() as *mut u8).write_bytes(0, PAGE as usize) });
            return Ok(());
        }
        let (card, mut windows) = (&self.books.card, self.windows.borrow_mut());
        let shown = windows.open(&self.ground, self.adapter, card, a.handle, (segment, offset, a.bytes))?;
        let seen = self.ground.map(shown.physical, a.bytes);
        if let Some(at) = seen {
            (0..a.bytes / 8).for_each(|i| unsafe { (at as *mut u64).add(i as usize).write_volatile(0) });
            self.ground.unmap(at, a.bytes);
        }
        windows.close(&self.ground, self.adapter, card, &shown);
        seen.map(|_| ()).ok_or(NO_SPACE)
    }

    pub(super) fn own_map(&mut self, id: u32, wish: &DriverMap) -> Result<u64> {
        self.beginning()?;
        let (what, bytes) = what_of(id, wish)?;
        let limit = self.memory.size(id).ok_or(INVALID)?;
        let at = if wish.base == 0 { self.system_space.find(bytes, PAGE, wish.low, wish.high)? } else { wish.base };
        let end = at.checked_add(bytes).ok_or(INVALID)?;
        if self.books.pager.as_ref().is_none_or(|p| p.touches(at, end)) {
            return Err(INVALID);
        }
        if !self.system_space.reserved(at, end) {
            self.system_space.reserve(at, bytes)?;
        }
        self.system_space.set(at, bytes, what, limit)?;
        // After an error the driver gives up, and the card is not started.
        let place = self.memory.place(id).ok_or(INVALID)?;
        let list = self.system_view(at, bytes, what, place)?;
        self.at_once(list)?;
        Ok(at)
    }

    /// Makes the tables for a range of the system, and says what goes into them.
    fn system_view(&mut self, at: u64, bytes: u64, what: What, place: Place) -> Result<Vec<Operation>> {
        let end = at.checked_add(bytes).ok_or(INVALID)?;
        let (room, base) = (&self.room, self.books.base);
        let pager = self.books.pager.as_mut().ok_or(INVALID)?;
        let made = pager.tables_mut().cover(
            at,
            end,
            |b| {
                let offset = room.borrow_mut().take(b, PAGE.max(b.next_power_of_two()))?;
                Ok(Place { offset: base.offset + offset, ..base })
            },
            |place, b| {
                let done = room.borrow_mut().give(place.offset - base.offset, b);
                debug_assert!(done.is_ok());
            },
        )?;
        let pager = self.books.pager.as_ref().ok_or(INVALID)?;
        let mut list = paging::pointers(pager.tables(), &made, None, &self.books)?;
        paging::view(&mut list, &self.books, None, &Range { start: at, size: bytes, what }, Some(place))?;
        Ok(list)
    }

    /// Where the system sees all of the driver's memory, until its end: the driver may
    /// keep the address. Also returns what the card has to do before it is used.
    /// If the driver wants an address for the card, that of a program lies at the same
    /// one in its space: the driver gets only one, and the card uses it for work of the
    /// system and of the program. No other program sees it.
    pub(super) fn lasting(&mut self, id: u32, place: Place) -> Result<(u64, Vec<Operation>)> {
        let size = self.memory.size(id).ok_or(INVALID)?;
        let bytes = memory::up(size, PAGE).ok_or(INVALID)?;
        let whole = |r: &&Range| r.size >= bytes && matches!(r.what, What::Memory { offset: 0, write: true, .. });
        if let Some(range) = self.system_space.uses(id).find(whole) {
            return Ok((range.start, Vec::new()));
        }
        let owner = self.books.allocations.get(&id).filter(|a| a.inner && a.both).map(|a| a.owner);
        let owner = owner.filter(|o| self.books.programs.contains_key(o));
        let at = self.free_in_both(owner, bytes)?;
        let what = What::Memory { allocation: id, offset: 0, write: true, execute: false, protection: 0 };
        if let Some(program) = owner {
            self.show_owner(program, id, (at, bytes), (what, size))?;
        }
        let list = self.show_system((at, bytes), (what, size), place);
        if let (Err(_), Some(program)) = (&list, owner) {
            self.hide_owner(program, at, bytes);
        }
        Ok((at, list?))
    }

    fn show_system(&mut self, (at, bytes): (u64, u64), (what, size): (What, u64), place: Place) -> Result<Vec<Operation>> {
        self.system_space.reserve(at, bytes)?;
        let list = match self.system_space.set(at, bytes, what, size) {
            Ok(_) => self.system_view(at, bytes, what, place),
            Err(why) => Err(why.into()),
        };
        if list.is_err() {
            self.system_space.free(at, bytes)?;
        }
        list
    }

    /// Our functions do not let the program itself touch it.
    fn show_owner(&mut self, program: u32, id: u32, (at, bytes): (u64, u64), (what, size): (What, u64)) -> Result<()> {
        self.books.programs.get_mut(&program).ok_or(INVALID)?.aside.push((at, at + bytes));
        let shown = self.place_at(program, id, what, size, (at, 0, 0));
        if shown.is_err() {
            self.forget_aside(program, at, bytes);
        }
        shown.map(|_| ())
    }
    fn hide_owner(&mut self, program: u32, at: u64, bytes: u64) {
        // A card that does not take it back is reset or off, and forgets it that way.
        let _ = self.take_back(program, at, bytes);
        self.forget_aside(program, at, bytes);
    }
    fn forget_aside(&mut self, program: u32, at: u64, bytes: u64) {
        if let Some(p) = self.books.programs.get_mut(&program) {
            p.aside.retain(|a| *a != (at, at + bytes));
        }
    }

    fn free_in_both(&self, program: Option<u32>, bytes: u64) -> Result<u64> {
        let mut low = 1 << 30;
        loop {
            let at = self.system_space.find(bytes, APART, low, 0)?;
            let Some(p) = program.and_then(|p| self.books.programs.get(&p)) else { return Ok(at) };
            low = p.space.find(bytes, APART, at, 0)?;
            if low == at {
                return Ok(at);
            }
        }
    }

    /// Nobody uses it any more, so its addresses may serve something else.
    pub(super) fn end_lasting(&mut self, id: u32) -> Result<()> {
        let ranges: Vec<Range> = self.system_space.uses(id).copied().collect();
        if ranges.is_empty() {
            return Ok(());
        }
        let mut list = Vec::new();
        if self.books.allocations.get(&id).is_some_and(|a| a.told) {
            list.push(Operation::Residency { allocation: id, at: None });
        }
        for range in &ranges {
            paging::view(&mut list, &self.books, None, range, None)?;
        }
        let done = self.run(&list, &[]);
        if self.unseen(&done) {
            ranges.iter().try_for_each(|r| self.system_space.free(r.start, r.size).map(|_| ()))?;
        }
        done
    }

    /// The driver writes it as soon as the card can work.
    pub(super) fn own_update(&mut self, id: u32, wish: &DriverUpdate) -> Result<()> {
        self.beginning()?;
        let bytes = wish.private_bytes as usize;
        if bytes > MOST_PRIVATE || (wish.private == 0 && bytes != 0) {
            return Err(INVALID);
        }
        let mut data = vec![0u64; bytes.div_ceil(8)];
        if bytes != 0 {
            unsafe { core::ptr::copy_nonoverlapping(wish.private as *const u8, data.as_mut_ptr() as *mut u8, bytes) };
        }
        *self.own.get_mut(&id).ok_or(INVALID)? = Some((data, wish.private_bytes));
        Ok(())
    }

    /// The first work of the card
    pub(super) fn fill_own(&mut self) -> Result<()> {
        let own = core::mem::take(&mut self.own);
        let mut result = Ok(());
        for (&id, data) in &own {
            result = result.and_then(|_| {
                let bytes = self.books.allocations.get(&id).ok_or(INVALID)?.bytes;
                self.show_and(id, |at, address| match data {
                    Some((data, length)) => {
                        Operation::Context { address, bytes, private: list(data), private_bytes: *length }
                    }
                    None => Operation::Init { allocation: id, at, address },
                })
            });
        }
        self.own = own;
        result
    }

    /// The card has lost it all.
    pub(super) fn bring_own_again(&mut self) -> Result<()> {
        let ids: Vec<u32> = self.own.keys().copied().collect();
        ids.into_iter().try_for_each(|id| self.bring_own(id))
    }

    /// Where the system sees it, for all of it
    pub(super) fn own_views(&self) -> Result<Vec<Operation>> {
        let mut list = Vec::new();
        for &id in self.own.keys() {
            for range in self.system_space.uses(id) {
                paging::view(&mut list, &self.books, None, range, self.memory.place(id))?;
            }
        }
        Ok(list)
    }

    /// Only for changes of tables that the card has not used yet, so there is nothing
    /// that it could remember.
    pub(super) fn at_once(&mut self, mut list: Vec<Operation>) -> Result<()> {
        list.retain(|o| !matches!(o, Operation::Flush { .. }));
        self.write_now(&list)
    }
}
