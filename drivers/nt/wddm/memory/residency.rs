// SPDX-License-Identifier: MIT
//! Which allocation lies where, and which one has to leave when the card is full.
//!
//! What has to happen comes back as steps, for the one paging queue of the card
//! and strictly in this order. Memory that one step empties may be the target of
//! a later one, so no step may overtake another.
use super::{heap::Heap, tables::Place, Error, Result};
use alloc::{collections::BTreeMap, vec::Vec};

pub struct Segment {
    pub heap: Heap,
    /// Shows memory of the computer to the card, without memory of its own.
    pub aperture: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Make every address of it invalid and let the card forget them. Only then
    /// may its memory change, or another process could see it.
    Hide { allocation: u32 },
    /// Copy it from the card to the memory of the computer.
    Save { allocation: u32, from: Place },
    /// New memory must not show what somebody else left there.
    Clear { allocation: u32, to: Place },
    Load { allocation: u32, to: Place },
    /// Its pages appear in, or leave, an aperture.
    Attach { allocation: u32, to: Place },
    Detach { allocation: u32, from: Place },
    /// Point its addresses to the new place.
    Show { allocation: u32, at: Place },
    /// Nothing uses it any more. Its pages of the computer can go.
    Gone { allocation: u32 },
}

struct Allocation {
    size: u64,
    align: u64,
    /// Segments that the driver allows, the best one first.
    segments: Vec<u32>,
    place: Option<Place>,
    /// The memory of the computer has its content.
    saved: bool,
    /// How often devices asked for it to stay on the card.
    wanted: u32,
    /// Somebody looks at its memory directly, so it may not move.
    held: u32,
    /// Its room before a reset. Whoever still looks there must not see others.
    old: Option<Place>,
    ended: bool,
    used: u64,
}

pub struct Memory {
    segments: Vec<Segment>,
    allocations: BTreeMap<u32, Allocation>,
    next: u32,
    clock: u64,
}

impl Memory {
    pub fn new(segments: Vec<Segment>) -> Self {
        Self { segments, allocations: BTreeMap::new(), next: 1, clock: 0 }
    }

    pub fn create(&mut self, size: u64, align: u64, segments: &[u32]) -> Result<u32> {
        let known = |&s: &u32| self.segments.get(s as usize).is_some_and(|s| size <= s.heap.size());
        if size == 0 || !align.is_power_of_two() || !segments.iter().any(known) {
            return Err(Error::Invalid);
        }
        let segments = segments.iter().copied().filter(|s| known(s)).collect();
        let id = self.next;
        self.next = id.checked_add(1).ok_or(Error::NoSpace)?;
        let allocation = Allocation {
            size, align, segments, place: None, saved: false, wanted: 0, held: 0, old: None, ended: false, used: 0,
        };
        self.allocations.insert(id, allocation);
        Ok(id)
    }

    /// How much of it a program may map.
    pub fn size(&self, id: u32) -> Option<u64> {
        self.allocations.get(&id).filter(|a| !a.ended).map(|a| a.size)
    }

    /// While its pages are looked at it could not get there.
    pub fn only_on_card(&self, id: u32) -> bool {
        let all = |a: &Allocation| a.segments.iter().all(|s| !self.segments[*s as usize].aperture);
        self.allocations.get(&id).is_some_and(all)
    }

    pub fn held(&self, id: u32) -> bool {
        self.allocations.get(&id).is_some_and(|a| a.held != 0)
    }

    pub fn place(&self, id: u32) -> Option<Place> {
        self.allocations.get(&id)?.place
    }

    /// Asks for it to be on the card, once more. If there is no room, nothing
    /// changes, and the caller asks the programs to give something up.
    pub fn want(&mut self, id: u32) -> Result<Vec<Step>> {
        let a = self.live(id)?;
        let count = a.wanted.checked_add(1).ok_or(Error::Invalid)?;
        let steps = if a.place.is_none() { self.bring(id)? } else { Vec::new() };
        self.clock += 1;
        let used = self.clock;
        let a = self.live(id)?;
        (a.wanted, a.used) = (count, used);
        Ok(steps)
    }

