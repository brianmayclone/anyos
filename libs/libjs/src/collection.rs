// SPDX-License-Identifier: MIT
//! Insertion-ordered storage of Map and Set with indexed lookup.
//!
//! Deleting leaves a gap, so live iterators keep their position when the
//! collection changes during iteration (ES2023 §24.1.3.5). Gaps are only
//! compacted while no iterator shares the storage.
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::value::JsValue;

#[derive(Clone, Debug, Default)]
pub struct Collection {
    strings: BTreeMap<String, usize>,
    others: BTreeMap<(u8, u64), usize>,
    entries: Vec<Option<(JsValue, JsValue)>>,
    live: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IterKind {
    Keys,
    Values,
    Entries,
}

/// What a built-in iterator reads.
#[derive(Clone, Debug)]
pub enum Source {
    Done,
    Collection(Shared),
    /// An array or anything else with a length.
    Indexed(JsValue),
    List(Vec<JsValue>),
    Helper(Box<crate::vm::iterators::Helper>),
}

pub enum Step {
    Value(JsValue),
    End,
    /// The step runs code of the script.
    Read,
}

/// Position of a built-in iterator. An exhausted iterator drops its source.
#[derive(Clone, Debug)]
pub struct Cursor {
    pub source: Source,
    pub next: usize,
    pub kind: IterKind,
}

pub type Shared = Rc<RefCell<Collection>>;

/// Native state of Map, Set and their iterators, outside the property table.
#[derive(Clone, Debug)]
pub enum Slot {
    Map(Shared),
    Set(Shared),
    Cursor(Box<Cursor>),
    /// The compiled matcher of a RegExp.
    Pattern(Rc<crate::regexp::Regex>),
}

enum Key {
    Text(String),
    Other(u8, u64),
}

/// SameValueZero as an ordered key. Objects are identified by address; their
/// entry keeps them alive, so an address cannot be reused while indexed.
fn other_key(value: &JsValue) -> Key {
    let address = |pointer: *const u8| pointer as usize as u64;
    match value {
        JsValue::Undefined | JsValue::Empty => Key::Other(0, 0),
        JsValue::Null => Key::Other(1, 0),
        JsValue::Bool(value) => Key::Other(2, *value as u64),
        JsValue::Number(value) => Key::Other(3, if value.is_nan() {
            f64::NAN.to_bits()
        } else {
            (*value + 0.0).to_bits()
        }),
        JsValue::Object(object) => Key::Other(4, address(Rc::as_ptr(object).cast())),
        JsValue::Array(array) => Key::Other(5, address(Rc::as_ptr(array).cast())),
        JsValue::Function(function) => Key::Other(6, address(Rc::as_ptr(function).cast())),
        // The prefix separates 1n from "1".
        JsValue::BigInt(_) => Key::Text(alloc::format!("\0bigint {}", value.to_js_string())),
        JsValue::String(text) => Key::Text(text.clone().into()),
    }
}

impl Collection {
    pub fn len(&self) -> usize {
        self.live
    }

    fn find(&self, key: &JsValue) -> Option<usize> {
        if let JsValue::String(text) = key {
            return self.strings.get(text.as_str()).copied();
        }
        match other_key(key) {
            Key::Text(text) => self.strings.get(&text).copied(),
            Key::Other(kind, bits) => self.others.get(&(kind, bits)).copied(),
        }
    }

    pub fn has(&self, key: &JsValue) -> bool {
        self.find(key).is_some()
    }

    pub fn get(&self, key: &JsValue) -> Option<JsValue> {
        self.entries[self.find(key)?].as_ref().map(|(_, value)| value.clone())
    }

    pub fn set(&mut self, key: JsValue, value: JsValue) {
        if let Some(index) = self.find(&key) {
            if let Some(entry) = &mut self.entries[index] {
                entry.1 = value;
            }
            return;
        }
        let index = self.entries.len();
        match other_key(&key) {
            Key::Text(text) => self.strings.insert(text, index),
            Key::Other(kind, bits) => self.others.insert((kind, bits), index),
        };
        // -0 is stored as +0.
        let key = if let JsValue::Number(n) = key { JsValue::Number(n + 0.0) } else { key };
        self.entries.push(Some((key, value)));
        self.live += 1;
    }

