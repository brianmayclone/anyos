// SPDX-License-Identifier: MIT
//! The pages in memory. Changed pages stay until they are on the disk, the
//! others go when the limit is reached, those not used for longest first.
use crate::{page::Bytes, Error, Result};
use alloc::{collections::BTreeMap, vec::Vec};
use core::{cell::Cell, ops::DerefMut};

/// So many pages stay with a file even when the computer runs out of memory.
/// They are enough to read and for small changes.
const FLOOR: usize = 32;

/// Where the memory for pages comes from
pub trait Memory {
    type Frame: DerefMut<Target = Bytes>;
    /// Memory for one more page of a file that has `held` already. `None` if
    /// others need it more. The file then uses again what it has.
    fn frame(&self, held: usize) -> Option<Self::Frame>;
}

struct Entry<F> {
    frame: F,
    used: Cell<bool>,
}
pub struct Cache<M: Memory> {
    memory: M,
    pages: BTreeMap<u32, Entry<M::Frame>>,
    limit: usize,
    hand: u32,
    /// Memory without a page, so that a change cannot fail halfway
    spare: Vec<M::Frame>,
}

impl<M: Memory> Cache<M> {
    pub fn new(memory: M, limit: usize) -> Self {
        let spare = (0..FLOOR.min(limit)).map_while(|held| memory.frame(held)).collect();
        Self { memory, pages: BTreeMap::new(), limit, hand: 0, spare }
    }
    pub fn len(&self) -> usize { self.pages.len() }
    /// Pages of memory, also those without contents
    pub fn held(&self) -> usize { self.pages.len() + self.spare.len() }
    pub fn has(&self, page: u32) -> bool { self.pages.contains_key(&page) }
    pub fn get(&self, page: u32) -> Result<&Bytes> {
        let entry = self.pages.get(&page).ok_or(Error::Missing(page))?;
        entry.used.set(true);
        Ok(&entry.frame)
    }
    pub fn get_mut(&mut self, page: u32) -> Result<&mut Bytes> {
        self.pages.get_mut(&page).map(|e| &mut *e.frame).ok_or(Error::Missing(page))
    }
    pub fn remove(&mut self, page: u32) {
        if let Some(entry) = self.pages.remove(&page) {
            self.spare.push(entry.frame);
        }
    }
    /// Lets one page go that was not used for long. False if there is none.
    fn evict(&mut self, keep: &impl Fn(u32, &Bytes) -> bool) -> bool {
        for _ in 0..2 * self.pages.len() + 2 {
            let next = self.pages.range(self.hand..).next().or_else(|| self.pages.iter().next());
            let Some((&page, entry)) = next else { return false };
            self.hand = page.wrapping_add(1);
            if !keep(page, &entry.frame) && !entry.used.replace(false) {
                self.remove(page);
                return true;
            }
        }
        false
    }
    fn trim(&mut self, spare: usize) {
        while self.spare.len() > spare && self.held() > FLOOR {
            self.spare.pop();
        }
    }
    /// Finds room and memory for `more` pages, and memory for `rest` ones that
    /// others can need afterwards. `keep` tells the pages that must not go.
    /// After this, `add` works `more` times.
    pub fn prepare(&mut self, more: usize, rest: usize, keep: impl Fn(u32, &Bytes) -> bool) -> Result<()> {
        while self.pages.len() + more > self.limit {
            if !self.evict(&keep) {
                return Err(Error::Full);
            }
        }
        while self.spare.len() < more + rest {
            match self.memory.frame(self.held()) {
                Some(frame) => self.spare.push(frame),
                // Pages that can be read again give their memory.
                None if self.evict(&keep) => {}
                None => return Err(Error::Full),
            }
        }
        self.trim((more + rest).max(8));
        Ok(())
    }
    /// Adds a page, with any contents, in memory that `prepare` has found.
    pub fn add(&mut self, page: u32) -> &mut Bytes {
        let frame = self.spare.pop().expect("prepared");
        self.pages.insert(page, Entry { frame, used: Cell::new(true) });
        &mut self.pages.get_mut(&page).expect("just added").frame
    }
    pub fn numbers(&self) -> impl Iterator<Item = (u32, &Bytes)> {
        self.pages.iter().map(|(page, entry)| (*page, &*entry.frame))
    }
    /// Gives memory back until at most `most` pages are left, for a computer
    /// short of memory. Those that are kept stay in any case.
    pub fn shrink(&mut self, most: usize, keep: impl Fn(u32, &Bytes) -> bool) {
        self.trim(0);
        while self.held() > most.max(FLOOR) && self.evict(&keep) {
            self.trim(0);
        }
    }
}
