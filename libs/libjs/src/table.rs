// SPDX-License-Identifier: MIT
//! String-keyed storage of object properties.
//!
//! Property access dominates script execution, and most objects have few
//! properties. Entries stay in one block in insertion order. Up to eight are
//! found through one byte of their hash each, larger tables through an open
//! addressing index. The interface follows `BTreeMap`, except for the order.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::text::JsStr;
use crate::value::{JsValue, Property};

const SMALL: usize = 8;
/// Larger tables fill a gap with the last entry instead of moving the rest.
/// Objects enumerate by creation order and do not depend on this.
const ORDERED: usize = 64;

#[derive(Clone, Debug)]
pub struct Entry<V> {
    key: JsStr,
    hash: u32,
    value: V,
}

#[derive(Clone, Debug)]
pub struct Table<V> {
    entries: Vec<Entry<V>>,
    /// One hash byte per entry while there is no index. With an index, a bit
    /// for each hash that may be among the entries, see `filter`.
    tags: [u8; SMALL],
    /// Entry number plus one, or zero. The length is a power of two and at
    /// least twice the number of entries. Empty for small tables.
    index: Box<[u32]>,
}

impl<V> Default for Table<V> {
    fn default() -> Self {
        Self::new()
    }
}

/// Reuse one hash along a prototype chain, see `Table::get_hashed`.
#[inline]
pub(crate) fn hash(key: &str) -> u32 {
    const FACTOR: u64 = 0x9e37_79b9_7f4a_7c15;
    let bytes = key.as_bytes();
    let mut state = bytes.len() as u64;
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        state = (state.rotate_left(23) ^ word).wrapping_mul(FACTOR);
    }
    let mut tail = 0;
    for &byte in chunks.remainder() {
        tail = tail << 8 | byte as u64;
    }
    state = (state.rotate_left(23) ^ tail).wrapping_mul(FACTOR);
    (state >> 32) as u32
}

/// A name of the engine itself whose hash the compiler works out.
pub(crate) struct KnownName {
    text: &'static str,
    hash: u32,
}

impl KnownName {
    /// Does the same as `hash`, step by step because constants allow no more.
    const fn new(text: &'static str) -> Self {
        const FACTOR: u64 = 0x9e37_79b9_7f4a_7c15;
        let bytes = text.as_bytes();
        let mut state = bytes.len() as u64;
        let mut at = 0;
        while at + 8 <= bytes.len() {
            let mut word = 0;
            let mut i = 0;
            while i < 8 {
                word |= (bytes[at + i] as u64) << (8 * i);
                i += 1;
            }
            state = (state.rotate_left(23) ^ word).wrapping_mul(FACTOR);
            at += 8;
        }
        let mut tail = 0;
        while at < bytes.len() {
            tail = tail << 8 | bytes[at] as u64;
            at += 1;
        }
        state = (state.rotate_left(23) ^ tail).wrapping_mul(FACTOR);
        Self { text, hash: (state >> 32) as u32 }
    }
}

/// An object whose prototype was set as a property.
pub(crate) static PROTO: KnownName = KnownName::new("__proto__");
/// What an object offers instead of itself as JSON.
pub(crate) static TO_JSON: KnownName = KnownName::new("toJSON");
/// An object that takes no further properties.
pub(crate) static NON_EXTENSIBLE: KnownName = KnownName::new("__non_extensible__");
/// An object that ends its prototype chain on purpose.
pub(crate) static NULL_PROTO: KnownName = KnownName::new("__null_proto__");

/// Compare names, which are short, without a call.
#[inline]
fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let len = a.len();
    if len != b.len() {
        return false;
    }
    let word = |text: &[u8], at: usize| u64::from_le_bytes(text[at..at + 8].try_into().unwrap());
    match len {
        8..=16 => word(a, 0) == word(b, 0) && word(a, len - 8) == word(b, len - 8),
        0..=7 => a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b)) == 0,
        _ => a == b,
    }
}

#[inline]
fn tag(hash: u32) -> u8 {
    (hash >> 24) as u8
}

/// Most names looked up in a prototype are not there, and its index is far
/// away in memory. A single bit often tells.
#[inline]
fn filter(hash: u32) -> u64 {
    1 << (hash >> 26)
}

