// SPDX-License-Identifier: MIT
//! Allocations of programs, and where they see them.
use super::{
    super::{
        abi_full::Place as Function,
        memory::{
            self,
            abi::{AllocationInfo, HandleList, SEEN_WHOLE, TELL_PLACE},
            paging::{self, Book},
            space::{Range, What, STEP},
            PAGE,
        },
    },
    books::{Allocation, Foreign, Kept},
    Engine, Error, Ground, Pages, Result, CONFLICT, INVALID, MOST, NO_SPACE,
};
use alloc::{vec, vec::Vec};

/// CpuVisible in DXGK_ALLOCATIONINFOFLAGS_WDDM2_0
const VISIBLE: u32 = 1;
/// AccessedPhysically there
const PHYSICAL: u32 = 1 << 15;
/// MDL_PAGES_LOCKED
const LOCKED: u16 = 2;
const LIST_HEAD: usize = 48;

/// How a program may use a mapping
#[derive(Clone, Copy, Default)]
pub struct Protect {
    pub write: bool,
    pub execute: bool,
    /// From the user part of the driver to its kernel part
    pub driver: u64,
}

/// Memory of an allocation that has ended. `stay`: the card may still write there.
pub(super) fn give_back<P>(pages: Vec<P>, mut foreign: Option<Foreign>, stay: bool) {
    if let Some(foreign) = &mut foreign {
        foreign.keeper.ended(stay);
    }
    if stay {
        core::mem::forget((pages, foreign));
    }
}

/// What the driver allows and prefers, each kind once, for tests of the speed of a card
#[cfg(feature = "display-real-card-test")]
fn tell_wish(info: &AllocationInfo) {
    static TOLD: crate::sync::spinlock::Spinlock<Vec<(u32, u32)>> = crate::sync::spinlock::Spinlock::new(Vec::new());
    let wish = (info.segments, info.preferred);
    let mut told = TOLD.lock();
    if told.len() < 32 && !told.contains(&wish) {
        told.push(wish);
        crate::serial_println!("NT display: memory in segments {:#x}, preferred {:#x}", wish.0, wish.1);
    }
}

