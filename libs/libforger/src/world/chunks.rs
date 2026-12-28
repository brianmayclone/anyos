//! The loaded chunks by their place. Nearly everything asks for single
//! blocks, so finding a chunk must not mean a walk through a tree: a small
//! table remembers where the chunk of a place is kept.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::Chunk;

type Key = (i32, i32);

/// Places along each side of the table, a power of two. The land repeats in
/// it after so many chunks.
const SIDE: usize = 64;
const NONE: u32 = u32::MAX;

pub struct Chunks {
    /// In the order of their places, so that every walk is the same one.
    order: BTreeMap<Key, u32>,
    store: Vec<Option<Chunk>>,
    free: Vec<u32>,
    quick: Vec<(Key, u32)>,
}

#[inline]
fn place((x, z): Key) -> usize {
    (z as usize % SIDE) * SIDE + x as usize % SIDE
}

impl Chunks {
    pub fn new() -> Self {
        Self { order: BTreeMap::new(), store: Vec::new(), free: Vec::new(), quick: alloc::vec![((0, 0), NONE); SIDE * SIDE] }
    }

    #[inline]
    fn find(&self, key: Key) -> Option<usize> {
        let (known, at) = self.quick[place(key)];
        if known == key && at != NONE {
            return Some(at as usize);
        }
        self.order.get(&key).map(|at| *at as usize)
    }

    #[inline]
    pub fn get(&self, key: &Key) -> Option<&Chunk> {
        self.find(*key).and_then(|at| self.store[at].as_ref())
    }

    #[inline]
    pub fn get_mut(&mut self, key: &Key) -> Option<&mut Chunk> {
        self.find(*key).and_then(|at| self.store[at].as_mut())
    }

    #[inline]
    pub fn contains_key(&self, key: &Key) -> bool {
        self.find(*key).is_some()
    }

    pub fn insert(&mut self, key: Key, chunk: Chunk) -> Option<Chunk> {
        let at = match self.find(key) {
            Some(at) => at as u32,
            None => {
                let at = self.free.pop().unwrap_or_else(|| {
                    self.store.push(None);
                    self.store.len() as u32 - 1
                });
                self.order.insert(key, at);
                at
            }
        };
        self.quick[place(key)] = (key, at);
        self.store[at as usize].replace(chunk)
    }

    pub fn remove(&mut self, key: &Key) -> Option<Chunk> {
        let at = self.order.remove(key)?;
        let known = &mut self.quick[place(*key)];
        if known.0 == *key {
            known.1 = NONE;
        }
        self.free.push(at);
        self.store[at as usize].take()
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&Key, &mut Chunk) -> bool) {
        let keys: Vec<Key> = self.keys().copied().collect();
        for key in keys {
            if self.get_mut(&key).is_some_and(|chunk| !keep(&key, chunk)) {
                self.remove(&key);
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Key, &Chunk)> {
        self.order.iter().filter_map(|(key, at)| Some((key, self.store[*at as usize].as_ref()?)))
    }

    pub fn range(&self, range: impl core::ops::RangeBounds<Key>) -> impl Iterator<Item = (&Key, &Chunk)> {
        self.order.range(range).filter_map(|(key, at)| Some((key, self.store[*at as usize].as_ref()?)))
    }

    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.order.keys()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Chunk> {
        self.store.iter_mut().flatten()
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    #[allow(dead_code)] // Goes with len.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }
}