/// Where machine code finds the parts of a table, in bytes from its start.
#[derive(Clone, Copy)]
pub(crate) struct Offsets {
    pub entries: i32,
    pub count: i32,
    /// In bytes from the start of an entry.
    pub key: i32,
    pub value: i32,
    pub size: usize,
}

impl<V> Table<V> {
    /// The parts of a vector have no promised order, so a filled one tells.
    pub(crate) fn offsets(value: impl Fn() -> V) -> Option<Offsets> {
        let mut table = Self::new();
        table.entries.reserve_exact(7);
        for name in ["a", "b", "c"] {
            table.insert_key(String::from(name).into(), value());
        }
        let words = core::mem::size_of::<Vec<Entry<V>>>() / 8;
        if words != 3 || table.entries.capacity() == 3 {
            return None;
        }
        // SAFETY: A vector consists of an address and two numbers.
        let parts = unsafe { core::ptr::read(&table.entries as *const Vec<Entry<V>> as *const [usize; 3]) };
        let find = |wanted: usize| parts.iter().position(|&part| part == wanted).map(|at| at as i32 * 8);
        let start = core::mem::offset_of!(Self, entries) as i32;
        Some(Offsets {
            entries: start + find(table.entries.as_ptr() as usize)?,
            count: start + find(3)?,
            key: core::mem::offset_of!(Entry<V>, key) as i32,
            value: core::mem::offset_of!(Entry<V>, value) as i32,
            size: core::mem::size_of::<Entry<V>>(),
        })
    }

    /// The name as stored in the entry for it.
    pub(crate) fn stored(&self, key: &JsStr) -> Option<&JsStr> {
        self.find_hashed(key, key.key_hash()).map(|at| &self.entries[at].key)
    }

    pub(crate) fn position(&self, key: &str) -> Option<usize> {
        self.find(key)
    }

    /// Number of the entry with this name. One entry is tried first.
    #[inline]
    pub(crate) fn position_near(&self, key: &JsStr, hash: u32, guess: usize) -> Option<usize> {
        match self.entries.get(guess) {
            Some(entry) if entry.key.ptr_eq(key) => Some(guess),
            _ if self.entries.is_empty() => None,
            _ => self.find_hashed(key, hash),
        }
    }

    pub fn new() -> Self {
        Self { entries: Vec::new(), tags: [0; SMALL], index: Box::new([]) }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    fn find(&self, key: &str) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        self.find_hashed(key, hash(key))
    }

    #[inline]
    fn find_hashed(&self, key: &str, hash: u32) -> Option<usize> {
        // Names of one script share their text, so the address often decides.
        let same_name = |entry: &Entry<V>| {
            entry.hash == hash && (core::ptr::eq(entry.key.as_str(), key) || same_text(&entry.key, key))
        };
        if self.index.is_empty() {
            // Compare all tags at once: a zero byte marks an equal tag. A
            // borrow can mark a further byte, which the key check rejects.
            let same = u64::from_le_bytes(self.tags) ^ (tag(hash) as u64 * 0x0101_0101_0101_0101);
            let mut hits = same.wrapping_sub(0x0101_0101_0101_0101) & !same & 0x8080_8080_8080_8080;
            while hits != 0 {
                let at = hits.trailing_zeros() as usize / 8;
                match self.entries.get(at) {
                    Some(entry) if same_name(entry) => return Some(at),
                    Some(_) => hits &= hits - 1,
                    None => return None,
                }
            }
            return None;
        }
        if u64::from_le_bytes(self.tags) & filter(hash) == 0 {
            return None;
        }
        let mask = self.index.len() - 1;
        let mut slot = hash as usize & mask;
        loop {
            let at = (self.index[slot] as usize).checked_sub(1)?;
            let entry = &self.entries[at];
            if same_name(entry) {
                return Some(at);
            }
            slot = (slot + 1) & mask;
        }
    }

