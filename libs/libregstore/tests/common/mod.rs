// SPDX-License-Identifier: MIT
//! A disk that forgets what was not flushed, and random numbers
#![allow(dead_code)] // Each test uses a part of this.
use libregstore::{Bytes, Error, Memory, Result, Store, PAGE};
use std::{cell::Cell, collections::BTreeMap, ops::{Deref, DerefMut}, rc::Rc};

pub struct Heap;
impl Memory for Heap {
    type Frame = Box<Bytes>;
    fn frame(&self, _: usize) -> Option<Box<Bytes>> { Some(Box::new([0xa5; PAGE])) }
}
/// A computer with memory for so many pages
#[derive(Clone)]
pub struct Scarce(pub Rc<Cell<usize>>);
pub struct Piece(Box<Bytes>, Rc<Cell<usize>>);
impl Memory for Scarce {
    type Frame = Piece;
    fn frame(&self, _: usize) -> Option<Piece> {
        self.0.set(self.0.get().checked_sub(1)?);
        Some(Piece(Box::new([0xa5; PAGE]), self.0.clone()))
    }
}
impl Drop for Piece {
    fn drop(&mut self) { self.1.set(self.1.get() + 1) }
}
impl Deref for Piece {
    type Target = Bytes;
    fn deref(&self) -> &Bytes { &self.0 }
}
impl DerefMut for Piece {
    fn deref_mut(&mut self) -> &mut Bytes { &mut self.0 }
}
pub struct Random(pub u64);
impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
}

#[derive(Clone, Default)]
pub struct Disk {
    pub safe: BTreeMap<u32, Bytes>,
    /// Written since the last flush
    pub waiting: Vec<(u32, Bytes)>,
}
impl Disk {
    pub fn page(&self, n: u32) -> Bytes {
        self.waiting.iter().rev().find(|(p, _)| *p == n).map(|(_, b)| *b).or(self.safe.get(&n).copied()).unwrap_or([0; PAGE])
    }
    pub fn flush(&mut self) { self.safe.extend(self.waiting.drain(..)); }
    /// What can be left after the power failed: any part of the writes, each
    /// one whole or only some of its sectors
    pub fn failed(&self, r: &mut Random) -> Disk {
        let mut safe = self.safe.clone();
        for (n, bytes) in &self.waiting {
            let page = safe.entry(*n).or_insert([0; PAGE]);
            let whole = r.below(3);
            for sector in 0..8 {
                if whole == 0 || (whole == 1 && r.below(2) == 0) {
                    page[sector * 512..][..512].copy_from_slice(&bytes[sector * 512..][..512]);
                }
            }
        }
        Disk { safe, waiting: vec![] }
    }
    pub fn open(&self, limit: usize) -> Result<Store<Heap>> { self.open_in(Heap, limit) }
    pub fn open_in<M: Memory>(&self, memory: M, limit: usize) -> Result<Store<M>> {
        Store::open(memory, limit, 1 << 20, [&self.page(0), &self.page(1)])
    }
}
/// Repeats a call until all pages it needs are there. Counts them.
pub fn with<M: Memory, T>(s: &mut Store<M>, disk: &Disk, reads: &mut usize, mut f: impl FnMut(&mut Store<M>) -> Result<T>) -> Result<T> {
    loop {
        match f(s) {
            Err(Error::Missing(n)) => {
                *reads += 1;
                s.supply(n, &disk.page(n))?;
            }
            other => return other,
        }
    }
}
