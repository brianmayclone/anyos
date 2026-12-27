// SPDX-License-Identifier: MIT
//! The state of one file and the life of its pages
use crate::{
    bitmap::Bitmap,
    cache::{Cache, Memory},
    page::{self, Bytes, HEADER, PAGE},
    Error, Result,
};
use alloc::{boxed::Box, vec::Vec};

/// The first pages of a file are the two heads.
pub const HEADS: u32 = 2;
pub const KEY_LIMIT: usize = 600;
/// Room for 1 MiB with what the registry keeps beside it
pub const VALUE_LIMIT: usize = (1 << 20) + 1024;
/// Pages that only a removal may take, so that a full disk can be cleared
const RESERVE: usize = 64;
/// Memory for pages that waiting changes leave to those who read
const READING: usize = 8;
const MAGIC: u32 = 0x5352_4557; // "WERS"
const VERSION: u32 = 1;
/// Pages of the file that one page of the bitmap describes
pub const DESCRIBED: usize = (PAGE - HEADER) * 8;
const MAPS: usize = 256;
/// Numbers for the owner of the file, kept in the head
pub const NUMBERS: usize = 8;

pub struct Store<M: Memory> {
    pub(crate) cache: Cache<M>,
    pub(crate) map: Option<Bitmap>,
    pub(crate) maps: Vec<u32>,
    pub(crate) root: u32,
    /// Changes go to pages of this generation, older ones never change.
    pub(crate) generation: u64,
    pub(crate) durable: u64,
    pub(crate) end: u32,
    most: u32,
    /// Pages of the current generation, and how many of them may wait
    pub(crate) fresh: usize,
    dirty_limit: usize,
    /// Left by the tree in this generation. The disk needs them until the
    /// generation is there.
    pub(crate) held: Vec<u32>,
    pub(crate) flight: Option<crate::commit::Flight>,
    pub(crate) numbers: [u64; NUMBERS],
    /// A number changed. It counts with the next commit, too.
    pub(crate) altered: bool,
}

impl<M: Memory> Store<M> {
    /// An empty file. It is valid after the first commit. `limit` is the most
    /// pages in memory, `most` the largest size of the file in pages.
    pub fn create(memory: M, limit: usize, most: u32) -> Result<Self> {
        let mut map = Bitmap::default();
        (0..HEADS).for_each(|page| map.set(page));
        let mut store = Self::with(memory, limit, most);
        store.map = Some(map);
        store.cache.prepare(1, 0, |_, _| true)?;
        store.root = store.take();
        let (root, generation) = (store.root, store.generation);
        page::format(store.cache.get_mut(root)?, root, page::TREE, 0, generation);
        Ok(store)
    }
    fn with(memory: M, limit: usize, most: u32) -> Self {
        Self {
            cache: Cache::new(memory, limit),
            map: None,
            maps: Vec::new(),
            root: 0,
            generation: 1,
            durable: 0,
            end: HEADS,
            most: most.min((MAPS * DESCRIBED) as u32),
            fresh: 0,
            // Also with little memory the longest value has room.
            dirty_limit: (limit / 4).max((limit / 2).min(400)),
            held: Vec::new(),
            flight: None,
            numbers: [0; NUMBERS],
            altered: false,
        }
    }
    /// The newer of the two heads that is complete counts.
    pub fn open(memory: M, limit: usize, most: u32, heads: [&Bytes; 2]) -> Result<Self> {
        let valid = |i: usize| {
            let b = heads[i];
            page::check(b, i as u32).is_ok()
                && page::kind(b) == page::HEAD
                && page::get32(b, 24) == MAGIC
                && page::get32(b, 28) == VERSION
                && page::generation(b) % 2 == i as u64
        };
        let head = heads[match (valid(0), valid(1)) {
            (true, true) => usize::from(page::generation(heads[1]) > page::generation(heads[0])),
            (true, false) => 0,
            (false, true) => 1,
            _ => return Err(Error::Damaged),
        }];
        let mut store = Self::with(memory, limit, most);
        store.durable = page::generation(head);
        store.generation = store.durable + 1;
        store.root = page::get32(head, 32);
        store.end = page::get32(head, 36);
        let maps = page::get32(head, 40) as usize;
        for i in 0..NUMBERS {
            store.numbers[i] = page::get64(head, 48 + 8 * i);
        }
        if store.end > most || maps > MAPS || maps * DESCRIBED < store.end as usize || !store.inside(store.root) {
            return Err(Error::Damaged);
        }
        store.maps = (0..maps).map(|i| page::get32(head, 128 + 4 * i)).collect();
        if store.maps.iter().any(|p| !store.inside(*p)) {
            return Err(Error::Damaged);
        }
        Ok(store)
    }
    pub(crate) fn head(&self, generation: u64) -> Box<Bytes> {
        let mut b = Box::new([0; PAGE]);
        page::format(&mut b, (generation % 2) as u32, page::HEAD, 0, generation);
        for (at, v) in [(24, MAGIC), (28, VERSION), (32, self.root), (36, self.end), (40, self.maps.len() as u32)] {
            page::put32(&mut b[..], at, v);
        }
        self.numbers.iter().enumerate().for_each(|(i, v)| page::put64(&mut b[..], 48 + 8 * i, *v));
        self.maps.iter().enumerate().for_each(|(i, v)| page::put32(&mut b[..], 128 + 4 * i, *v));
        page::seal(&mut b);
        b
    }
    fn inside(&self, page: u32) -> bool { (HEADS..self.end).contains(&page) }

