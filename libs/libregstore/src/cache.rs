// SPDX-License-Identifier: MIT
//! The pages in memory. Changed pages stay until they are on the disk, the
//! others go when the limit is reached, those not used for longest first.
use crate::{page::Bytes, Error, Result};
use alloc::{collections::BTreeMap, vec::Vec};
use core::{cell::Cell, ops::DerefMut};

/// Where the memory for pages comes from
pub trait Memory {
    type Frame: DerefMut<Target = Bytes>;
    fn frame(&self) -> Option<Self::Frame>;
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
    /// Memory set aside, so that a change cannot fail halfway
    spare: Vec<M::Frame>,
}

impl<M: Memory> Cache<M> {
    pub fn new(memory: M, limit: usize) -> Self {
        Self { memory, pages: BTreeMap::new(), limit, hand: 0, spare: Vec::new() }
    }
    pub fn len(&self) -> usize { self.pages.len() }
    pub fn has(&self, page: u32) -> bool { self.pages.contains_key(&page) }
    pub fn get(&self, page: u32) -> Result<&Bytes> {
        let entry = self.pages.get(&page).ok_or(Error::Missing(page))?;
        entry.used.set(true);
        Ok(&entry.frame)
    }
    pub fn get_mut(&mut self, page: u32) -> Result<&mut Bytes> {
        self.pages.get_mut(&page).map(|e| &mut *e.frame).ok_or(Error::Missing(page))
    }
    pub fn remove(&mut self, page: u32) { self.pages.remove(&page); }
    /// Finds room and memory for `more` pages. `keep` tells the pages that must
    /// not go. After this, `add` works as many times.
    pub fn prepare(&mut self, more: usize, keep: impl Fn(u32, &Bytes) -> bool) -> Result<()> {
        let mut tries = 2 * self.pages.len() + 2;
        while self.pages.len() + more > self.limit && tries > 0 {
            tries -= 1;
            let next = self.pages.range(self.hand..).next().or_else(|| self.pages.iter().next());
            let Some((&page, entry)) = next else { break };
            self.hand = page.wrapping_add(1);
            if !keep(page, &entry.frame) && !entry.used.replace(false) {
                self.pages.remove(&page);
            }
        }
        if self.pages.len() + more > self.limit {
            return Err(Error::Full);
        }
        self.spare.truncate(more.max(8));
        while self.spare.len() < more {
            self.spare.push(self.memory.frame().ok_or(Error::Full)?);
        }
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
    /// Lets go of every page that is not kept, for a computer short of memory.
    pub fn shrink(&mut self, keep: impl Fn(u32, &Bytes) -> bool) {
        self.pages.retain(|page, entry| keep(*page, &entry.frame));
        self.spare.clear();
    }
}
