// SPDX-License-Identifier: MIT
//! Addresses without memory, and changes of addresses that wait for work.
//!
//! All that is mapped here is in the same books as what `memory.rs` maps, so an
//! allocation that goes is taken out of the page tables wherever it is seen, and the
//! card forgets it before anybody else gets the memory.
use super::{
    super::{
        change::Change,
        memory::{
            abi::can,
            paging::{self, Operation},
            space::{Range, What},
            PAGE,
        },
        schedule::{self, Scheduler},
    },
    memory::lowest,
    Engine, Error, Ground, Outcome, Result, CONFLICT, INVALID,
};
use alloc::{collections::VecDeque, vec, vec::Vec};

/// Calls of one program that may stand in line, as in Windows
const WAITING: usize = 128;
/// Pieces that one call may map, also with copies
const PIECES: u64 = 4096;
/// Bytes that one call may change, 32768 page tables in most cards. Where memory only
/// goes, it costs no more than it did when it came.
const REACH: u64 = 64 << 30;
/// Pieces that one call may look at where it changes something. There are never more
/// than 65536 in one program.
const SEEN: usize = 1 << 18;
/// So many operations are done at once, and not only when the list ends.
const ENOUGH: usize = 4096;
/// STATUS_NOT_SUPPORTED
const UNKNOWN: Error = Error::Driver(0xc000_00bb);

/// Changes that stand in line behind the work of a context
pub(super) struct Waiting {
    program: u32,
    context: u32,
    /// Raised to one more than `value` afterwards
    fence: u32,
    value: u64,
    wait: bool,
    list: Vec<Change>,
}

/// What one call may still cost
struct Left {
    pieces: u64,
    bytes: u64,
    seen: usize,
}

impl<G: Ground> Engine<G> {
    /// Work that waits, and for what, for tests. The same twice in a row: it is stuck.
    #[cfg(feature = "display-real-card-test")]
    pub fn stands(&self) -> Vec<alloc::string::String> {
        let mut all = Vec::new();
        for (context, node, item, now, behind) in self.scheduler.stands() {
            let program = self.books.programs.iter().find(|(_, p)| p.contexts.contains_key(&context)).map(|(id, _)| *id);
            all.push(alloc::format!("context {context} of program {program:?} on node {node} stands at {item:?}, now {now:?}, {behind} in line"));
        }
        for r in &self.running {
            all.push(alloc::format!("node {} works, job {}", r.1, r.3));
        }
        for w in &self.changes {
            let now = self.scheduler.fence(w.fence);
            all.push(alloc::format!("a change of addresses of program {} waits for fence {} to be {}, now {now:?}", w.program, w.fence, w.value));
        }
        all
    }
    /// Addresses without memory. `at` is free, or the program has it already.
    pub fn set_aside(&mut self, program: u32, bytes: u64, at: (u64, u64, u64), zero: bool, protection: u64) -> Result<u64> {
        self.program(program)?;
        self.can_clear(zero)?;
        lowest(at.0)?;
        let what = if zero { What::Zero { protection } } else { What::Nothing { protection } };
        let end = at.0.checked_add(bytes).ok_or(INVALID)?;
        let p = &self.books.programs[&program];
        let (start, new) = if at.0 != 0 && p.space.taken(at.0, end) {
            self.allowed(program, at.0, end, false)?;
            (at.0, false)
        } else {
            (self.reserve(program, bytes, at)?, true)
        };
        let end = start + bytes;
        let mut list = Vec::new();
        let put = self.put(program, (start, end), what, &mut list);
        let ran = self.run(&list, &[]);
        if let Err(why) = put.and(ran) {
            if new {
                let _ = self.unmap(program, start, bytes);
            }
            return Err(why);
        }
        if let Some(p) = self.books.programs.get_mut(&program) {
            p.keep(start, end);
        }
        Ok(start)
    }