    /// A page from the disk, asked for with `Error::Missing`. The disk may
    /// hold anything, so nothing of it counts before this check.
    pub fn supply(&mut self, number: u32, bytes: &Bytes) -> Result<()> {
        if self.cache.has(number) {
            return Ok(()); // somebody else was faster
        }
        page::check(bytes, number)?;
        if !self.inside(number) || page::generation(bytes) > self.durable {
            return Err(Error::Damaged);
        }
        let durable = self.durable;
        self.cache.prepare(1, 0, |_, b| page::generation(b) > durable)?;
        *self.cache.add(number) = *bytes;
        Ok(())
    }
    /// A page that the tree names, with what is known about it
    pub(crate) fn page(&self, number: u32, kind: u8) -> Result<&Bytes> {
        if !self.inside(number) {
            return Err(Error::Damaged);
        }
        let b = self.cache.get(number)?;
        if page::kind(b) == kind { Ok(b) } else { Err(Error::Damaged) }
    }
    /// Reads which pages are free, before the first change.
    pub fn load_map(&mut self) -> Result<()> {
        if self.map.is_some() {
            return Ok(());
        }
        let mut words = Vec::new();
        for &number in &self.maps {
            words.extend(self.page(number, page::BITMAP)?[HEADER..].chunks_exact(8).map(|w| page::get64(w, 0)));
        }
        let map = Bitmap::from_words(words);
        let known = |page: u32| map.get(page);
        if map.end() > self.end || !(0..HEADS).all(known) || !known(self.root) || !self.maps.iter().all(|p| known(*p)) {
            return Err(Error::Damaged);
        }
        self.map = Some(map);
        Ok(())
    }
    pub(crate) fn free(&self) -> usize { (self.most - self.map.as_ref().map_or(0, Bitmap::count)) as usize }
    /// Pages that the file has now, once its place on the disk is certain.
    /// Nothing is accepted that would need more.
    pub fn set_most(&mut self, pages: u32) { self.most = pages.max(self.end); }
    pub fn most(&self) -> u32 { self.most }
    /// Whether a change with so many new pages fits into the file, and a
    /// removal and a commit after it. `load_map` comes first.
    pub fn fits(&self, more: usize) -> bool { self.free() >= more + RESERVE + self.maps.len() }
    /// Whether changes with so many new pages need not wait for a commit
    pub fn room(&self, more: usize) -> bool { self.fresh + more <= self.dirty_limit }
    /// Everything a change can run out of, before it begins. `pages` in their
    /// order are those that it uses.
    pub(crate) fn prepare(&mut self, more: usize, removal: bool, pages: &[u32]) -> Result<()> {
        let free = self.free();
        // A removal still leaves enough for the commit that makes it count.
        if free < more + if removal { 2 * self.maps.len() + 4 } else { RESERVE } {
            return Err(Error::Space);
        }
        if self.fresh + more > self.dirty_limit {
            return Err(Error::Full);
        }
        let durable = self.durable;
        // The commit and those who read need some memory, too.
        self.cache.prepare(more, self.maps.len() + 1 + READING, |number, b| {
            page::generation(b) > durable || pages.binary_search(&number).is_ok()
        })
    }
    /// A new page, after `prepare`
    pub(crate) fn take(&mut self) -> u32 {
        let number = self.map.as_mut().and_then(|m| m.take(self.most)).expect("prepared");
        self.end = self.end.max(number + 1);
        self.fresh += 1;
        self.cache.remove(number);
        self.cache.add(number);
        number
    }
    /// The tree no longer uses this page.
    pub(crate) fn leave(&mut self, number: u32) {
        match self.cache.get(number).map(|b| page::generation(b)) {
            Ok(g) if g == self.generation => {
                self.map.as_mut().expect("loaded").clear(number);
                self.cache.remove(number);
                self.fresh -= 1;
                return;
            }
            Ok(g) if g <= self.durable => self.cache.remove(number),
            _ => {}
        }
        self.held.push(number);
    }
    /// Whether there is something to write
    pub fn changed(&self) -> bool { self.fresh > 0 || !self.held.is_empty() || self.altered }
    pub fn number(&self, i: usize) -> u64 { self.numbers[i] }
    pub fn set_number(&mut self, i: usize, value: u64) {
        self.numbers[i] = value;
        self.altered = true;
    }
    /// Pages of memory in use
    pub fn pages(&self) -> usize { self.cache.held() }
    /// Size of the file in pages
    pub fn size(&self) -> u32 { self.end }
    /// Gives memory back until at most `most` pages are left, or only what the
    /// waiting changes need.
    pub fn shrink(&mut self, most: usize) {
        let durable = self.durable;
        self.cache.shrink(most, |_, b| page::generation(b) > durable);
    }
}
