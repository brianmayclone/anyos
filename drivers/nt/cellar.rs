// SPDX-License-Identifier: MIT
//! Large blocks of pool memory of drivers of graphics cards, and what becomes of them.
//!
//! A driver that was cut off frees nothing, and that of NVIDIA has about
//! 90 MiB by then. Some of it may still be known somewhere, so it never goes to others.
//! It stays with the place of the image of that driver (see `images`), and the next start
//! of the same file there gets blocks of the same size from it.
use alloc::{collections::BTreeMap, vec::Vec};

/// Smaller blocks are not worth a place in the book.
pub const LARGE: usize = 4096;

struct Store {
    /// Where the image lies
    at: u64,
    used: BTreeMap<usize, usize>,
    /// Size and address, of a driver that has ended
    spare: BTreeMap<usize, Vec<usize>>,
    /// The same blocks by address
    idle: BTreeMap<usize, usize>,
}
pub struct Cellar(Vec<Store>);

impl Cellar {
    pub const fn new() -> Self {
        Self(Vec::new())
    }
    fn store(&mut self, at: u64) -> &mut Store {
        let i = self.0.iter().position(|s| s.at == at).unwrap_or_else(|| {
            self.0.push(Store { at, used: BTreeMap::new(), spare: BTreeMap::new(), idle: BTreeMap::new() });
            self.0.len() - 1
        });
        &mut self.0[i]
    }
    /// A former block of this size. It counts as used from then on.
    pub fn take(&mut self, at: u64, bytes: usize) -> Option<usize> {
        let s = self.0.iter_mut().find(|s| s.at == at)?;
        let block = s.spare.get_mut(&bytes)?.pop()?;
        s.idle.remove(&block);
        s.used.insert(block, bytes);
        Some(block)
    }
    /// The driver there got a new block.
    pub fn given(&mut self, at: u64, block: usize, bytes: usize) {
        self.store(at).used.insert(block, bytes);
    }
    /// The driver frees a block. False if it is one of those that stay: nobody has it now.
    pub fn freed(&mut self, block: usize) -> bool {
        if self.0.iter_mut().any(|s| s.used.remove(&block).is_some()) {
            return true;
        }
        !self.0.iter().any(|s| s.idle.contains_key(&block))
    }
    /// The driver there has ended, and nothing of it runs any more. Its blocks, each with
    /// its size.
    pub fn ended(&mut self, at: u64) -> Vec<(usize, usize)> {
        let Some(s) = self.0.iter_mut().find(|s| s.at == at) else { return Vec::new() };
        let all: Vec<_> = core::mem::take(&mut s.used).into_iter().collect();
        for (block, bytes) in &all {
            s.spare.entry(*bytes).or_default().push(*block);
            s.idle.insert(*block, *bytes);
        }
        all
    }
}