    /// Rebuild the tags or the index from the entries.
    fn rebuild(&mut self) {
        if self.entries.len() <= SMALL {
            self.index = Box::new([]);
            for (slot, entry) in self.tags.iter_mut().zip(&self.entries) {
                *slot = tag(entry.hash);
            }
            return;
        }
        let size = (self.entries.len() * 4).next_power_of_two();
        if self.index.len() == size {
            self.index.fill(0);
        } else {
            self.index = alloc::vec![0; size].into_boxed_slice();
        }
        self.tags = [0; SMALL];
        for at in 0..self.entries.len() {
            self.link(at);
        }
    }

    /// Prepare an empty table for about so many names.
    pub(crate) fn expect(&mut self, count: usize) {
        debug_assert!(self.entries.is_empty());
        self.entries.reserve_exact(count);
        if count > SMALL {
            self.index = alloc::vec![0; (count * 4).next_power_of_two()].into_boxed_slice();
        }
    }

    fn link(&mut self, at: usize) {
        let mask = self.index.len() - 1;
        let mut slot = self.entries[at].hash as usize & mask;
        while self.index[slot] != 0 {
            slot = (slot + 1) & mask;
        }
        self.index[slot] = at as u32 + 1;
        // The bit of a removed name stays until the next rebuild.
        self.tags = (u64::from_le_bytes(self.tags) | filter(self.entries[at].hash)).to_le_bytes();
    }

    fn push(&mut self, key: JsStr, hash: u32, value: V) -> usize {
        self.entries.push(Entry { key, hash, value });
        self.index_last(hash)
    }

    /// Make the entry just appended known to lookups.
    fn index_last(&mut self, hash: u32) -> usize {
        let at = self.entries.len() - 1;
        if at < SMALL && self.index.is_empty() {
            self.tags[at] = tag(hash);
        } else if (at + 1) * 2 > self.index.len() {
            self.rebuild();
        } else {
            self.link(at);
        }
        at
    }

    /// Take one entry out of the index and close the probe sequence.
    fn unlink(&mut self, at: usize) {
        let mask = self.index.len() - 1;
        let mut gap = self.entries[at].hash as usize & mask;
        while self.index[gap] as usize != at + 1 {
            gap = (gap + 1) & mask;
        }
        let mut slot = gap;
        loop {
            slot = (slot + 1) & mask;
            let Some(other) = (self.index[slot] as usize).checked_sub(1) else { break };
            let home = self.entries[other].hash as usize & mask;
            if slot.wrapping_sub(home) & mask >= slot.wrapping_sub(gap) & mask {
                self.index[gap] = self.index[slot];
                gap = slot;
            }
        }
        self.index[gap] = 0;
    }

    #[inline]
    pub fn get(&self, key: &str) -> Option<&V> {
        self.find(key).map(|at| &self.entries[at].value)
    }

    #[inline]
    pub(crate) fn get_hashed(&self, key: &str, hash: u32) -> Option<&V> {
        if self.entries.is_empty() {
            return None;
        }
        self.find_hashed(key, hash).map(|at| &self.entries[at].value)
    }