impl<G: Ground> Engine<G> {
    pub(super) fn hold_pages(
        &mut self, owner: u32, info: &AllocationInfo, foreign: &mut Option<Foreign>,
    ) -> Result<u32> {
        self.hold_kind(owner, info, foreign, false)
    }
    /// The same for memory that the driver asks for itself
    pub(super) fn hold_inner(&mut self, owner: u32, info: &AllocationInfo) -> Result<u32> {
        self.hold_kind(owner, info, &mut None, info.flags & SEEN_WHOLE == SEEN_WHOLE)
    }
    fn hold_kind(
        &mut self, owner: u32, info: &AllocationInfo, foreign: &mut Option<Foreign>, whole: bool,
    ) -> Result<u32> {
        // Pages of somebody else are never copied away, so only an aperture shows them.
        let fits = |i: &u32| {
            foreign.is_none() || self.books.card.segments.get(*i as usize).is_some_and(|s| s.aperture())
        };
        let allowed: Vec<u32> = info.allowed().into_iter().filter(fits).collect();
        let aperture = |i: &u32| self.books.card.segments.get(*i as usize).is_some_and(|s| s.aperture());
        #[cfg(feature = "display-real-card-test")]
        tell_wish(info);
        let whole = whole && !allowed.is_empty() && allowed.iter().all(aperture);
        let step = |i: &u32| self.books.card.segments.get(*i as usize).map(|s| s.step());
        let step = allowed.iter().filter_map(step).max().unwrap_or(PAGE);
        let bytes = memory::up(info.size, step).filter(|b| (1..=MOST).contains(b)).ok_or(INVALID)?;
        if foreign.as_ref().is_some_and(|f| (f.pages.len() as u64) < bytes / PAGE || f.pages.iter().any(|p| p % PAGE != 0)) {
            return Err(INVALID);
        }
        let id = self.memory.create(bytes, u64::from(info.align).max(step), &allowed)?;
        if let Some(foreign) = foreign {
            let count = (bytes / PAGE) as usize;
            foreign.pages.truncate(count);
            foreign.keeper.shorten(count);
        }
        let made = match foreign {
            Some(foreign) => list_for(bytes, foreign.pages.iter().copied()).map(|list| (Vec::new(), list)),
            None if whole => self.ground.pages(bytes).and_then(|run| {
                let list = list_for(bytes, (0..bytes / PAGE).map(|i| run.physical() + i * PAGE))?;
                Some((vec![run], list))
            }),
            None => self.pages_for(bytes),
        };
        match made {
            Some((pages, list)) => {
                let visible = info.flags & VISIBLE != 0;
                let a = Allocation {
                    owner, bytes, handle: info.handle, opened: 0, inner: false, retired: false, both: false, told: info.flags & TELL_PLACE != 0, visible, kept: 0, resource: 0, seen: None,
                    whole: pages.first().filter(|_| whole).map(|p| p.address()), pages,
                    foreign: foreign.take(), list, physical: info.flags & PHYSICAL != 0,
                };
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
        let mut pages = Vec::new();
        pages.try_reserve_exact(count).ok()?;
        for _ in 0..count {
            pages.push(self.ground.pages(PAGE)?);
        }
        let list = list_for(bytes, pages.iter().map(|p| p.physical()))?;
        Some((pages, list))
    }

    pub fn remove_allocation(&mut self, program: u32, id: u32) -> Result<()> {
        self.books.allocations.get(&id).filter(|a| a.owner == program && !a.inner && !a.retired).ok_or(INVALID)?;
        if self.memory.held(id) {
            return Err(CONFLICT);
        }
        self.drop_allocation(id);
        Ok(())
    }

    /// Works in any state of the card.
    pub(super) fn drop_allocation(&mut self, id: u32) {
        let Some(owner) = self.books.allocations.get(&id).map(|a| a.owner) else { return };
        self.forget_changes(id);
        self.quiet(owner);
        let uses: Vec<Range> = self.books.programs.get(&owner).map_or(Vec::new(), |p| p.space.uses(id).copied().collect());
        let mut unseen = true;
        for range in uses {
            let gone = self.take_back(owner, range.start, range.size);
            unseen &= self.unseen(&gone);
            let ours = self.system_space.uses(id).any(|r| r.start == range.start);
            if let Some(p) = self.books.programs.get_mut(&owner) {
                if ours {
                    p.aside.retain(|a| *a != (range.start, range.start + range.size));
                }
                if p.keeps(range.start, range.start + range.size) {
                    let _ = p.space.reserve(range.start, range.size);
                }
            }
        }
        self.end_allocation(id, owner, unseen);
    }
    /// In MiB: what each program has in the first and the second segment, in others, and what
    /// is not on the card now
    pub fn memory_of_programs(&self) -> Vec<(u32, [u64; 4])> {
        let mut all = alloc::collections::BTreeMap::<u32, [u64; 4]>::new();
        for (&id, a) in &self.books.allocations {
            let at = match self.memory.place(id) {
                Some(place) => (place.segment as usize).min(2),
                None => 3,
            };
            all.entry(a.owner).or_default()[at] += a.bytes;
        }
        all.into_iter().map(|(program, bytes)| (program, bytes.map(|b| b >> 20))).collect()
    }
    /// The program does not see it any more. `unseen`: and the card cannot reach it.
    pub(super) fn end_allocation(&mut self, id: u32, owner: u32, mut unseen: bool) {
        let gone = self.end_lasting(id);
        unseen &= self.unseen(&gone);
        // Its program is gone, so nobody looks at it any more.
        while self.memory.held(id) && self.memory.unhold(id).is_ok() {}
        self.forget_seen(id);
        if let Ok(steps) = self.memory.end(id) {
            let gone = self.steps(&steps);
            unseen &= self.unseen(&gone);
        }
        let Some(mut a) = self.books.allocations.remove(&id) else { return };
        if !a.inner {
            if let Some(device) = self.books.programs.get(&owner).map(|p| p.device) {
                let handles = [a.opened];
                let mut list = HandleList { count: 1, list: handles.as_ptr() as u64, ..Default::default() };
                let _ = self.open_call(Function::CloseAllocation, device, &raw mut list as u64);
            }
            if a.kept == 0 {
                self.destroy_handle(a.handle, a.resource);
            } else {
                let (pages, foreign) = if unseen { (core::mem::take(&mut a.pages), a.foreign.take()) } else { (Vec::new(), None) };
                self.kept.insert(id, Kept { handle: a.handle, resource: a.resource, count: a.kept, pages, foreign });
            }
        }
        give_back(a.pages, a.foreign, self.off || !unseen);
    }

    /// Lets a program see a part of its allocation. `at` 0 leaves the place to us.
    pub fn map(&mut self, program: u32, id: u32, offset: u64, bytes: u64, at: u64, write: bool) -> Result<u64> {
        self.map_between(program, id, (offset, bytes), (at, 0, 0), Protect { write, ..Default::default() })
    }

    /// The same with limits for the address, where a `high` of 0 is the end. `at` may
    /// lie in a range that the program has reserved.
    pub fn map_between(
        &mut self, program: u32, id: u32, (offset, bytes): (u64, u64), at: (u64, u64, u64), protect: Protect,
    ) -> Result<u64> {
        self.owned(program, id)?;
        if self.books.allocations[&id].inner {
            return Err(INVALID);
        }
        lowest(at.0)?;
        let Protect { write, execute, driver } = protect;
        let what = What::Memory { allocation: id, offset, write, execute, protection: driver };
        self.make_way(program, at.0, bytes);
        self.with_room(|e| e.place_at(program, id, what, bytes, at))
    }

    /// Addresses for later. `unmap` gives them back, with all that is mapped there.
    pub fn reserve(&mut self, program: u32, bytes: u64, (at, low, high): (u64, u64, u64)) -> Result<u64> {
        self.program(program)?;
        lowest(at)?;
        self.make_way(program, at, bytes);
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let at = if at == 0 { p.space.find(bytes, PAGE, low, high)? } else { at };
        let bytes = memory::up(bytes, PAGE).ok_or(INVALID)?;
        p.space.reserve(at, bytes)?;
        p.keep(at, at + bytes);
        Ok(at)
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
        let aside = p.space.reserved(at, end);
        let inner = self.books.allocations.get(&id).is_some_and(|a| a.inner);
        if p.touches(at, end) && !(inner && p.inside(at, end)) {
            return Err(CONFLICT);
        }
        // In its own range the program may also replace what is there.
        if !inner && !aside && p.keeps(at, end) {
            self.allowed(program, at, end, true)?;
            let mut list = Vec::new();
            let put = self.put(program, (at, end), what, &mut list);
            let ran = self.run(&list, &[]);
            return put.and(ran).map(|_| at);
        }
        if !aside {
            p.space.reserve(at, bytes)?;
        }
        if let Err(why) = p.space.set(at, bytes, what, limit) {
            if !aside {
                p.space.free(at, bytes)?;
            }
            return Err(why.into());
        }
        let shown = self.show_range(program, Range { start: at, size: bytes, what });
        if shown.is_err() && aside {
            // Without tables the range was given back.
            if let Some(p) = self.books.programs.get_mut(&program) {
                let _ = p.space.reserve(at, bytes);
            }
        }
        shown.map(|_| at)
    }

    /// Makes the tables for a range that is in the books already, and shows it.
    pub(super) fn show_range(&mut self, program: u32, range: Range) -> Result<()> {
        let Range { start: at, size: bytes, what } = range;
        let mut list = match self.cover(program, at, at + bytes) {
            Ok(list) => list,
            Err(why) => {
                if let Some(p) = self.books.programs.get_mut(&program) {
                    p.space.free(at, bytes)?;
                }
                return Err(why);
            }
        };
        let place = match what {
            What::Memory { allocation, .. } => self.memory.place(allocation),
            _ => None,
        };
        match paging::view(&mut list, &self.books, Some(program), &range, place) {
            Ok(()) => self.run(&list, &[]),
            Err(_) => Err(self.reset(&[])),
        }
    }

    /// Tables for these addresses, as far as there are none. Returns what the card has
    /// to do before anything is written in there. After an error nothing has changed.
    pub(super) fn cover(&mut self, program: u32, at: u64, end: u64) -> Result<Vec<paging::Operation>> {
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let (room, ground) = (&self.books.tables.programs, &self.ground);
        // One program does not take the tables of all others.
        let (mut used, most) = (p.tables.taken(), room.size() / 4 * 3);
        let made = p.tables.cover(
            at,
            end,
            |b| {
                used += b;
                if used > most {
                    return Err(memory::Error::NoSpace);
                }
                room.take(ground, b)
            },
            |place, b| room.give(place, b),
        )?;
        let list = paging::pointers(&self.books.programs[&program].tables, &made, Some(program), &self.books);
        list.map_err(|_| self.reset(&[]))
    }

    pub fn unmap(&mut self, program: u32, at: u64, bytes: u64) -> Result<()> {
        self.program(program)?;
        // What the driver has there stays.
        let end = at.checked_add(bytes).ok_or(INVALID)?;
        if self.books.programs[&program].touches(at, end) {
            return Err(INVALID);
        }
        let inner = |id: &u32| self.books.allocations[id].inner;
        let theirs = self.books.allocations.keys().filter(|id| inner(id)).flat_map(|id| self.books.uses(*id));
        let fences = self.fence_blocks.values().filter(|b| b.owner == program);
        if fences.into_iter().any(|b| b.at < end && at < b.at + b.bytes) {
            return Err(INVALID);
        }
        if theirs.into_iter().any(|(p, r)| p == program && r.start < end && at < r.start + r.size) {
            return Err(INVALID);
        }
        self.quiet(program);
        self.take_back(program, at, bytes)?;
        if let Some(p) = self.books.programs.get_mut(&program) {
            p.give_up(at, end);
        }
        self.forget_range(program, at, end);
        Ok(())
    }

    /// Whether the card cannot reach what was taken from it. A reset card has
    /// forgotten all addresses, after any other failure nobody knows.
    pub(super) fn unseen(&self, result: &Result<()>) -> bool {
        !self.off && matches!(result, Ok(()) | Err(Error::Lost))
    }

    pub(super) fn take_back(&mut self, program: u32, at: u64, bytes: u64) -> Result<()> {
        self.take_all_back(program, &[(at, bytes)])
    }

    /// The same for many places, with one piece of work for the card
    pub(super) fn take_all_back(&mut self, program: u32, places: &[(u64, u64)]) -> Result<()> {
        if self.off {
            return Err(Error::Off);
        }
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        // One that has only failed is still known to the card.
        if p.lost {
            return Err(Error::Lost);
        }
        let mut old = Vec::new();
        for (i, &(at, bytes)) in places.iter().enumerate() {
            match p.space.free(at, bytes) {
                Ok(ranges) => old.extend(ranges),
                Err(why) if i == 0 => return Err(why.into()),
                // The card still knows those before it.
                Err(_) => return Err(self.reset(&[])),
            }
        }
        // First the pages, then the tables that nobody needs any more.
        let mut list = Vec::new();
        let mut result = Ok(());
        old.retain(|range| {
            matches!(range.what, What::Memory { .. } | What::Computer { .. } | What::Zero { .. } | What::Nothing { protection: 1.. })
        });
        // Neighbours go together.
        old.sort_unstable_by_key(|range| range.start);
        old.iter_mut().for_each(|range| range.what = What::Reserved);
        old.dedup_by(|next, range| {
            let joins = range.start + range.size == next.start;
            range.size += if joins { next.size } else { 0 };
            joins
        });
        for gone in &old {
            result = result.and_then(|_| paging::view(&mut list, &self.books, Some(program), gone, None));
        }
        let mut tables = Vec::new();
        for &(at, _) in places {
            let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
            let (low, high) = p.space.gap(at).ok_or(INVALID)?;
            let (updates, empty) = p.tables.drop_empty(low, high)?;
            tables.extend(empty);
            let below = paging::pointers(&self.books.programs[&program].tables, &updates, Some(program), &self.books);
            result = result.and(below.map(|below| list.extend(below)));
        }
        // The card forgets all of it at the end, before anybody gets the memory.
        let bounds = |(low, high): (u64, u64), o: &paging::Operation| match *o {
            paging::Operation::Flush { start, end, .. } => (low.min(start), high.max(end)),
            _ => (low, high),
        };
        let (start, end) = list.iter().fold((u64::MAX, 0), bounds);
        list.retain(|o| !matches!(o, paging::Operation::Flush { .. }));
        if start < end {
            list.push(paging::Operation::Flush { space: Some(program), start, end });
        }
        let done = match result {
            Ok(()) => self.run(&list, &[]),
            Err(_) => Err(self.reset(&[])),
        };
        // The card has forgotten them now, or was reset.
        tables.into_iter().for_each(|(place, bytes)| self.give(place, bytes));
        done
    }

    /// A program ends, and its contexts are gone. Each fence and each allocation would
    /// need work of the card of its own, and everybody else waits behind that.
    pub(super) fn end_views(&mut self, program: u32) {
        self.quiet(program);
        let Some(p) = self.books.programs.get(&program) else { return };
        let theirs = self.books.allocations.iter().filter(|(_, a)| a.owner == program && !a.inner);
        let mut places: Vec<(u64, u64)> = theirs.flat_map(|(&id, _)| p.space.uses(id).map(|r| (r.start, r.size))).collect();
        places.extend(self.fence_blocks.values().filter(|b| b.owner == program).map(|b| (b.at, b.bytes)));
        if places.is_empty() {
            return;
        }
        let gone = self.take_all_back(program, &places);
        if gone.is_ok() {
            self.end_seen(program);
        } else if !self.off && !self.unseen(&gone) {
            // Their places are in no book any more, so only a reset makes the card forget them.
            let _ = self.reset(&[]);
        }
        // After an error each goes its own way, from a card that was reset or is off.
    }

    /// Brings it to the card. With NoSpace the program has to give something up.
    pub fn want(&mut self, program: u32, id: u32) -> Result<()> {
        self.owned(program, id)?;
        let steps = self.with_room(|e| Ok(e.memory.want(id)?))?;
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

/// The first addresses stay empty for programs, to catch their mistakes. Only the
/// driver may use them. 0 is no wish.
pub(super) fn lowest(at: u64) -> Result<()> {
    if at != 0 && at < STEP { Err(INVALID) } else { Ok(()) }
}

/// An MDL of these pages
fn list_for(bytes: u64, pages: impl Iterator<Item = u64>) -> Option<Vec<u64>> {
    let count = (bytes / PAGE) as usize;
    let mut list = Vec::new();
    list.try_reserve_exact(LIST_HEAD / 8 + count).ok()?;
    // Its length only has two bytes, and drivers do not read it.
    let length = (LIST_HEAD + 8 * count).min(0xfff8) as u64;
    let size = bytes.min(u32::MAX.into());
    list.extend([0, length | u64::from(LOCKED) << 16, 0, 0, 0, size]);
    list.extend(pages.map(|p| p / PAGE));
    Some(list)
}
