// SPDX-License-Identifier: MIT
//! Indexed properties shared by the VM and its DOM bindings.
//!
//! Most arrays contain one run of consecutive indices. Keep that run in
//! a deque so both append and the VM's enumeration queue are O(1). Keep
//! the indices themselves for consumers borrowing ordered key/value pairs.
//! A hole inside the run switches to sparse storage without materializing
//! any intervening indices. Leading and trailing holes are free.
use super::JsValue;
use alloc::collections::{btree_map, vec_deque, BTreeMap, VecDeque};
use core::ops::{Bound, Index, RangeBounds};

type Run = VecDeque<(usize, JsValue)>;

#[derive(Clone, Debug)]
enum Storage {
    Packed(Run),
    Sparse(BTreeMap<usize, JsValue>),
}

#[derive(Clone, Debug)]
pub struct Elements(Storage);

/// Where compiled code finds the parts of packed elements, in bytes.
#[derive(Clone, Copy)]
pub(crate) struct Offsets {
    /// Number of the first entry in the ring.
    pub head: i32,
    pub count: i32,
    /// Size of the ring. Negative for sparse elements.
    pub capacity: i32,
    pub entries: i32,
    /// Inside an entry.
    pub index: i32,
    pub value: i32,
}

impl Default for Elements {
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl Elements {
    /// The parts of a deque have no promised order, so a filled one tells.
    pub(crate) fn offsets() -> Option<Offsets> {
        type Entry = (usize, JsValue);
        if size_of::<Self>() != 32 || size_of::<Entry>() != 24 {
            return None;
        }
        let mut run = Run::with_capacity(11);
        for index in 0..7 {
            run.push_back((index, JsValue::Undefined));
        }
        run.drain(..2);
        let capacity = run.capacity();
        let start = (run.as_slices().0.as_ptr() as usize).checked_sub(2 * size_of::<Entry>())?;
        let packed = Self(Storage::Packed(run));
        // SAFETY: A deque consists of an address and three numbers, which
        // leave no room for anything else.
        let parts = unsafe { core::ptr::read(&packed as *const Self as *const [usize; 4]) };
        let find = |wanted: usize| {
            let mut found = parts.iter().enumerate().filter(|(_, &part)| part == wanted);
            let (at, _) = found.next()?;
            found.next().is_none().then_some(at as i32 * 8)
        };
        let offsets = Offsets {
            head: find(2)?,
            count: find(5)?,
            capacity: find(capacity)?,
            entries: find(start)?,
            index: core::mem::offset_of!(Entry, 0) as i32,
            value: core::mem::offset_of!(Entry, 1) as i32,
        };
        let sparse = Self(Storage::Sparse(BTreeMap::new()));
        // SAFETY: The word that tells both kinds apart is initialized, and
        // no other word can be in the place of the capacity.
        let mark = unsafe { (&sparse as *const Self).cast::<u8>().add(offsets.capacity as usize).cast::<isize>().read() };
        (mark < 0).then_some(offsets)
    }

    pub(super) fn with_capacity(capacity: usize) -> Self {
        Self(Storage::Packed(Run::with_capacity(capacity)))
    }

    /// Full dense arrays can shift a suffix without cloning its values.
    /// Callers must renumber the suffix before returning to the VM.
    pub(super) fn dense(&mut self, length: usize) -> Option<&mut Run> {
        match &mut self.0 {
            Storage::Packed(run)
                if run.len() == length && run.front().is_none_or(|entry| entry.0 == 0) =>
            {
                Some(run)
            }
            _ => None,
        }
    }

    pub fn len(&self) -> usize {
        match &self.0 {
            Storage::Packed(run) => run.len(),
            Storage::Sparse(map) => map.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    #[inline]
    pub fn get(&self, index: &usize) -> Option<&JsValue> {
        match &self.0 {
            Storage::Packed(run) => {
                let offset = index.checked_sub(run.front()?.0)?;
                Some(&run.get(offset)?.1)
            }
            Storage::Sparse(map) => map.get(index),
        }
    }

    pub fn get_mut(&mut self, index: &usize) -> Option<&mut JsValue> {
        match &mut self.0 {
            Storage::Packed(run) => {
                let offset = index.checked_sub(run.front()?.0)?;
                Some(&mut run.get_mut(offset)?.1)
            }
            Storage::Sparse(map) => map.get_mut(index),
        }
    }

    pub fn contains_key(&self, index: &usize) -> bool {
        self.get(index).is_some()
    }

    pub fn insert(&mut self, index: usize, value: JsValue) -> Option<JsValue> {
        if let Storage::Packed(run) = &mut self.0 {
            let first = run.front().map_or(index, |entry| entry.0);
            if let Some(offset) = index.checked_sub(first) {
                if offset == run.len() {
                    run.push_back((index, value));
                    return None;
                }
                if let Some(entry) = run.get_mut(offset) {
                    return Some(core::mem::replace(&mut entry.1, value));
                }
            } else if index == first - 1 {
                run.push_front((index, value));
                return None;
            }
        }
        self.sparse().insert(index, value)
    }

    pub fn remove(&mut self, index: &usize) -> Option<JsValue> {
        if let Storage::Packed(run) = &mut self.0 {
            let offset = index.checked_sub(run.front()?.0)?;
            if offset >= run.len() {
                return None;
            }
            if offset == run.len() - 1 {
                return run.pop_back().map(|entry| entry.1);
            }
            if offset == 0 {
                return run.pop_front().map(|entry| entry.1);
            }
        }
        self.sparse().remove(index)
    }

    fn sparse(&mut self) -> &mut BTreeMap<usize, JsValue> {
        if let Storage::Packed(run) = &mut self.0 {
            self.0 = Storage::Sparse(core::mem::take(run).into_iter().collect());
        }
        let Storage::Sparse(map) = &mut self.0 else {
            unreachable!()
        };
        map
    }

    pub fn pop_first(&mut self) -> Option<(usize, JsValue)> {
        match &mut self.0 {
            Storage::Packed(run) => run.pop_front(),
            Storage::Sparse(map) => map.pop_first(),
        }
    }

    pub(super) fn truncate(&mut self, length: usize) {
        if length == 0 {
            return self.clear();
        }
        match &mut self.0 {
            Storage::Packed(run) => {
                let first = run.front().map_or(0, |entry| entry.0);
                run.truncate(length.saturating_sub(first));
            }
            Storage::Sparse(map) => drop(map.split_off(&length)),
        }
    }

    pub fn range(&self, range: impl RangeBounds<usize>) -> Entries<'_> {
        match &self.0 {
            Storage::Packed(run) => {
                let first = run.front().map_or(0, |entry| entry.0);
                let offset = |index: usize| index.saturating_sub(first).min(run.len());
                let start = match range.start_bound() {
                    Bound::Unbounded => 0,
                    Bound::Included(&n) => offset(n),
                    Bound::Excluded(&n) => offset(n.saturating_add(1)),
                };
                let end = match range.end_bound() {
                    Bound::Unbounded => run.len(),
                    Bound::Included(&n) => offset(n.saturating_add(1)),
                    Bound::Excluded(&n) => offset(n),
                };
                Entries::Packed(run.range(start..end))
            }
            Storage::Sparse(map) => Entries::Sparse(map.range(range)),
        }
    }

    pub fn iter(&self) -> Entries<'_> {
        self.range(0..)
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &usize> {
        self.iter().map(|(index, _)| index)
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &JsValue> {
        self.iter().map(|(_, value)| value)
    }

    pub fn into_values(self) -> impl Iterator<Item = JsValue> {
        self.into_iter().map(|(_, value)| value)
    }
}

impl Index<&usize> for Elements {
    type Output = JsValue;
    fn index(&self, index: &usize) -> &Self::Output {
        self.get(index).expect("missing array element")
    }
}

pub enum Entries<'a> {
    Packed(vec_deque::Iter<'a, (usize, JsValue)>),
    Sparse(btree_map::Range<'a, usize, JsValue>),
}

impl<'a> Iterator for Entries<'a> {
    type Item = (&'a usize, &'a JsValue);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Packed(iter) => iter.next().map(|(index, value)| (index, value)),
            Self::Sparse(iter) => iter.next(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Packed(iter) => iter.size_hint(),
            Self::Sparse(iter) => iter.size_hint(),
        }
    }
}

impl DoubleEndedIterator for Entries<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        match self {
            Self::Packed(iter) => iter.next_back().map(|(index, value)| (index, value)),
            Self::Sparse(iter) => iter.next_back(),
        }
    }
}

impl<'a> IntoIterator for &'a Elements {
    type Item = (&'a usize, &'a JsValue);
    type IntoIter = Entries<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub enum IntoEntries {
    Packed(vec_deque::IntoIter<(usize, JsValue)>),
    Sparse(btree_map::IntoIter<usize, JsValue>),
}

impl Iterator for IntoEntries {
    type Item = (usize, JsValue);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Packed(iter) => iter.next(),
            Self::Sparse(iter) => iter.next(),
        }
    }
}

impl IntoIterator for Elements {
    type Item = (usize, JsValue);
    type IntoIter = IntoEntries;
    fn into_iter(self) -> Self::IntoIter {
        match self.0 {
            Storage::Packed(run) => IntoEntries::Packed(run.into_iter()),
            Storage::Sparse(map) => IntoEntries::Sparse(map.into_iter()),
        }
    }
}