    /// The same after a reset, for what has to come back exactly where it was. Before all
    /// others: memory that somebody still looks at may leave a smaller gap that fits better.
    pub fn want_again(&mut self, id: u32, place: Place) -> Result<()> {
        let a = self.live(id)?;
        let count = a.wanted.checked_add(1).ok_or(Error::Invalid)?;
        if a.place.is_some() || !a.segments.contains(&place.segment) {
            return Err(Error::Conflict);
        }
        let size = a.size;
        self.segments[place.segment as usize].heap.claim(place.offset, size)?;
        self.clock += 1;
        let used = self.clock;
        let a = self.live(id)?;
        (a.place, a.wanted, a.used) = (Some(place), count, used);
        Ok(())
    }

    /// Takes one request back. It stays where it is until the room is needed.
    /// Only after the card has finished all work that uses it, as with `end`.
    pub fn release(&mut self, id: u32) -> Result<()> {
        self.clock += 1;
        let used = self.clock;
        let a = self.live(id)?;
        a.wanted = a.wanted.checked_sub(1).ok_or(Error::Conflict)?;
        a.used = used;
        Ok(())
    }

    /// Keeps it where it is, for memory that a program or the desktop looks at.
    pub fn hold(&mut self, id: u32) -> Result<()> {
        let a = self.live(id)?;
        a.held = a.held.checked_add(1).ok_or(Error::Invalid)?;
        // Who looks at it now writes to its pages of the computer. They come along later.
        a.saved |= a.place.is_none();
        Ok(())
    }

    /// The last one lets go of an allocation that has ended: now it leaves.
    pub fn unhold(&mut self, id: u32) -> Result<Vec<Step>> {
        let a = self.allocations.get_mut(&id).ok_or(Error::Invalid)?;
        a.held = a.held.checked_sub(1).ok_or(Error::Conflict)?;
        if a.held == 0 {
            if let Some(old) = a.old.take() {
                let done = self.segments[old.segment as usize].heap.give(old.offset, a.size);
                debug_assert!(done.is_ok());
            }
        }
        Ok(if a.ended && a.held == 0 { self.remove(id) } else { Vec::new() })
    }

    /// From the card into an aperture, with its content, for somebody who wants to look at
    /// it and cannot do so on the card. Whoever asked for it still has it. Only after the
    /// card has finished all work that uses it.
    pub fn into_aperture(&mut self, id: u32) -> Result<Vec<Step>> {
        let a = self.live(id)?;
        let (size, align, from) = (a.size, a.align, a.place.ok_or(Error::Conflict)?);
        if a.held != 0 {
            return Err(Error::Conflict);
        }
        let wished = a.segments.clone();
        let aperture = |s: &u32| self.segments[*s as usize].aperture;
        if aperture(&from.segment) {
            return Err(Error::Conflict);
        }
        let wished: Vec<u32> = wished.into_iter().filter(aperture).collect();
        let (to, mut steps) = wished.iter().find_map(|&s| self.make_room(s, size, align)).ok_or(Error::NoSpace)?;
        steps.extend(self.leave(id, true));
        let done = self.segments[from.segment as usize].heap.give(from.offset, size);
        debug_assert!(done.is_ok());
        steps.push(Step::Attach { allocation: id, to });
        steps.push(Step::Show { allocation: id, at: to });
        self.live(id)?.place = Some(to);
        Ok(steps)
    }

    /// No new use from now on. Whoever still holds it keeps the memory. Work that
    /// is still on the card counts as a holder: `hold` before, `unhold` after it.
    pub fn end(&mut self, id: u32) -> Result<Vec<Step>> {
        let a = self.live(id)?;
        (a.ended, a.wanted) = (true, 0);
        Ok(if a.held == 0 { self.remove(id) } else { Vec::new() })
    }

    /// The card was reset and has lost everything. Returns what is lost for good.
    /// The room of held ones on the card stays theirs until they are let go.
    /// An older copy of these in the memory of the computer is out of date: the
    /// caller has to empty it, because an aperture would show it again.
    ///
    /// `open`: the steps that the card had not finished, in part or at all. What
    /// was to be saved is lost as well. `Gone` among them still has to be done.
    pub fn forget(&mut self, open: &[Step]) -> Vec<u32> {
        let mut lost = Vec::new();
        for (&id, a) in &mut self.allocations {
            a.wanted = 0;
            let Some(place) = a.place.take() else { continue };
            let segment = &mut self.segments[place.segment as usize];
            if a.held != 0 && !segment.aperture {
                a.old = Some(place);
            } else {
                let done = segment.heap.give(place.offset, a.size);
                debug_assert!(done.is_ok());
            }
            a.saved = segment.aperture;
            if !a.saved {
                lost.push(id);
            }
        }
        for step in open {
            let Step::Save { allocation, .. } = *step else { continue };
            let Some(a) = self.allocations.get_mut(&allocation) else { continue };
            a.saved = false;
            if !lost.contains(&allocation) {
                lost.push(allocation);
            }
        }
        lost
    }