    fn remove(&mut self, key: &JsValue) -> bool {
        let index = match other_key(key) {
            Key::Text(text) => self.strings.remove(&text),
            Key::Other(kind, bits) => self.others.remove(&(kind, bits)),
        };
        let Some(index) = index else { return false };
        self.entries[index] = None;
        self.live -= 1;
        true
    }

    fn compact(&mut self) {
        let mut moved = Vec::with_capacity(self.entries.len());
        let mut next = 0;
        for entry in &self.entries {
            moved.push(next);
            next += entry.is_some() as usize;
        }
        self.entries.retain(Option::is_some);
        self.strings.values_mut().chain(self.others.values_mut()).for_each(|i| *i = moved[*i]);
    }

    pub fn entries(&self) -> impl Iterator<Item = &(JsValue, JsValue)> {
        self.entries.iter().flatten()
    }

    pub fn keys(&self) -> Vec<JsValue> {
        self.entries().map(|(key, _)| key.clone()).collect()
    }

    /// First entry at or after `position`, with the position following it.
    pub fn next_from(&self, position: usize) -> Option<(usize, JsValue, JsValue)> {
        let offset = self.entries.get(position..)?.iter().position(Option::is_some)?;
        let (key, value) = self.entries[position + offset].clone()?;
        Some((position + offset + 1, key, value))
    }

    /// Release every value, for the disposal of a document.
    pub fn take_values(&mut self) -> Vec<JsValue> {
        let entries = core::mem::take(self).entries;
        entries.into_iter().flatten().flat_map(|(key, value)| [key, value]).collect()
    }
}

pub fn delete(shared: &Shared, key: &JsValue) -> bool {
    let removed = shared.borrow_mut().remove(key);
    if Rc::strong_count(shared) == 1 {
        let mut storage = shared.borrow_mut();
        if storage.entries.len() > 32 && storage.live < storage.entries.len() / 2 {
            storage.compact();
        }
    }
    removed
}

pub fn clear(shared: &Shared) {
    let positions = if Rc::strong_count(shared) == 1 { 0 } else { shared.borrow().entries.len() };
    let mut storage = shared.borrow_mut();
    *storage = Collection::default();
    storage.entries.resize(positions, None);
}

impl Cursor {
    pub fn new(source: Source, kind: IterKind) -> Self {
        Cursor { source, next: 0, kind }
    }

    pub fn step(&mut self) -> Step {
        let index = self.next;
        let found = match &mut self.source {
            Source::Done => return Step::End,
            Source::Helper(_) => return Step::Read,
            Source::Collection(shared) => shared.borrow().next_from(index),
            Source::List(items) => {
                items.get_mut(index).map(|item| (index + 1, JsValue::Undefined, core::mem::replace(item, JsValue::Undefined)))
            }
            Source::Indexed(JsValue::Array(array)) => {
                let array = array.borrow();
                match array.elements.get(&index) {
                    Some(value) if index < array.length => {
                        Some((index + 1, JsValue::Number(index as f64), value.clone()))
                    }
                    // A hole or an accessor.
                    _ if index < array.length => return Step::Read,
                    _ => None,
                }
            }
            Source::Indexed(_) => return Step::Read,
        };
        let Some((next, key, value)) = found else {
            self.source = Source::Done;
            return Step::End;
        };
        self.next = next;
        Step::Value(match self.kind {
            IterKind::Keys => key,
            IterKind::Values => value,
            IterKind::Entries => JsValue::new_array(alloc::vec![key, value]),
        })
    }
}

impl Slot {
    pub fn storage(&self) -> Option<&Shared> {
        match self {
            Slot::Map(shared) | Slot::Set(shared) => Some(shared),
            Slot::Cursor(cursor) => match &cursor.source {
                Source::Collection(shared) => Some(shared),
                _ => None,
            },
            Slot::Pattern(_) => None,
        }
    }
}