    /// All of `list` is checked now, and has its page tables. It is done one after the
    /// other, when the fence has its value and earlier changes of this context are done.
    pub fn change(
        &mut self, program: u32, context: u32, (fence, value, wait): (u32, u64, bool), list: Vec<Change>,
    ) -> Result<()> {
        self.program(program)?.contexts.get(&context).ok_or(INVALID)?;
        self.fences.get(&fence).filter(|f| f.owner == program).ok_or(INVALID)?;
        // The highest value says that the card is lost.
        if value >= u64::MAX - 1 {
            return Err(INVALID);
        }
        if self.changes.iter().filter(|w| w.program == program).count() >= WAITING {
            return Err(Error::Schedule(schedule::Error::Full));
        }
        let mut left = Left { pieces: PIECES, bytes: REACH, seen: SEEN };
        for change in &list {
            self.cost(program, change, &mut left)?;
            let (at, bytes) = match *change {
                Change::Map { at, bytes, allocation, offset, size, .. } => {
                    self.fits(program, allocation, offset, size)?;
                    (at, bytes)
                }
                Change::Clear { at, bytes, zero } => {
                    self.can_clear(zero)?;
                    (at, bytes)
                }
                Change::Copy { from, at, bytes } => {
                    self.allowed(program, from, from.checked_add(bytes).ok_or(INVALID)?, true)?;
                    (at, bytes)
                }
            };
            self.allowed(program, at, at.checked_add(bytes).ok_or(INVALID)?, true)?;
        }
        // Later there is nobody to tell that the memory for tables is used up.
        let mut tables = Vec::new();
        let made = list.iter().try_for_each(|change| {
            let (Change::Map { at, bytes, .. } | Change::Clear { at, bytes, zero: true } | Change::Copy { at, bytes, .. }) = *change
            else {
                return Ok(());
            };
            self.cover(program, at, at + bytes).map(|new| tables.extend(new))
        });
        self.run(&tables, &[])?;
        made?;
        self.changes.try_reserve(1).map_err(|_| super::NO_SPACE)?;
        self.changes.push_back(Waiting { program, context, fence, value, wait, list });
        self.turn();
        Ok(())
    }

    /// Does the first changes whose turn has come. False: there are none.
    pub(super) fn change_next(&mut self) -> bool {
        let mut behind: Vec<u32> = Vec::new();
        let scheduler = &self.scheduler;
        let next = self.changes.iter().position(|w| {
            // Who waits for a fence that is gone goes on, as in the queues.
            let ready = !w.wait || scheduler.fence(w.fence).is_none_or(|now| now >= w.value);
            let first = !behind.contains(&w.context);
            behind.push(w.context);
            first && ready
        });
        let Some(w) = next.and_then(|i| self.changes.remove(i)) else { return false };
        let mut list = Vec::new();
        let mut left = Left { pieces: PIECES, bytes: REACH, seen: SEEN };
        let mut last = None;
        let done = w.list.iter().try_for_each(|change| {
            last = Some(*change);
            // Earlier changes may have cut what this one copies.
            self.cost(w.program, change, &mut left)?;
            self.apply(w.program, *change, &mut list)?;
            if list.len() < ENOUGH { Ok(()) } else { self.run(&core::mem::take(&mut list), &[]) }
        });
        // What is in the books has to be on the card, also if a later one failed.
        let ran = self.run(&list, &[]);
        match done.and(ran) {
            Ok(()) => drop(self.signal(w.fence, w.value + 1)),
            // It is not told that all is well, and nobody waits for it for ever.
            Err(_why) => {
                #[cfg(not(test))]
                crate::serial_println!(
                    "NT display: {:?} at {:x?}, one of {}, {} pieces, {:#x} bytes and {} looks left",
                    _why, last, w.list.len(), left.pieces, left.bytes, left.seen
                );
                self.lose(w.program)
            }
        }
        true
    }
    fn lose(&mut self, program: u32) {
        #[cfg(not(test))]
        crate::serial_println!("NT display: a program is lost, because its addresses could not be changed");
        if let Some(p) = self.books.programs.get_mut(&program) {
            // Not `lost`: its memory has to leave the page tables as always.
            p.failed = true;
            // Its work must not go on with addresses that are not what it wanted.
            let contexts: Vec<u32> = p.contexts.keys().copied().collect();
            for job in contexts.into_iter().flat_map(|c| self.scheduler.lose(c)).collect::<Vec<_>>() {
                self.finish(job, Outcome::Lost);
            }
        }
        self.changes.retain(|w| w.program != program);
        for (&id, _) in self.fences.iter().filter(|(_, f)| f.owner == program) {
            let _ = self.scheduler.signal(id, u64::MAX);
        }
        self.compare();
        self.ring_all(Some(program));
    }

