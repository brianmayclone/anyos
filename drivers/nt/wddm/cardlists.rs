// SPDX-License-Identifier: MIT
//! Memory lists that drivers have named for their cards (`DxgkCbMapMdlToIoMmu`). Only
//! numbers, so that it can be tested alone. A mark is never used twice, and nobody looks
//! at the list behind it: the driver may have freed that in the meantime.
use alloc::vec::Vec;

/// More than this at once is an error of the driver.
pub const MOST: usize = 4096;

pub struct Marks {
    last: u64,
    open: Vec<(u64, u64)>,
}
impl Marks {
    pub const fn new() -> Self {
        Self { last: 0, open: Vec::new() }
    }
    /// A new mark for a list of this card, if there is room
    pub fn name(&mut self, card: u64) -> Option<u64> {
        if self.open.iter().filter(|(of, _)| *of == card).count() >= MOST {
            return None;
        }
        self.open.try_reserve(1).ok()?;
        self.last += 1;
        self.open.push((card, self.last));
        Some(self.last)
    }
    /// False if this card has no such mark, or no longer
    pub fn give_back(&mut self, card: u64, mark: u64) -> bool {
        let found = self.open.iter().position(|one| *one == (card, mark));
        found.map(|at| self.open.swap_remove(at)).is_some()
    }
    /// The driver has ended. How many marks it had left
    pub fn end(&mut self, card: u64) -> usize {
        let before = self.open.len();
        self.open.retain(|(of, _)| *of != card);
        before - self.open.len()
    }
}
