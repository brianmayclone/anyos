// SPDX-License-Identifier: MIT
//! Allocations of programs, and where they see them.
use super::{
    super::{
        abi_full::Place as Function,
        memory::{
            self,
            abi::{AllocationInfo, CreateAllocation, HandleList, OpenAllocation, OpenInfo},
            paging::{self, Book},
            space::{Range, What},
            tables::Place,
            PAGE,
        },
    },
    books::Allocation,
    Engine, Ground, Pages, Result, Wish, CONFLICT, INVALID, MOST, MOST_PRIVATE, NO_SPACE,
};
use alloc::vec::Vec;

/// CpuVisible in DXGK_ALLOCATIONINFOFLAGS_WDDM2_0
const VISIBLE: u32 = 1;
/// MDL_PAGES_LOCKED
const LOCKED: u16 = 2;
const LIST_HEAD: usize = 48;

impl<G: Ground> Engine<G> {
    /// Its number, and the private data as the driver left it
    pub fn add_allocation(&mut self, program: u32, wish: Wish) -> Result<(u32, Vec<u8>)> {
        let device = self.program(program)?.device;
        let Wish { mut private, mut common } = wish;
        if private.len() > MOST_PRIVATE || common.len() > MOST_PRIVATE {
            return Err(INVALID);
        }
        let (at, private_bytes) = (private.as_mut_ptr() as u64, private.len() as u32);
        let (all, all_bytes) = (common.as_mut_ptr() as u64, common.len() as u32);
        let mut info = AllocationInfo { private: at, private_bytes, ..Default::default() };
        let list = &mut info as *mut AllocationInfo as u64;
        let mut create = CreateAllocation { private: all, private_bytes: all_bytes, count: 1, list, ..Default::default() };
        self.open_call(Function::CreateAllocation, self.adapter, &raw mut create as u64)?;
        let mut made = self.hold_pages(program, &info);
        if let Ok(id) = made {
            let mut open = OpenInfo { ours: id, private: at, private_bytes, handle: 0 };
            let list = &mut open as *mut OpenInfo as u64;
            let mut all =
                OpenAllocation { count: 1, list, private: all, private_bytes: all_bytes, ..Default::default() };
            // The driver looks up its own name for it meanwhile.
            let result = self.open_call(Function::OpenAllocation, device, &raw mut all as u64);
            match (result, self.books.allocations.get_mut(&id)) {
                (Ok(()), Some(a)) => a.opened = open.handle,
                (result, _) => {
                    self.books.allocations.remove(&id);
                    let _ = self.memory.end(id);
                    made = result.map(|_| id);
                }
            }
        }
        if made.is_err() {
            self.destroy_handle(info.handle);
        }
        Ok((made?, private))
    }

    pub(super) fn hold_pages(&mut self, owner: u32, info: &AllocationInfo) -> Result<u32> {
        let bytes = memory::up(info.size, PAGE).filter(|b| (1..=MOST).contains(b)).ok_or(INVALID)?;
        // Bit 0 stands for segment 1, which is number 0 here.
        let allowed: Vec<u32> = (0..32).filter(|i| info.segments & 1 << i != 0).collect();
        let id = self.memory.create(bytes, u64::from(info.align).max(PAGE), &allowed)?;
        match self.pages_for(bytes) {
            Some((pages, list)) => {
                let a = Allocation { owner, bytes, handle: info.handle, opened: 0, inner: false, visible: info.flags & VISIBLE != 0, kept: 0, pages, list };
                self.books.allocations.insert(id, a);
                Ok(id)
            }
            None => {
                let _ = self.memory.end(id);
                Err(NO_SPACE)
            }
        }
    }