    /// Takes what this change costs from what is left. Stops as soon as it is too much.
    fn cost(&self, program: u32, change: &Change, left: &mut Left) -> Result<()> {
        let (Change::Map { at, bytes, .. } | Change::Clear { at, bytes, .. } | Change::Copy { at, bytes, .. }) = *change;
        let there = self.books.programs.get(&program).ok_or(INVALID)?.space.parts(at, at.checked_add(bytes).ok_or(INVALID)?);
        left.seen = left.seen.checked_sub(there.take(left.seen + 1).count()).ok_or(INVALID)?;
        let (pieces, bytes) = match *change {
            Change::Map { bytes, size, .. } => (bytes.checked_div(size).ok_or(INVALID)?, bytes),
            Change::Clear { bytes, zero, .. } => (1, if zero { bytes } else { 0 }),
            Change::Copy { from, bytes, .. } => {
                let end = from.checked_add(bytes).ok_or(INVALID)?;
                let parts = self.books.programs.get(&program).ok_or(INVALID)?.space.parts(from, end);
                (parts.take(left.pieces as usize + 1).count() as u64, bytes)
            }
        };
        left.pieces = left.pieces.checked_sub(pieces).ok_or(INVALID)?;
        left.bytes = left.bytes.checked_sub(bytes).ok_or(INVALID)?;
        Ok(())
    }

    fn apply(&mut self, program: u32, change: Change, list: &mut Vec<Operation>) -> Result<()> {
        match change {
            Change::Map { at, bytes, allocation, offset, size, write, execute, protection } => {
                self.fits(program, allocation, offset, size)?;
                self.allowed(program, at, at + bytes, true)?;
                let what = What::Memory { allocation, offset, write, execute, protection };
                (0..bytes / size).try_for_each(|i| self.put(program, (at + i * size, at + (i + 1) * size), what, list))
            }
            Change::Clear { at, bytes, zero } => {
                self.allowed(program, at, at + bytes, true)?;
                let what = if zero { What::Zero { protection: 0 } } else { What::Nothing { protection: 0 } };
                self.put(program, (at, at + bytes), what, list)
            }
            Change::Copy { from, at, bytes } => {
                self.allowed(program, from, from + bytes, true)?;
                self.allowed(program, at, at + bytes, true)?;
                // All of it first, because both may overlap
                let parts = self.books.programs.get(&program).ok_or(INVALID)?.space.parts(from, from + bytes);
                let parts: Vec<Range> = parts.collect();
                parts.into_iter().try_for_each(|r| {
                    let start = r.start - from + at;
                    let what = if r.what == What::Reserved { What::Nothing { protection: 0 } } else { r.what };
                    self.put(program, (start, start + r.size), what, list)
                })
            }
        }
    }

    /// Changes what is at addresses that are taken. `list` gets what the card has to do,
    /// and has to run in any case.
    pub(super) fn put(&mut self, program: u32, (at, end): (u64, u64), what: What, list: &mut Vec<Operation>) -> Result<()> {
        let (mut limit, mut place) = (0, None);
        if let What::Memory { allocation, .. } = what {
            limit = self.memory.size(allocation).ok_or(INVALID)?;
            place = self.memory.place(allocation);
        }
        if what == (What::Nothing { protection: 0 }) {
            // Only what the page tables say now has to go. Elsewhere there may be none.
            let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
            let said = |r: &Range| !matches!(r.what, What::Reserved | What::Nothing { protection: 0 });
            let old: Vec<Range> = p.space.parts(at, end).filter(said).collect();
            p.space.set(at, end - at, what, 0)?;
            let gone = old.into_iter().try_for_each(|r| paging::view(list, &self.books, Some(program), &Range { what, ..r }, None));
            return gone.map_err(|_| self.reset(&[]));
        }
        list.extend(self.cover(program, at, end)?);
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        p.space.set(at, end - at, what, limit)?;
        let range = Range { start: at, size: end - at, what };
        paging::view(list, &self.books, Some(program), &range, place).map_err(|_| self.reset(&[]))
    }

