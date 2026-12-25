// SPDX-License-Identifier: MIT
//! What the scripts of a page inside another page have made. Objects that
//! refer to each other stay behind when such a page goes, so its owner needs
//! a list of them.

use alloc::rc::{Rc, Weak};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::value::{JsArray, JsFunction, JsObject};

/// A weak handle keeps the memory of an object, though not its contents. Most
/// objects live for a moment only, so the new ones are looked through often.
/// Their memory is used again while it is still in the cache.
const NEW: usize = 512;

pub(super) struct List<T> {
    new: Vec<Weak<RefCell<T>>>,
    /// Handles that outlived one look. The next look comes after they have
    /// doubled, which keeps the total work linear even on large documents.
    old: Vec<Weak<RefCell<T>>>,
    next_sweep: usize,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self { new: Vec::new(), old: Vec::new(), next_sweep: 4096 }
    }
}

impl<T> List<T> {
    #[inline]
    pub fn remember(&mut self, value: &Rc<RefCell<T>>) {
        if self.new.len() == NEW {
            self.look();
        }
        self.new.push(Rc::downgrade(value));
    }

    #[cold]
    #[inline(never)]
    fn look(&mut self) {
        self.old.extend(self.new.drain(..).filter(|handle| handle.strong_count() != 0));
        if self.old.len() >= self.next_sweep {
            self.old.retain(|handle| handle.strong_count() != 0);
            self.next_sweep = self.old.len().saturating_mul(2).max(4096);
        }
    }

    pub fn living(self) -> impl Iterator<Item = Rc<RefCell<T>>> {
        self.old.into_iter().chain(self.new).filter_map(|handle| handle.upgrade())
    }
}

#[derive(Default)]
pub(crate) struct RealmAllocations {
    pub(super) objects: List<JsObject>,
    pub(super) arrays: List<JsArray>,
    pub(super) functions: List<JsFunction>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_objects_leave_the_list_and_living_ones_stay() {
        let mut list = List::default();
        let mut kept = Vec::new();
        for at in 0..40_000 {
            let value = Rc::new(RefCell::new(at));
            list.remember(&value);
            if at % 10 == 0 {
                kept.push(value);
            }
            assert!(list.new.len() <= NEW && list.old.len() <= 2 * kept.len() + 4096);
        }
        kept.truncate(1000);
        let found: Vec<i32> = list.living().map(|value| *value.borrow()).collect();
        assert!(found.into_iter().eq((0..1000).map(|at| at * 10)));
    }
}
