//! The lines of a text. They know what has changed: an undo step only keeps
//! what was there before, and what was worked out for the lines above a change
//! stays valid.

use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::{Deref, Index, IndexMut, Range};
use core::slice::SliceIndex;

/// `count` rows from `at` on were these lines before.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Change {
    pub at: usize,
    pub count: usize,
    pub lines: Vec<Vec<u8>>,
}

pub(crate) struct Lines {
    all: Vec<Vec<u8>>,
    log: Vec<Change>,
    /// So many rows from the top are as they were when they were last asked for.
    same: Cell<usize>,
}

impl Lines {
    /// A new text, nothing leads back to the one before.
    pub fn new(all: Vec<Vec<u8>>) -> Self {
        Self { all, log: Vec::new(), same: Cell::new(0) }
    }

    /// What has changed since the last call, the oldest first.
    pub fn take_changes(&mut self) -> Vec<Change> {
        core::mem::take(&mut self.log)
    }

    /// How many rows from the top are the same as at the last call, None if
    /// all of them are.
    pub fn take_same(&self) -> Option<usize> {
        Some(self.same.replace(usize::MAX)).filter(|same| *same != usize::MAX)
    }

    pub fn insert(&mut self, row: usize, line: Vec<u8>) {
        self.splice(row..row, Some(line));
    }

    pub fn splice(&mut self, rows: Range<usize>, new: impl IntoIterator<Item = Vec<u8>>) {
        self.same.set(self.same.get().min(rows.start));
        let known = self.log.last().is_some_and(|l| l.at <= rows.start && rows.end <= l.at + l.count);
        let before = self.all.len() - rows.len();
        let (at, removed) = (rows.start, rows.len());
        let old = self.all.splice(rows, new);
        if known {
            drop(old);
        } else {
            let lines = old.collect();
            self.log.push(Change { at, count: 0, lines });
        }
        let added = self.all.len() - before;
        if let Some(last) = self.log.last_mut() {
            last.count = last.count + added - if known { removed } else { 0 };
        }
    }

    /// Takes over a whole text and returns the one before.
    pub fn replace(&mut self, new: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        let old = core::mem::replace(&mut self.all, new);
        let new = &self.all;
        let at = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let most = old.len().min(new.len()) - at;
        let end = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
        let count = new.len() - end - at;
        if count > 0 || old.len() - end > at {
            self.same.set(self.same.get().min(at));
            self.log.push(Change { at, count, lines: old[at..old.len() - end].to_vec() });
        }
        old
    }
}

impl Deref for Lines {
    type Target = Vec<Vec<u8>>;

    fn deref(&self) -> &Self::Target {
        &self.all
    }
}

impl<I: SliceIndex<[Vec<u8>]>> Index<I> for Lines {
    type Output = I::Output;

    fn index(&self, index: I) -> &Self::Output {
        &self.all[index]
    }
}

impl IndexMut<usize> for Lines {
    fn index_mut(&mut self, row: usize) -> &mut Vec<u8> {
        self.same.set(self.same.get().min(row));
        if !self.log.last().is_some_and(|l| (l.at..l.at + l.count).contains(&row)) {
            self.log.push(Change { at: row, count: 1, lines: alloc::vec![self.all[row].clone()] });
        }
        &mut self.all[row]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<Vec<u8>> {
        text.split(' ').map(|l| l.as_bytes().to_vec()).collect()
    }

    fn back(all: &mut Lines, changes: Vec<Change>) {
        for c in changes.into_iter().rev() {
            all.splice(c.at..c.at + c.count, c.lines);
        }
    }

    #[test]
    fn every_change_leads_back_and_forth() {
        // Any mix of changes, chosen by a simple generator.
        let mut seed = 7u32;
        let mut next = move |n: usize| {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            (seed >> 16) as usize % n.max(1)
        };
        for _ in 0..500 {
            let mut all = Lines::new(lines("a b c d e f g h"));
            let mut before = all.to_vec();
            for _ in 0..next(12) {
                let row = next(all.len());
                match next(5) {
                    0 => all[row].push(b'x'),
                    1 => all.insert(row, b"new".to_vec()),
                    2 if all.len() > 2 => all.splice(row..(row + next(3)).min(all.len()), None),
                    3 => all.splice(row..row + 1, lines("p q r")),
                    _ => {
                        let mut new = all.to_vec();
                        new.rotate_left(row);
                        all.replace(new);
                    }
                }
                if all.is_empty() {
                    all.insert(0, Vec::new());
                }
                // What it says is the same must be the same.
                if let Some(same) = all.take_same() {
                    assert_eq!(all[..same.min(all.len())], before[..same.min(all.len())]);
                } else {
                    assert_eq!(*all, before);
                }
                before = all.to_vec();
            }
            let after = all.to_vec();
            let changes = all.take_changes();
            back(&mut all, changes);
            assert_eq!(*all, lines("a b c d e f g h"));
            let changes = all.take_changes();
            back(&mut all, changes);
            assert_eq!(*all, after);
        }
    }

    #[test]
    fn typing_in_a_line_keeps_it_once() {
        let mut all = Lines::new(lines("one two three"));
        for b in b"word" {
            all[1].push(*b);
        }
        all.insert(2, Vec::new());
        all[2].push(b'x');
        assert_eq!(all.take_changes(), [Change { at: 1, count: 2, lines: lines("two") }]);
    }
}