    fn pages_for(&self, bytes: u64) -> Option<(Vec<G::Pages>, Vec<u64>)> {
        let count = (bytes / PAGE) as usize;
        let (mut pages, mut list) = (Vec::new(), Vec::new());
        pages.try_reserve_exact(count).ok()?;
        list.try_reserve_exact(LIST_HEAD / 8 + count).ok()?;
        // Its length only has two bytes, and drivers do not read it.
        let length = (LIST_HEAD + 8 * count).min(0xfff8) as u64;
        let size = bytes.min(u32::MAX.into());
        list.extend([0, length | u64::from(LOCKED) << 16, 0, 0, 0, size]);
        for _ in 0..count {
            let page = self.ground.pages(PAGE)?;
            list.push(page.physical() / PAGE);
            pages.push(page);
        }
        Some((pages, list))
    }

    pub(super) fn destroy_handle(&mut self, handle: u64) {
        let handles = [handle];
        let mut list = HandleList { count: 1, list: handles.as_ptr() as u64, ..Default::default() };
        let _ = self.open_call(Function::DestroyAllocation, self.adapter, &raw mut list as u64);
    }

    pub fn remove_allocation(&mut self, program: u32, id: u32) -> Result<()> {
        self.books.allocations.get(&id).filter(|a| a.owner == program && !a.inner).ok_or(INVALID)?;
        if self.memory.held(id) {
            return Err(CONFLICT);
        }
        self.drop_allocation(id);
        Ok(())
    }

    /// Works in any state of the card.
    pub(super) fn drop_allocation(&mut self, id: u32) {
        let Some(owner) = self.books.allocations.get(&id).map(|a| a.owner) else { return };
        self.quiet(owner);
        let uses: Vec<Range> = self.books.programs.get(&owner).map_or(Vec::new(), |p| p.space.uses(id).copied().collect());
        for range in uses {
            // After a reset in between there is nothing left to take back.
            let _ = self.take_back(owner, range.start, range.size);
        }
        // Its program is gone, so nobody looks at it any more.
        while self.memory.held(id) && self.memory.unhold(id).is_ok() {}
        if let Ok(steps) = self.memory.end(id) {
            let _ = self.steps(&steps);
        }
        let Some(a) = self.books.allocations.remove(&id) else { return };
        if !a.inner {
            if let Some(device) = self.books.programs.get(&owner).map(|p| p.device) {
                let handles = [a.opened];
                let mut list = HandleList { count: 1, list: handles.as_ptr() as u64, ..Default::default() };
                let _ = self.open_call(Function::CloseAllocation, device, &raw mut list as u64);
            }
            if a.kept == 0 {
                self.destroy_handle(a.handle);
            } else {
                self.kept.insert(id, (a.handle, a.kept));
            }
        }
        if self.off {
            // A card that could not be reset may still write there.
            core::mem::forget(a.pages);
        }
    }

    /// Lets a program see a part of its allocation. `at` 0 leaves the place to us.
    pub fn map(&mut self, program: u32, id: u32, offset: u64, bytes: u64, at: u64, write: bool) -> Result<u64> {
        self.owned(program, id)?;
        if self.books.allocations[&id].inner {
            return Err(INVALID);
        }
        let what = What::Memory { allocation: id, offset, write, execute: false, protection: 0 };
        self.place_at(program, id, what, bytes, (at, 0, 0))
    }

    /// `at`: a fixed address or 0, then the limits for a free one
    pub(super) fn place_at(
        &mut self, program: u32, id: u32, what: What, bytes: u64, (at, low, high): (u64, u64, u64),
    ) -> Result<u64> {
        let limit = self.memory.size(id).ok_or(INVALID)?;
        let bytes = memory::up(bytes, PAGE).ok_or(INVALID)?;
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let at = if at == 0 { p.space.find(bytes, PAGE, low, high)? } else { at };
        // The driver may have set these addresses aside before.
        let end = at.checked_add(bytes).ok_or(INVALID)?;
        let aside = p.space.at(at).is_some_and(|r| r.what == What::Reserved && end <= r.start + r.size);
        let inner = self.books.allocations.get(&id).is_some_and(|a| a.inner);
        if !(aside && inner) {
            p.space.reserve(at, bytes)?;
        }
        if let Err(why) = p.space.set(at, bytes, what, limit) {
            p.space.free(at, bytes)?;
            return Err(why.into());
        }
        self.show_range(program, Range { start: at, size: bytes, what })?;
        Ok(at)
    }