    #[inline]
    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        self.find(key).map(|at| &mut self.entries[at].value)
    }

    /// Look up a name whose hash may already be known.
    #[inline]
    pub fn get_key(&self, key: &JsStr) -> Option<&V> {
        self.get_hashed(key, key.key_hash())
    }

    #[inline]
    pub fn get_key_mut(&mut self, key: &JsStr) -> Option<&mut V> {
        if self.entries.is_empty() {
            return None;
        }
        self.find_hashed(key, key.key_hash()).map(|at| &mut self.entries[at].value)
    }

    pub fn get_key_value(&self, key: &str) -> Option<(&JsStr, &V)> {
        self.find(key).map(|at| (&self.entries[at].key, &self.entries[at].value))
    }

    #[inline]
    /// The entry stored as number `index`.
    pub(crate) fn at(&self, index: usize) -> Option<(&JsStr, &V)> {
        self.entries.get(index).map(|entry| (&entry.key, &entry.value))
    }

    pub(crate) fn value_at_mut(&mut self, index: usize) -> &mut V {
        &mut self.entries[index].value
    }

    /// `contains_key` for a name the engine knows beforehand.
    #[inline]
    pub(crate) fn has(&self, name: &KnownName) -> bool {
        self.get_hashed(name.text, name.hash).is_some()
    }

    /// `get` for such a name.
    #[inline]
    pub(crate) fn get_known(&self, name: &KnownName) -> Option<&V> {
        self.get_hashed(name.text, name.hash)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.find(key).is_some()
    }

    pub fn insert(&mut self, key: String, value: V) -> Option<V> {
        self.insert_key(key.into(), value)
    }

    /// Insert under a name whose hash may already be known.
    pub fn insert_key(&mut self, key: JsStr, value: V) -> Option<V> {
        let hash = key.key_hash();
        if let Some(at) = self.find_hashed(&key, hash) {
            return Some(core::mem::replace(&mut self.entries[at].value, value));
        }
        self.push(key, hash, value);
        None
    }

    pub fn get_or_insert_with(&mut self, key: String, value: impl FnOnce() -> V) -> &mut V {
        let hash = hash(&key);
        let at = match self.find_hashed(&key, hash) {
            Some(at) => at,
            None => self.push(key.into(), hash, value()),
        };
        &mut self.entries[at].value
    }

    pub fn remove(&mut self, key: &str) -> Option<V> {
        let at = self.find(key)?;
        if self.entries.len() <= ORDERED {
            let entry = self.entries.remove(at);
            self.rebuild();
            return Some(entry.value);
        }
        self.unlink(at);
        let last = self.entries.len() - 1;
        if at != last {
            self.unlink(last);
        }
        let entry = self.entries.swap_remove(at);
        if at != last {
            self.link(at);
        }
        Some(entry.value)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&JsStr, &mut V) -> bool) {
        let before = self.entries.len();
        self.entries.retain_mut(|entry| keep(&entry.key, &mut entry.value));
        if self.entries.len() != before {
            self.rebuild();
        }
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    pub fn append(&mut self, other: &mut Self) {
        for entry in core::mem::take(other).entries {
            match self.find_hashed(&entry.key, entry.hash) {
                Some(at) => self.entries[at].value = entry.value,
                None => {
                    self.push(entry.key, entry.hash, entry.value);
                }
            }
        }
    }

    pub fn iter(&self) -> Iter<'_, V> {
        Iter(self.entries.iter())
    }

    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = (&JsStr, &mut V)> {
        self.entries.iter_mut().map(|entry| (&entry.key, &mut entry.value))
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &JsStr> + Clone {
        self.entries.iter().map(|entry| &entry.key)
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &V> {
        self.entries.iter().map(|entry| &entry.value)
    }

    pub fn into_values(self) -> impl Iterator<Item = V> {
        self.entries.into_iter().map(|entry| entry.value)
    }

    pub fn values_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut V> {
        self.entries.iter_mut().map(|entry| &mut entry.value)
    }
}

pub struct Iter<'a, V>(core::slice::Iter<'a, Entry<V>>);

impl<'a, V> Iterator for Iter<'a, V> {
    type Item = (&'a JsStr, &'a V);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|entry| (&entry.key, &entry.value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<V> DoubleEndedIterator for Iter<'_, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|entry| (&entry.key, &entry.value))
    }
}

impl<'a, V> IntoIterator for &'a Table<V> {
    type Item = (&'a JsStr, &'a V);
    type IntoIter = Iter<'a, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<V> IntoIterator for Table<V> {
    type Item = (JsStr, V);
    type IntoIter = core::iter::Map<alloc::vec::IntoIter<Entry<V>>, fn(Entry<V>) -> (JsStr, V)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter().map(|entry| (entry.key, entry.value))
    }
}

impl<V> FromIterator<(String, V)> for Table<V> {
    fn from_iter<I: IntoIterator<Item = (String, V)>>(items: I) -> Self {
        let mut table = Self::new();
        table.extend(items);
        table
    }
}

impl<V> Extend<(String, V)> for Table<V> {
    fn extend<I: IntoIterator<Item = (String, V)>>(&mut self, items: I) {
        for (key, value) in items {
            self.insert(key, value);
        }
    }
}

impl Table<Property> {
    pub(crate) fn reserve(&mut self, count: usize) {
        self.entries.reserve_exact(count);
    }

