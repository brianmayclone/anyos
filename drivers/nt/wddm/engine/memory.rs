// SPDX-License-Identifier: MIT
//! Allocations of programs, and where they see them.
use super::{
    super::{
        abi_full::Place as Function,
        memory::{
            self,
            abi::{AllocationInfo, CreateAllocation, HandleList, OpenAllocation, OpenInfo},
            paging,
            space::{Range, What},
            tables::Place,
            PAGE,
        },
    },
    books::Allocation,
    Engine, Ground, Pages, Result, Wish, INVALID, MOST, MOST_PRIVATE, NO_SPACE,
};
use alloc::vec::Vec;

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
        self.call(Function::CreateAllocation, self.adapter, &mut create)?;
        let mut made = self.hold_pages(program, &info);
        if let Ok(id) = made {
            let mut open = OpenInfo { ours: id, private: at, private_bytes, handle: 0 };
            let list = &mut open as *mut OpenInfo as u64;
            let mut all =
                OpenAllocation { count: 1, list, private: all, private_bytes: all_bytes, ..Default::default() };
            let result = self.call(Function::OpenAllocation, device, &mut all);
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

    fn hold_pages(&mut self, owner: u32, info: &AllocationInfo) -> Result<u32> {
        let bytes = memory::up(info.size, PAGE).filter(|b| (1..=MOST).contains(b)).ok_or(INVALID)?;
        // Bit 0 stands for segment 1, which is number 0 here.
        let allowed: Vec<u32> = (0..32).filter(|i| info.segments & 1 << i != 0).collect();
        let id = self.memory.create(bytes, u64::from(info.align).max(PAGE), &allowed)?;
        match self.pages_for(bytes) {
            Some((pages, list)) => {
                let a = Allocation { owner, bytes, handle: info.handle, opened: 0, pages, list };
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

    fn destroy_handle(&self, handle: u64) {
        let handles = [handle];
        let mut list = HandleList { count: 1, list: handles.as_ptr() as u64, ..Default::default() };
        let _ = self.call(Function::DestroyAllocation, self.adapter, &mut list);
    }

    pub fn remove_allocation(&mut self, program: u32, id: u32) -> Result<()> {
        self.books.allocations.get(&id).filter(|a| a.owner == program).ok_or(INVALID)?;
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
        if let Ok(steps) = self.memory.end(id) {
            let _ = self.steps(&steps);
        }
        let Some(a) = self.books.allocations.remove(&id) else { return };
        if let Some(p) = self.books.programs.get(&owner) {
            let handles = [a.opened];
            let mut list = HandleList { count: 1, list: handles.as_ptr() as u64, ..Default::default() };
            let _ = self.call(Function::CloseAllocation, p.device, &mut list);
        }
        self.destroy_handle(a.handle);
        if self.off {
            // A card that could not be reset may still write there.
            core::mem::forget(a.pages);
        }
    }

    /// Lets a program see a part of its allocation. `at` 0 leaves the place to us.
    pub fn map(&mut self, program: u32, id: u32, offset: u64, bytes: u64, at: u64, write: bool) -> Result<u64> {
        self.owned(program, id)?;
        let limit = self.memory.size(id).ok_or(INVALID)?;
        let bytes = memory::up(bytes, PAGE).ok_or(INVALID)?;
        let what = What::Memory { allocation: id, offset, write, execute: false, protection: 0 };
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let at = if at == 0 { p.space.find(bytes, PAGE, 0, 0)? } else { at };
        p.space.reserve(at, bytes)?;
        if let Err(why) = p.space.set(at, bytes, what, limit) {
            p.space.free(at, bytes)?;
            return Err(why.into());
        }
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
        let range = Range { start: at, size: bytes, what };
        let books = &self.books;
        let list = paging::pointers(&books.programs[&program].tables, &made, Some(program), books).and_then(|mut list| {
            paging::view(&mut list, books, program, &range, self.memory.place(id))?;
            Ok(list)
        });
        match list {
            Ok(list) => self.run(&list, &[])?,
            Err(_) => return Err(self.reset(&[])),
        }
        Ok(at)
    }

    pub fn unmap(&mut self, program: u32, at: u64, bytes: u64) -> Result<()> {
        self.program(program)?;
        self.quiet(program);
        self.take_back(program, at, bytes)
    }

    fn take_back(&mut self, program: u32, at: u64, bytes: u64) -> Result<()> {
        self.program(program)?;
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let old = p.space.free(at, bytes)?;
        // First the pages, then the tables that nobody needs any more.
        let mut list = Vec::new();
        let mut result = Ok(());
        for range in &old {
            if matches!(range.what, What::Memory { .. } | What::Zero) {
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
        self.quiet(program);
        // The card may have been reset meanwhile.
        self.owned(program, id)?;
        Ok(self.memory.release(id)?)
    }
}
