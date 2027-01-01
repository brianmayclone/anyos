// SPDX-License-Identifier: MIT
//! Events of programs that are set when fences get there. No thread waits for them.
use super::{books::Sound, Engine, Error, Ground, Result, INVALID, NO_SPACE};
use alloc::{sync::Arc, vec::Vec};

/// Waits of one program, and the fences in all of them
const MOST: usize = 4096;
const MOST_FENCES: usize = 16384;

pub(super) struct Watch {
    program: u32,
    sound: Arc<dyn Sound>,
    any: bool,
    /// Fences that are still to come, with the values that they need
    left: Vec<(u32, u64)>,
    over: bool,
}

/// This fence has, or had, this value.
pub(super) fn reached(watches: &mut [Watch], fence: u32, value: u64) {
    for w in watches.iter_mut().filter(|w| !w.over) {
        let before = w.left.len();
        w.left.retain(|(id, wanted)| *id != fence || value < *wanted);
        w.over = w.left.is_empty() || (w.any && w.left.len() != before);
    }
}

impl<G: Ground> Engine<G> {
    /// Sets the event once when all of these fences have their value, or one if `any`.
    /// What a fence has from now on counts, also if it goes back before anybody looks.
    /// The caller knows whether the program may see them: they can be of another device.
    pub fn watch(&mut self, program: u32, list: Vec<(u32, u64)>, any: bool, sound: Arc<dyn Sound>) -> Result<()> {
        self.program(program)?;
        if list.is_empty() || !list.iter().all(|(id, _)| self.fences.contains_key(id)) {
            return Err(INVALID);
        }
        // So that what the card has written by now counts
        self.compare();
        let now = |id| self.scheduler.fence(id).unwrap_or(0);
        if list.iter().any(|&(id, wanted)| now(id) == u64::MAX && wanted != u64::MAX) {
            return Err(Error::Lost);
        }
        let all = list.len();
        let left: Vec<(u32, u64)> = list.into_iter().filter(|&(id, wanted)| now(id) < wanted).collect();
        if left.is_empty() || (any && left.len() != all) {
            sound.ring();
            return Ok(());
        }
        let own = self.watches.iter().filter(|w| w.program == program);
        let (waits, fences) = own.fold((0, 0), |(n, f), w| (n + 1, f + w.left.len()));
        if waits >= MOST || fences + left.len() > MOST_FENCES {
            return Err(NO_SPACE);
        }
        self.watches.try_reserve(1).map_err(|_| NO_SPACE)?;
        self.watches.push(Watch { program, sound, any, left, over: false });
        Ok(())
    }
    /// The program goes, and so does what it waits for elsewhere.
    pub(super) fn end_own_watches(&mut self, program: u32) {
        self.watches.iter_mut().filter(|w| w.program == program).for_each(|w| w.over = true);
        self.ring_watches();
    }
    /// The fence goes. Whoever waits for it has to wake up and find out.
    pub(super) fn end_watches(&mut self, fence: u32) {
        for w in self.watches.iter_mut().filter(|w| w.left.iter().any(|(id, _)| *id == fence)) {
            w.over = true;
        }
        self.ring_watches();
    }
    /// Those that are over. The values are in the memory of the program by now.
    pub(super) fn ring_watches(&mut self) {
        while let Some(i) = self.watches.iter().position(|w| w.over) {
            // In the order in which they came
            self.watches.remove(i).sound.ring();
        }
    }
}