    /// Append a plain data property under a name known to be missing. Its
    /// fields are written in place: a copy of the finished entry would have
    /// to wait for the preceding small stores.
    pub(crate) fn push_data(&mut self, key: JsStr, value: JsValue, order: u32) {
        use core::ptr::addr_of_mut;
        let hash = key.key_hash();
        debug_assert!(self.find_hashed(&key, hash).is_none());
        if self.entries.len() == self.entries.capacity() {
            self.entries.reserve(4);
        }
        // SAFETY: There is room for one more entry, and every field is
        // written before the entry becomes part of the list.
        unsafe {
            let at = self.entries.len();
            let entry = self.entries.as_mut_ptr().add(at);
            addr_of_mut!((*entry).key).write(key);
            addr_of_mut!((*entry).hash).write(hash);
            let property = addr_of_mut!((*entry).value);
            value.store(addr_of_mut!((*property).value));
            addr_of_mut!((*property).order).write(order);
            addr_of_mut!((*property).writable).write(true);
            addr_of_mut!((*property).enumerable).write(true);
            addr_of_mut!((*property).configurable).write(true);
            addr_of_mut!((*property).accessors).write(None);
            self.entries.set_len(at + 1);
        }
        self.index_last(hash);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;
    use alloc::format;

    #[test]
    fn a_prepared_table_works_like_any_other() {
        for expected in [0, 3, 8, 9, 40] {
            let mut table = Table::new();
            table.expect(expected);
            assert!(table.get("n0").is_none());
            for at in 0..30 {
                assert!(table.insert(format!("n{at}"), at).is_none());
                assert_eq!(table.insert(format!("n{at}"), at), Some(at));
            }
            for at in (0..30).step_by(3) {
                assert_eq!(table.remove(&format!("n{at}")), Some(at));
            }
            for at in 0..30 {
                assert_eq!(table.get(&format!("n{at}")).copied(), (at % 3 != 0).then_some(at));
            }
        }
    }

    #[test]
    fn known_names_have_the_usual_hash() {
        for name in [&PROTO, &NON_EXTENSIBLE, &NULL_PROTO, &KnownName::new(""), &KnownName::new("12345678")] {
            assert_eq!(name.hash, hash(name.text));
        }
    }

    #[test]
    fn names_differ_in_any_place() {
        for len in 0..40 {
            let name = "n".repeat(len);
            assert!(same_text(&name, &name.clone()));
            assert!(!same_text(&name, &"n".repeat(len + 1)));
            for at in 0..len {
                let mut other = name.clone().into_bytes();
                other[at] = b'm';
                assert!(!same_text(&name, core::str::from_utf8(&other).unwrap()));
            }
        }
    }

    #[test]
    fn behaves_like_a_sorted_map_under_random_changes() {
        for (keys, steps) in [(6, 4_000), (40, 8_000), (3_000, 60_000)] {
            let mut table = Table::new();
            let mut model = BTreeMap::new();
            let mut seed = 99u32;
            for step in 0..steps {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let key = format!("key-{}", (seed >> 12) as usize % keys);
                match (seed >> 8) % 5 {
                    0 | 1 | 2 => assert_eq!(table.insert(key.clone(), step), model.insert(key, step)),
                    3 => assert_eq!(table.remove(&key), model.remove(&key)),
                    _ => assert_eq!(table.get(&key), model.get(&key)),
                }
                assert_eq!(table.len(), model.len());
            }
            let mut all: Vec<_> = table.iter().collect();
            all.sort();
            assert!(all.into_iter().map(|(key, value)| (&**key, value)).eq(model.iter()));
            assert!(model.iter().all(|(key, value)| table.get(key) == Some(value)));
            table.retain(|_, value| *value % 2 == 0);
            model.retain(|_, value| *value % 2 == 0);
            assert!((0..keys).all(|n| {
                let key = format!("key-{n}");
                table.get(&key) == model.get(&key)
            }));
        }
    }

    #[test]
    fn small_tables_keep_insertion_order() {
        let mut table: Table<u8> = ["z", "b", "y", "a"].iter().map(|k| (String::from(*k), 0)).collect();
        table.remove("b");
        table.insert(String::from("b"), 1);
        assert!(table.keys().eq(["z", "y", "a", "b"]));
    }
}
