// SPDX-License-Identifier: MIT
//! How many pages of its own memory each program has given to cards. They stay
//! after the program has freed them, so they count here until the card is done.
use alloc::vec::Vec;

/// For each address space with such pages, their number
pub struct Shares(Vec<(u64, usize)>);
impl Shares {
    pub const fn new() -> Self {
        Self(Vec::new())
    }
    /// False if the program would have more than `most`.
    pub fn take(&mut self, owner: u64, pages: usize, most: usize) -> bool {
        let Some(i) = self.0.iter().position(|s| s.0 == owner) else {
            let fits = pages <= most && self.0.try_reserve(1).is_ok();
            if fits {
                self.0.push((owner, pages));
            }
            return fits;
        };
        let sum = self.0[i].1.saturating_add(pages);
        if sum <= most {
            self.0[i].1 = sum;
        }
        sum <= most
    }
    pub fn give_back(&mut self, owner: u64, pages: usize) {
        if let Some(share) = self.0.iter_mut().find(|s| s.0 == owner) {
            share.1 = share.1.saturating_sub(pages);
        }
        self.0.retain(|s| s.1 != 0);
    }
}
