//! An order has one bit per naturally aligned block. A set parent bit means
//! the child word contains at least one free block. A lookup needs at most
//! four u64 reads within each arena, including when most bits are clear.
//! No operation reads or writes a free physical frame while holding the lock.

use super::{MAX_FRAMES, MAX_ORDER, NUM_ORDERS};

const LEVELS: usize = 4;
const _: () = assert!(MAX_FRAMES <= 1 << (6 * LEVELS) && MAX_ORDER < 32);

#[derive(Clone, Copy)]
struct Tree {
    start: [usize; LEVELS],
    root: usize,
}

const fn layout() -> ([Tree; NUM_ORDERS], usize) {
    let mut trees = [Tree {
        start: [0; LEVELS],
        root: 0,
    }; NUM_ORDERS];
    let mut end = 0;
    let mut order = 0;
    while order < NUM_ORDERS {
        let mut bits = MAX_FRAMES >> order;
        let mut level = 0;
        loop {
            trees[order].start[level] = end;
            bits = bits.div_ceil(64);
            end += bits;
            if bits == 1 {
                trees[order].root = level;
                break;
            }
            level += 1;
        }
        order += 1;
    }
    (trees, end)
}

const TREES: [Tree; NUM_ORDERS] = layout().0;
const WORDS: usize = layout().1;

pub(super) struct FreeIndex {
    words: [u64; WORDS],
}

impl FreeIndex {
    pub(super) const fn new() -> Self {
        Self { words: [0; WORDS] }
    }

    /// The caller has at least one overflow block at this order.
    pub(super) fn first(&self, order: usize) -> usize {
        let tree = &TREES[order];
        let mut bit = 0;
        for level in (0..=tree.root).rev() {
            let word = self.words[tree.start[level] + bit];
            debug_assert_ne!(word, 0);
            bit = (bit << 6) + word.trailing_zeros() as usize;
        }
        bit << order
    }

    pub(super) fn insert(&mut self, frame: usize, order: usize) {
        debug_assert_eq!(frame & ((1 << order) - 1), 0);
        let tree = &TREES[order];
        let mut bit = frame >> order;
        for level in 0..=tree.root {
            let word = &mut self.words[tree.start[level] + (bit >> 6)];
            let was_empty = *word == 0;
            debug_assert_eq!(*word & (1 << (bit & 63)), 0);
            *word |= 1 << (bit & 63);
            if !was_empty {
                return;
            }
            bit >>= 6;
        }
    }

    /// Fails without changing state if this exact block is not free.
    pub(super) fn remove(&mut self, frame: usize, order: usize) -> bool {
        debug_assert_eq!(frame & ((1 << order) - 1), 0);
        let tree = &TREES[order];
        let mut bit = frame >> order;
        for level in 0..=tree.root {
            let word = &mut self.words[tree.start[level] + (bit >> 6)];
            let mask = 1 << (bit & 63);
            if level == 0 && *word & mask == 0 {
                return false;
            }
            debug_assert_ne!(*word & mask, 0);
            *word &= !mask;
            if *word != 0 {
                return true;
            }
            bit >>= 6;
        }
        true
    }

    /// Verify all summaries, including missing bits, without trusting them
    /// for traversal. Call the backing zone's checker on each leaf block.
    pub(super) fn audit_order(
        &self,
        order: usize,
        mut check: impl FnMut(usize) -> Result<(), &'static str>,
    ) -> Result<u32, &'static str> {
        let tree = &TREES[order];
        let mut bits = MAX_FRAMES >> order;
        let mut count = 0;
        for level in 0..=tree.root {
            let len = bits.div_ceil(64);
            for i in 0..len {
                let mut word = self.words[tree.start[level] + i];
                if level != tree.root {
                    let parent = self.words[tree.start[level + 1] + (i >> 6)];
                    let visible = parent & (1 << (i & 63)) != 0;
                    if visible != (word != 0) {
                        return Err("incorrect free block summary");
                    }
                }
                if i == len - 1 && bits & 63 != 0 && word >> (bits & 63) != 0 {
                    return Err("out-of-range bits in free block index");
                }
                if level == 0 {
                    while word != 0 {
                        check(((i << 6) + word.trailing_zeros() as usize) << order)?;
                        word &= word - 1;
                        count += 1;
                    }
                }
            }
            bits = len;
        }
        Ok(count)
    }
}
