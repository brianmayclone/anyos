// SPDX-License-Identifier: MIT
//! What a program sees without asking: the values of its fences, and memory that
//! it has locked. Whoever calls this puts the pages into the program and takes
//! them out again before it gives them back here.
use super::{
    jobs::Wait,
    super::memory::PAGE,
    books::{Block, Fence},
    changes,
    watches,
    history::History,
    Engine, Ground, Pages, Result, CONFLICT, INVALID, NO_SPACE,
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

/// Each takes a page.
const MOST_FENCES: usize = 4096;
/// Pages that the card gets to know at once
const BLOCK: u64 = 16;
/// Pages of fences that are gone, but that older work of the program may still write
const MOST_USED: usize = MOST_FENCES;

/// Where locked memory lies
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Pages of the computer, to be mapped as usual
    Pages(Vec<u64>),
    /// On the card, in one piece. To be mapped as write combining.
    Card { physical: u64, bytes: u64 },
}

impl<G: Ground> Engine<G> {
    /// A fence that the card and the program can read, and the card can raise. The
    /// program must only read it. Returns its number and its address on the card.
    pub fn add_seen_fence(&mut self, program: u32, value: u64) -> Result<(u32, u64)> {
        self.program(program)?;
        if self.fences.values().filter(|f| f.owner == program).count() >= MOST_FENCES {
            return Err(NO_SPACE);
        }
        let (block, index) = self.fence_page_of(program)?;
        let b = self.fence_blocks.get_mut(&block).ok_or(INVALID)?;
        let (page, at) = (b.pages.address() as u64 + index * PAGE, b.at + index * PAGE);
        // SAFETY: the page belongs to the block, and no fence has it now.
        unsafe { (page as *mut u8).write_bytes(0, PAGE as usize) };
        number(page).store(value, Ordering::Release);
        match self.add_fence(value) {
            Ok(id) => {
                self.fences.insert(id, Fence { owner: program, block, index, page, told: value });
                Ok((id, at))
            }
            Err(why) => {
                if let Some(b) = self.fence_blocks.get_mut(&block) {
                    b.free.push(index);
                }
                Err(why)
            }
        }
    }
    /// A page that the card knows already, if there is one. Showing it a new one takes work
    /// of the card, and programs make hundreds of fences when they start.
    fn fence_page_of(&mut self, program: u32) -> Result<(u32, u64)> {
        let free = |e: &mut Self| {
            let own = e.fence_blocks.iter_mut().filter(|(_, b)| b.owner == program);
            own.into_iter().find_map(|(&id, b)| Some((id, b.free.pop()?)))
        };
        if let Some(found) = free(self) {
            return Ok(found);
        }
        // Numbers only grow, so nothing before this one is left.
        let oldest = self.oldest_job(program);
        let mut left = 0;
        for b in self.fence_blocks.values_mut().filter(|b| b.owner == program) {
            let free = &mut b.free;
            b.used.retain(|&(index, since)| {
                let wait = since > oldest;
                if !wait {
                    free.push(index);
                }
                wait
            });
            left += b.used.len();
        }
        if let Some(found) = free(self) {
            return Ok(found);
        }
        if left >= MOST_USED {
            return Err(NO_SPACE);
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(NO_SPACE)?;
        let bytes = BLOCK * PAGE;
        let (pages, at, bytes) = match self.lend_pages(program, bytes, |_| {}) {
            Ok((pages, at)) => (pages, at, bytes),
            Err(NO_SPACE) => {
                let (pages, at) = self.lend_pages(program, PAGE, |_| {})?;
                (pages, at, PAGE)
            }
            Err(why) => return Err(why),
        };
        let free = (1..bytes / PAGE).rev().collect();
        self.fence_blocks.insert(id, Block { owner: program, pages, at, bytes, free, used: Vec::new() });
        Ok((id, 0))
    }
    /// The page whose first eight bytes are its value
    pub fn fence_page(&self, program: u32, id: u32) -> Option<u64> {
        let fence = self.fences.get(&id).filter(|f| f.owner == program)?;
        Some(self.fence_blocks.get(&fence.block)?.pages.physical() + fence.index * PAGE)
    }

    pub(super) fn drop_seen(&mut self, id: u32) {
        if let Some(fence) = self.fences.remove(&id) {
            // Its last value counts for those who wait.
            let _ = self.scheduler.signal(id, number(fence.page).load(Ordering::Acquire));
            if let Some(b) = self.fence_blocks.get_mut(&fence.block) {
                b.used.push((fence.index, self.next_job));
            }
            self.end_watches(id);
        }
    }
    /// All of a program whose addresses the card has forgotten already
    pub(super) fn end_seen(&mut self, program: u32) {
        let own: Vec<u32> = self.fences.iter().filter(|(_, f)| f.owner == program).map(|(&id, _)| id).collect();
        own.into_iter().for_each(|id| self.remove_fence(id));
        self.fence_blocks.retain(|_, b| b.owner != program);
    }
    /// The same for one whose addresses the card still knows. Its fences are gone.
    pub(super) fn end_blocks(&mut self, program: u32) {
        let own: Vec<u32> = self.fence_blocks.iter().filter(|(_, b)| b.owner == program).map(|(&id, _)| id).collect();
        for id in own {
            if let Some(Block { pages, at, bytes, .. }) = self.fence_blocks.remove(&id) {
                self.take_pages(program, pages, at, bytes);
            }
        }
    }
    /// The highest value of all, which says that the card has lost its work
    pub(super) fn end_fences(&mut self) {
        for &id in self.fences.keys() {
            let _ = self.scheduler.signal(id, u64::MAX);
        }
        self.compare();
    }

    /// Brings the values in memory and in the books together. None goes back, even if the
    /// card writes at the same moment, but for those that a program has set back.
    pub(super) fn compare(&mut self) {
        for (&id, fence) in &mut self.fences {
            let Some(known) = self.scheduler.fence(id) else { continue };
            let page = number(fence.page);
            // A card that is gone stays gone.
            if let Some(highest) = self.scheduler.went_back(id).filter(|_| known != u64::MAX) {
                let highest = highest.max(fence.told);
                changes::reached(&mut self.changes, id, highest, &self.scheduler);
                // SAFETY: the page lives as long as the fence.
                unsafe { History::of(fence.page) }.note(highest);
                // What the card has written since the last look is the newer one.
                let now = page.compare_exchange(fence.told, known, Ordering::AcqRel, Ordering::Acquire);
                fence.told = now.map_or_else(|there| there, |_| known);
                let _ = self.scheduler.set(id, fence.told);
                let _ = self.scheduler.went_back(id);
                self.ground.reached(id, highest);
                watches::reached(&mut self.watches, id, highest);
                continue;
            }
            let there = page.fetch_max(known, Ordering::AcqRel);
            if there > known {
                let _ = self.scheduler.signal(id, there);
            }
            let now = there.max(known);
            if now > fence.told {
                self.ground.reached(id, now);
                watches::reached(&mut self.watches, id, now);
            }
            fence.told = now;
        }
        self.ring_watches();
    }

    /// Keeps an allocation where it is, so that the program can look at it. As often
    /// as it is locked it has to be unlocked, also after a reset, and only when the
    /// program does not see it any more. Until then it cannot be removed.
    pub fn lock(&mut self, program: u32, id: u32) -> Result<Seen> {
        self.owned(program, id)?;
        if !self.books.allocations[&id].visible {
            return Err(INVALID);
        }
        // Without a place its pages of the computer count, and it only gets into
        // an aperture from then on. If it has none, it has to be on the card first.
        let bring = self.memory.place(id).is_none() && self.memory.only_on_card(id);
        if bring {
            self.want(program, id)?;
        }
        self.memory.hold(id)?;
        let mut seen = self.look(id);
        if seen.is_err() && !bring && self.memory.place(id).is_some() {
            // The card has no address left in which the processor could see it.
            self.memory.unhold(id)?;
            let moved = self.into_computer(program, id);
            self.memory.hold(id)?;
            seen = moved.and_then(|()| self.look(id));
        }
        if bring {
            self.memory.release(id)?;
        }
        if seen.is_err() {
            let steps = self.memory.unhold(id)?;
            self.steps(&steps)?;
        }
        seen
    }
    /// Its content moves into pages of the computer, and the card goes on with it there.
    fn into_computer(&mut self, program: u32, id: u32) -> Result<()> {
        // An output knows the place of its picture and not the page tables.
        if self.memory.held(id) || self.books.allocations.get(&id).is_none_or(|a| a.physical || a.inner) {
            return Err(CONFLICT);
        }
        self.wait(Wait::Program(program), &[])?;
        self.program(program)?;
        let steps = self.with_room(|e| e.memory.into_aperture(id).map_err(super::Error::from))?;
        self.steps(&steps)
    }
    fn look(&mut self, id: u32) -> Result<Seen> {
        let a = self.books.allocations.get_mut(&id).ok_or(INVALID)?;
        let place = self.memory.place(id).map(|p| (p, &self.books.card.segments[p.segment as usize]));
        match place {
            Some((place, segment)) if !segment.aperture() => {
                if let Some(shown) = a.seen {
                    return Ok(Seen::Card { physical: shown.physical, bytes: a.bytes });
                }
                if !segment.seen_by_processor() && segment.window().is_none() {
                    return Err(CONFLICT);
                }
                let what = (place.segment, place.offset, a.bytes);
                let mut windows = self.windows.borrow_mut();
                let shown = windows.open(&self.ground, self.adapter, &self.books.card, a.handle, what)?;
                // Only the ground knows what belongs to the card.
                if !self.ground.hold(shown.physical, a.bytes) {
                    windows.close(&self.ground, self.adapter, &self.books.card, &shown);
                    return Err(INVALID);
                }
                a.seen = Some(shown);
                Ok(Seen::Card { physical: shown.physical, bytes: a.bytes })
            }
            _ => Ok(Seen::Pages((0..a.list.len()).map_while(|i| a.page(i)).collect())),
        }
    }
    pub fn unlock(&mut self, program: u32, id: u32) -> Result<()> {
        self.books.allocations.get(&id).filter(|a| a.owner == program && !a.inner).ok_or(INVALID)?;
        // Nothing has to happen on the card, because it has not ended.
        self.memory.unhold(id)?;
        if !self.memory.held(id) {
            self.forget_seen(id);
        }
        Ok(())
    }
    pub(super) fn forget_seen(&mut self, id: u32) {
        if let Some(a) = self.books.allocations.get_mut(&id) {
            if let Some(shown) = a.seen.take() {
                self.ground.let_go(shown.physical, a.bytes);
                self.close_shown(&shown);
            }
        }
    }
}

/// Of a page that a block has
fn number<'a>(page: u64) -> &'a AtomicU64 {
    // SAFETY: it is aligned, and nobody keeps it longer than the block is there.
    unsafe { &*(page as *const AtomicU64) }
}
