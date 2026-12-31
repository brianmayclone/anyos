// SPDX-License-Identifier: MIT
//! What a program sees without asking: the values of its fences, and memory that
//! it has locked. Whoever calls this puts the pages into the program and takes
//! them out again before it gives them back here.
use super::{
    super::memory::{space::{Range, What}, PAGE},
    books::Fence,
    Engine, Ground, Pages, Result, CONFLICT, INVALID, NO_SPACE,
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

/// Each takes a page.
const MOST_FENCES: usize = 4096;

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
        let page = self.ground.pages(PAGE).ok_or(NO_SPACE)?;
        number(&page).store(value, Ordering::Release);
        let what = What::Computer { address: page.physical() };
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let at = p.space.find(PAGE, PAGE, 0, 0)?;
        p.space.reserve(at, PAGE)?;
        if let Err(why) = p.space.set(at, PAGE, what, 0) {
            p.space.free(at, PAGE)?;
            return Err(why.into());
        }
        let result = self.show_range(program, Range { start: at, size: PAGE, what });
        let id = result.and_then(|_| self.add_fence(value));
        // The card may see the page even now.
        let fence = Fence { owner: program, page, at };
        match id {
            Ok(id) => {
                self.fences.insert(id, fence);
                Ok((id, at))
            }
            Err(why) => {
                // Without tables the address was given back, and the card never saw it.
                if self.books.programs.get(&program).is_some_and(|p| p.space.at(at).is_some()) {
                    self.end_fence(fence);
                }
                Err(why)
            }
        }
    }
    /// The page whose first eight bytes are its value
    pub fn fence_page(&self, program: u32, id: u32) -> Option<u64> {
        self.fences.get(&id).filter(|f| f.owner == program).map(|f| f.page.physical())
    }

    pub(super) fn drop_seen(&mut self, id: u32) {
        if let Some(fence) = self.fences.remove(&id) {
            // Its last value counts for those who wait.
            let _ = self.scheduler.signal(id, number(&fence.page).load(Ordering::Acquire));
            self.end_fence(fence);
        }
    }
    fn end_fence(&mut self, fence: Fence<G::Pages>) {
        self.quiet(fence.owner);
        let gone = self.take_back(fence.owner, fence.at, PAGE);
        if !self.unseen(&gone) {
            core::mem::forget(fence.page);
        }
    }

    /// The highest value of all, which says that the card has lost its work
    pub(super) fn end_fences(&mut self) {
        for &id in self.fences.keys() {
            let _ = self.scheduler.signal(id, u64::MAX);
        }
        self.compare();
    }

    /// Brings the values in memory and in the books together. None goes back, even
    /// if the card writes at the same moment.
    pub(super) fn compare(&mut self) {
        for (&id, fence) in &self.fences {
            let Some(known) = self.scheduler.fence(id) else { continue };
            let there = number(&fence.page).fetch_max(known, Ordering::AcqRel);
            if there > known {
                let _ = self.scheduler.signal(id, there);
            }
        }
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
        let seen = self.look(id);
        if bring {
            self.memory.release(id)?;
        }
        if seen.is_err() {
            let steps = self.memory.unhold(id)?;
            self.steps(&steps)?;
        }
        seen
    }
    fn look(&mut self, id: u32) -> Result<Seen> {
        let a = self.books.allocations.get_mut(&id).ok_or(INVALID)?;
        let place = self.memory.place(id).map(|p| (p, &self.books.card.segments[p.segment as usize]));
        match place {
            Some((place, segment)) if !segment.aperture() => {
                if !segment.seen_by_processor() {
                    return Err(CONFLICT);
                }
                let physical = segment.cpu.checked_add(place.offset).ok_or(INVALID)?;
                // Only the ground knows what belongs to the card.
                if a.seen.is_none() {
                    if !self.ground.hold(physical, a.bytes) {
                        return Err(INVALID);
                    }
                    a.seen = Some(physical);
                }
                Ok(Seen::Card { physical, bytes: a.bytes })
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
            if let Some(physical) = a.seen.take() {
                self.ground.let_go(physical, a.bytes);
            }
        }
    }
}

fn number(page: &impl Pages) -> &AtomicU64 {
    // It is aligned, and lives as long as the page.
    unsafe { &*(page.address() as *const AtomicU64) }
}
