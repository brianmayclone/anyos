// SPDX-License-Identifier: MIT
//! What a program sees without asking: the values of its fences, and memory that
//! it has locked. Whoever calls this puts the pages into the program and takes
//! them out again before it gives them back here.
use super::{
    super::memory::PAGE,
    books::Fence,
    changes,
    watches,
    history::History,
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
        let (page, at) = self.lend_pages(program, PAGE, |page| number(page).store(value, Ordering::Release))?;
        match self.add_fence(value) {
            Ok(id) => {
                self.fences.insert(id, Fence { owner: program, page, at, told: value });
                Ok((id, at))
            }
            Err(why) => {
                self.take_pages(program, page, at, PAGE);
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
            self.take_pages(fence.owner, fence.page, fence.at, PAGE);
            self.end_watches(id);
        }
    }
    /// All of a program whose addresses the card has forgotten already
    pub(super) fn end_seen(&mut self, program: u32) {
        let own: Vec<u32> = self.fences.iter().filter(|(_, f)| f.owner == program).map(|(&id, _)| id).collect();
        for id in own {
            if let Some(fence) = self.fences.remove(&id) {
                let _ = self.scheduler.signal(id, number(&fence.page).load(Ordering::Acquire));
                self.end_watches(id);
            }
            self.scheduler.remove_fence(id);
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
            let page = number(&fence.page);
            // A card that is gone stays gone.
            if let Some(highest) = self.scheduler.went_back(id).filter(|_| known != u64::MAX) {
                let highest = highest.max(fence.told);
                changes::reached(&mut self.changes, id, highest, &self.scheduler);
                // SAFETY: the page lives as long as the fence.
                unsafe { History::of(fence.page.address() as u64) }.note(highest);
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

fn number(page: &impl Pages) -> &AtomicU64 {
    // It is aligned, and lives as long as the page.
    unsafe { &*(page.address() as *const AtomicU64) }
}
