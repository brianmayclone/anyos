// SPDX-License-Identifier: MIT
//! Which pages of the file are in use
use alloc::vec::Vec;

#[derive(Clone, Default)]
pub struct Bitmap {
    words: Vec<u64>,
    /// No free page lies below this one.
    first: u32,
    count: u32,
}

impl Bitmap {
    pub fn get(&self, page: u32) -> bool {
        self.words.get(page as usize / 64).is_some_and(|w| w >> (page % 64) & 1 != 0)
    }
    pub fn set(&mut self, page: u32) {
        let at = page as usize / 64;
        if self.words.len() <= at {
            self.words.resize(at + 1, 0);
        }
        let bit = 1 << (page % 64);
        self.count += u32::from(self.words[at] & bit == 0);
        self.words[at] |= bit;
    }
    pub fn clear(&mut self, page: u32) {
        if let Some(w) = self.words.get_mut(page as usize / 64) {
            let bit = 1 << (page % 64);
            self.count -= u32::from(*w & bit != 0);
            *w &= !bit;
            self.first = self.first.min(page);
        }
    }
    /// Takes the first free page below `end`.
    pub fn take(&mut self, end: u32) -> Option<u32> {
        let mut at = self.first as usize / 64;
        while self.words.get(at) == Some(&u64::MAX) {
            at += 1;
        }
        let page = at as u32 * 64 + self.words.get(at).map_or(0, |w| w.trailing_ones());
        if page >= end {
            return None;
        }
        self.first = page;
        self.set(page);
        Some(page)
    }
    pub fn count(&self) -> u32 { self.count }
    /// One past the last page in use
    pub fn end(&self) -> u32 {
        self.words.iter().rposition(|w| *w != 0).map_or(0, |i| i as u32 * 64 + 64 - self.words[i].leading_zeros())
    }
    pub fn words(&self) -> &[u64] { &self.words }
    pub fn from_words(words: Vec<u64>) -> Self { 
        let count = words.iter().map(|w| w.count_ones()).sum();
        Self { words, first: 0, count }
     }
}