    fn live(&mut self, id: u32) -> Result<&mut Allocation> {
        self.allocations.get_mut(&id).filter(|a| !a.ended).ok_or(Error::Invalid)
    }

    fn bring(&mut self, id: u32) -> Result<Vec<Step>> {
        let a = &self.allocations[&id];
        let (size, align, saved) = (a.size, a.align, a.saved);
        // Whoever looks at its pages of the computer must go on seeing them.
        let stays = |s: &u32| a.held == 0 || self.segments[*s as usize].aperture;
        let wished: Vec<u32> = a.segments.iter().copied().filter(stays).collect();
        // Free room anywhere is better than sending something away.
        let free = wished.iter().find_map(|&segment| {
            let offset = self.segments[segment as usize].heap.take(size, align).ok()?;
            Some((Place { segment, offset }, Vec::new()))
        });
        let (place, mut steps) = match free {
            Some(found) => found,
            None => wished.iter().find_map(|&s| self.make_room(s, size, align)).ok_or(Error::NoSpace)?,
        };
        let to = place;
        steps.push(match (self.segments[place.segment as usize].aperture, saved) {
            // Pages of the computer are cleared when they are made.
            (true, _) => Step::Attach { allocation: id, to },
            (false, true) => Step::Load { allocation: id, to },
            (false, false) => Step::Clear { allocation: id, to },
        });
        steps.push(Step::Show { allocation: id, at: place });
        if let Some(a) = self.allocations.get_mut(&id) {
            a.place = Some(place);
        }
        Ok(steps)
    }

    /// Sends away what nobody asks for, the longest unused first.
    fn make_room(&mut self, segment: u32, size: u64, align: u64) -> Option<(Place, Vec<Step>)> {
        let mut idle: Vec<(u64, u32, u64, u64)> = self
            .allocations
            .iter()
            .filter(|(_, a)| a.wanted == 0 && a.held == 0)
            .filter_map(|(&id, a)| Some((a.used, id, a.place.filter(|p| p.segment == segment)?.offset, a.size)))
            .collect();
        idle.sort_unstable();
        let heap = &mut self.segments[segment as usize].heap;
        let mut count = 0;
        let found = loop {
            if let Ok(offset) = heap.take(size, align) {
                break Some(offset);
            }
            let Some(&(_, _, at, size)) = idle.get(count) else { break None };
            let done = heap.give(at, size);
            debug_assert!(done.is_ok());
            count += 1;
        };
        let Some(offset) = found else {
            for &(_, _, at, size) in &idle {
                let done = heap.claim(at, size);
                debug_assert!(done.is_ok());
            }
            return None;
        };
        let mut steps = Vec::new();
        for &(_, id, ..) in &idle[..count] {
            steps.extend(self.leave(id, true));
        }
        Some((Place { segment, offset }, steps))
    }

    /// The steps for leaving the card. Its room in the heap is the caller's.
    fn leave(&mut self, id: u32, save: bool) -> Vec<Step> {
        let mut steps = Vec::new();
        let Some(a) = self.allocations.get_mut(&id) else { return steps };
        let Some(from) = a.place.take() else { return steps };
        steps.push(Step::Hide { allocation: id });
        if self.segments[from.segment as usize].aperture {
            steps.push(Step::Detach { allocation: id, from });
        } else if save {
            steps.push(Step::Save { allocation: id, from });
        }
        a.saved = true;
        steps
    }

    fn remove(&mut self, id: u32) -> Vec<Step> {
        let a = &self.allocations[&id];
        if let Some(place) = a.place {
            let done = self.segments[place.segment as usize].heap.give(place.offset, a.size);
            debug_assert!(done.is_ok());
        }
        let mut steps = self.leave(id, false);
        self.allocations.remove(&id);
        steps.push(Step::Gone { allocation: id });
        steps
    }
}