    /// Makes the tables for a range that is in the books already, and shows it.
    pub(super) fn show_range(&mut self, program: u32, range: Range) -> Result<()> {
        let Range { start: at, size: bytes, what } = range;
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let (room, base) = (&self.room, self.books.base);
        let made = p.tables.cover(
            at,
            at + bytes,
            |b| {
                let offset = room.borrow_mut().take(b, PAGE.max(b.next_power_of_two()))?;
                Ok(Place { offset: base.offset + offset, ..base })
            },
            |place, b| {
                let done = room.borrow_mut().give(place.offset - base.offset, b);
                debug_assert!(done.is_ok());
            },
        );
        let made = match made {
            Ok(made) => made,
            Err(why) => {
                p.space.free(at, bytes)?;
                return Err(why.into());
            }
        };
        let place = match what {
            What::Memory { allocation, .. } => self.memory.place(allocation),
            _ => None,
        };
        let books = &self.books;
        let list = paging::pointers(&books.programs[&program].tables, &made, Some(program), books).and_then(|mut list| {
            paging::view(&mut list, books, program, &range, place)?;
            Ok(list)
        });
        match list {
            Ok(list) => self.run(&list, &[]),
            Err(_) => Err(self.reset(&[])),
        }
    }

    pub fn unmap(&mut self, program: u32, at: u64, bytes: u64) -> Result<()> {
        self.program(program)?;
        // What the driver has there stays.
        let end = at.checked_add(bytes).ok_or(INVALID)?;
        let inner = |id: &u32| self.books.allocations[id].inner;
        let theirs = self.books.allocations.keys().filter(|id| inner(id)).flat_map(|id| self.books.uses(*id));
        let fences = self.fences.values().filter(|f| f.owner == program);
        if fences.into_iter().any(|f| f.at < end && at < f.at + PAGE) {
            return Err(INVALID);
        }
        if theirs.into_iter().any(|(p, r)| p == program && r.start < end && at < r.start + r.size) {
            return Err(INVALID);
        }
        self.quiet(program);
        self.take_back(program, at, bytes)
    }

    pub(super) fn take_back(&mut self, program: u32, at: u64, bytes: u64) -> Result<()> {
        self.program(program)?;
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let old = p.space.free(at, bytes)?;
        // First the pages, then the tables that nobody needs any more.
        let mut list = Vec::new();
        let mut result = Ok(());
        for range in &old {
            if matches!(range.what, What::Memory { .. } | What::Computer { .. } | What::Zero) {
                let gone = Range { what: What::Reserved, ..*range };
                result = result.and_then(|_| paging::view(&mut list, &self.books, program, &gone, None));
            }
        }
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let (low, high) = p.space.gap(at).ok_or(INVALID)?;
        let (updates, tables) = p.tables.drop_empty(low, high)?;
        let below = paging::pointers(&self.books.programs[&program].tables, &updates, Some(program), &self.books);
        let done = match (result, below) {
            (Ok(()), Ok(below)) => {
                list.extend(below);
                self.run(&list, &[])
            }
            _ => Err(self.reset(&[])),
        };
        // The card has forgotten them now, or was reset.
        tables.into_iter().for_each(|(place, bytes)| self.give(place, bytes));
        done
    }

    /// Brings it to the card. With NoSpace the program has to give something up.
    pub fn want(&mut self, program: u32, id: u32) -> Result<()> {
        self.owned(program, id)?;
        let steps = self.memory.want(id)?;
        self.steps(&steps)
    }
    pub fn release(&mut self, program: u32, id: u32) -> Result<()> {
        self.owned(program, id)?;
        if self.books.allocations[&id].inner {
            return Err(INVALID);
        }
        self.quiet(program);
        // The card may have been reset meanwhile.
        self.owned(program, id)?;
        Ok(self.memory.release(id)?)
    }
}
