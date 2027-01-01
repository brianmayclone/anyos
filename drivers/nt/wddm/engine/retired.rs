// SPDX-License-Identifier: MIT
//! Allocations that a program has given up. As in Windows, it does not wait until the card
//! has finished with them: work from before may still use them, also work that has not
//! started yet. They go all at once when nothing of that is left, with one piece of work for
//! the card. Programs that draw give up several for each picture.
use super::{super::memory::space::Range, Engine, Ground, Result, CONFLICT, INVALID, NO_SPACE};
use alloc::vec::Vec;

/// What one program may leave here before it waits for the card after all
const MOST: usize = 512;
const MOST_BYTES: u64 = 256 << 20;

pub(super) struct Retired {
    program: u32,
    id: u32,
    bytes: u64,
    /// The number of the first job after that
    since: u64,
}

impl<G: Ground> Engine<G> {
    /// The program has no name for these any more.
    pub fn retire(&mut self, program: u32, ids: &[u32]) -> Result<()> {
        for &id in ids {
            let a = self.books.allocations.get(&id).filter(|a| a.owner == program && !a.inner && !a.retired);
            let a = a.ok_or(INVALID)?;
            if self.memory.held(id) {
                return Err(CONFLICT);
            }
            // Somebody else has these, or wants their pages back.
            let at_once = a.foreign.is_some() || a.kept != 0 || self.off || self.program(program).is_err();
            let bytes = a.bytes;
            if at_once {
                self.drop_allocation(id);
                continue;
            }
            self.forget_changes(id);
            if let Some(a) = self.books.allocations.get_mut(&id) {
                a.retired = true;
            }
            self.retired.push(Retired { program, id, bytes, since: self.next_job });
        }
        let own = self.retired.iter().filter(|r| r.program == program);
        let (count, bytes) = own.fold((0, 0), |(n, sum), r| (n + 1, sum + r.bytes));
        if count > MOST || bytes > MOST_BYTES {
            self.settle(program);
        }
        Ok(())
    }
    /// The oldest job of a program that has not ended. Numbers only grow.
    pub(super) fn oldest_job(&self, program: u32) -> u64 {
        self.jobs.iter().find(|(_, j)| j.program == program).map_or(u64::MAX, |(&n, _)| n)
    }
    /// Those that no work can use any more
    pub(super) fn bury_ready(&mut self) {
        let mut programs: Vec<u32> = self.retired.iter().map(|r| r.program).collect();
        programs.sort_unstable();
        programs.dedup();
        for program in programs {
            let oldest = self.oldest_job(program);
            self.bury(program, oldest);
        }
    }
    /// Waits for what this program has on the card, and then those go that no work can use.
    /// Work that still waits keeps its memory: for what it waits may come from the program
    /// itself, so nobody can wait for that here.
    pub fn settle(&mut self, program: u32) {
        if self.retired.iter().any(|r| r.program == program) {
            self.quiet(program);
            let oldest = self.oldest_job(program);
            self.bury(program, oldest);
        }
    }
    /// The same for all programs. Whether any went
    pub(super) fn settle_all(&mut self) -> bool {
        let before = self.retired.len();
        let mut programs: Vec<u32> = self.retired.iter().map(|r| r.program).collect();
        programs.sort_unstable();
        programs.dedup();
        programs.into_iter().for_each(|program| self.settle(program));
        self.retired.len() < before
    }
    /// Once more without those, if there was no room with them
    pub(super) fn with_room<T>(&mut self, mut what: impl FnMut(&mut Self) -> Result<T>) -> Result<T> {
        match what(self) {
            Err(why) if why == NO_SPACE && self.settle_all() => what(self),
            result => result,
        }
    }
    /// Before something gets these addresses, which one of them may still have. If older work
    /// waits for it, they stay taken, and the program hears that.
    pub(super) fn make_way(&mut self, program: u32, at: u64, bytes: u64) {
        let end = at.saturating_add(bytes);
        let inside = |r: &Range| r.start < end && at < r.start + r.size;
        let space = self.books.programs.get(&program).map(|p| &p.space);
        let own = self.retired.iter().filter(|r| r.program == program);
        if at != 0 && own.into_iter().any(|r| space.is_some_and(|s| s.uses(r.id).any(inside))) {
            self.settle(program);
        }
    }
    /// The program ends, and all it has goes another way.
    pub(super) fn forget_retired(&mut self, program: u32) {
        self.retired.retain(|r| r.program != program);
    }
    fn bury(&mut self, program: u32, oldest: u64) {
        let mut ids = Vec::new();
        self.retired.retain(|r| {
            let goes = r.program == program && r.since <= oldest;
            if goes {
                ids.push(r.id);
            }
            !goes
        });
        // One may be gone with its program.
        ids.retain(|id| self.books.allocations.contains_key(id));
        let Some(p) = self.books.programs.get(&program).filter(|_| !ids.is_empty()) else { return };
        let places: Vec<(u64, u64)> = ids.iter().flat_map(|id| p.space.uses(*id)).map(|r| (r.start, r.size)).collect();
        let gone = if places.is_empty() { Ok(()) } else { self.take_all_back(program, &places) };
        if gone.is_err() {
            if !self.off && !self.unseen(&gone) {
                // Their places are in no book any more, so only a reset makes the card forget them.
                let _ = self.reset(&[]);
            }
            // The card was reset or is off. Each goes its own way then.
            return ids.into_iter().for_each(|id| self.drop_allocation(id));
        }
        if let Some(p) = self.books.programs.get_mut(&program) {
            for (at, bytes) in places {
                // The program has reserved these addresses, so they stay with it.
                if p.keeps(at, at + bytes) {
                    let _ = p.space.reserve(at, bytes);
                }
            }
        }
        ids.into_iter().for_each(|id| self.end_allocation(id, program, true));
    }
}