    /// An allocation of its own, as far as this
    fn fits(&self, program: u32, allocation: u32, offset: u64, size: u64) -> Result<()> {
        self.owned(program, allocation)?;
        let bytes = self.memory.size(allocation).filter(|_| !self.books.allocations[&allocation].inner).ok_or(INVALID)?;
        let whole = offset % PAGE == 0 && size % PAGE == 0;
        if whole && offset.checked_add(size).is_some_and(|end| end <= bytes) { Ok(()) } else { Err(INVALID) }
    }
    fn can_clear(&self, zero: bool) -> Result<()> {
        if zero && self.books.card.mmu.flags & can::ZERO == 0 { Err(UNKNOWN) } else { Ok(()) }
    }
    /// Whether the program may change all of this: it has it without a gap, and nothing
    /// of the driver or the system is there. `reserved`: it was reserved before.
    pub(super) fn allowed(&self, program: u32, at: u64, end: u64, reserved: bool) -> Result<()> {
        let p = self.program(program)?;
        if at % PAGE != 0 || end % PAGE != 0 || at >= end || p.touches(at, end) {
            return Err(INVALID);
        }
        if if reserved { !p.keeps(at, end) } else { !p.space.covered(at, end) } {
            return Err(CONFLICT);
        }
        let own = |r: &Range| match r.what {
            What::Memory { allocation, .. } => self.books.allocations.get(&allocation).is_some_and(|a| !a.inner),
            What::Computer { .. } => false,
            _ => true,
        };
        if p.space.parts(at, end).all(|r| own(&r)) { Ok(()) } else { Err(INVALID) }
    }

    /// The allocation goes, and with it what is still to be mapped of it.
    pub(super) fn forget_changes(&mut self, gone: u32) {
        for change in self.changes.iter_mut().flat_map(|w| w.list.iter_mut()) {
            if let Change::Map { at, bytes, allocation, .. } = *change {
                if allocation == gone {
                    *change = Change::Clear { at, bytes, zero: false };
                }
            }
        }
    }
    /// The program gives these addresses back. As in Windows, what was still to be done with
    /// them is left out, and the fence gets its value all the same. They may belong to
    /// something new before the turn of the change comes. What is beside them stays, but
    /// not of a copy: in parts it could read what it has written itself.
    pub(super) fn forget_range(&mut self, program: u32, at: u64, end: u64) {
        let meets = |start: u64, bytes: u64| start < end && at < start + bytes;
        for w in self.changes.iter_mut().filter(|w| w.program == program) {
            let all = core::mem::take(&mut w.list).into_iter();
            w.list = all.flat_map(|change| match change {
                Change::Map { at: a, bytes, .. } | Change::Clear { at: a, bytes, .. } if meets(a, bytes) => beside(change, at, end),
                Change::Copy { from, at, bytes } if meets(from, bytes) || meets(at, bytes) => Vec::new(),
                _ => vec![change],
            }).collect();
        }
    }
    pub(super) fn end_changes(&mut self, context: u32) {
        self.changes.retain(|w| w.context != context);
    }
}

/// What is left of a change without the addresses from `low` to `high`
fn beside(change: Change, low: u64, high: u64) -> Vec<Change> {
    match change {
        Change::Clear { at, bytes, zero } => {
            let parts = [(at, low.max(at)), (high.min(at + bytes), at + bytes)];
            parts.into_iter().filter(|(a, b)| a < b).map(|(a, b)| Change::Clear { at: a, bytes: b - a, zero }).collect()
        }
        Change::Map { at, bytes, allocation, offset, size, write, execute, protection } => {
            // The same memory comes again every `size` bytes, so a cut may go through one of them.
            let part = |a: u64, b: u64, offset, size| {
                (a < b).then_some(Change::Map { at: a, bytes: b - a, allocation, offset, size, write, execute, protection })
            };
            let (low, high, end) = (low.max(at), high.min(at + bytes), at + bytes);
            let (left, right) = (low - (low - at) % size, (high + (size - (high - at) % size) % size));
            [
                part(at, left, offset, size),
                part(left, low, offset, low - left),
                part(high, right, offset + size - (right - high), right - high),
                part(right, end, offset, size),
            ].into_iter().flatten().collect()
        }
        Change::Copy { .. } => Vec::new(),
    }
}

/// A fence had this value and goes back now. Changes that stood at a wait for it go on.
pub(super) fn reached(changes: &mut VecDeque<Waiting>, fence: u32, highest: u64, scheduler: &Scheduler) {
    let mut held: Vec<u32> = Vec::new();
    for w in changes {
        if held.contains(&w.context) {
            continue;
        }
        if w.fence == fence && highest >= w.value {
            w.wait = false;
        }
        if w.wait && scheduler.fence(w.fence).is_some_and(|now| now < w.value) {
            held.push(w.context);
        }
    }
}
