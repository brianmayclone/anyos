// SPDX-License-Identifier: MIT
//! Shared immutable text for string values and property names.
//!
//! Strings are passed around far more often than they are built. A clone only
//! counts a reference, and the hash used by property tables is kept with the
//! text. Appending to text without other owners happens in place.

use crate::units;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::Cell;
use core::{borrow::Borrow, cmp::Ordering, fmt, ops::Deref};

struct Shared {
    text: String,
    /// Zero until the first use as a property name.
    hash: Cell<u32>,
    /// Length in UTF-16 code units plus one, or zero until it was counted.
    units: Cell<u32>,
    /// A character start as (code unit, byte), where the last access was.
    /// Loops over text that is not ASCII continue from there.
    cursor: Cell<(u32, u32)>,
}

/// Bytes and UTF-16 code units of the character starting at `at`.
#[inline]
fn width(bytes: &[u8], at: usize) -> (usize, usize) {
    match bytes[at] {
        0..=0x7F => (1, 1),
        0x80..=0xDF => (2, 1),
        0xE0..=0xEF => (3, 1),
        // The last private-use characters stand for lone surrogates.
        0xF4 if bytes[at + 1] == 0x8F && bytes[at + 2] >= 0xA0 => (4, 1),
        _ => (4, 2),
    }
}

#[derive(Clone)]
pub struct JsStr(Rc<Shared>);

impl JsStr {
    pub fn new(text: String) -> Self {
        Self(Rc::new(Shared { text, hash: Cell::new(0), units: Cell::new(0), cursor: Cell::new((0, 0)) }))
    }

    #[inline]
    pub(crate) fn key_hash(&self) -> u32 {
        match self.0.hash.get() {
            0 => {
                let hash = crate::table::hash(&self.0.text);
                self.0.hash.set(hash);
                hash
            }
            hash => hash,
        }
    }

    #[inline]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// Text to change. It is copied first if there are other owners.
    pub fn make_mut(&mut self) -> &mut String {
        if Rc::get_mut(&mut self.0).is_none() {
            *self = Self::new(self.0.text.clone());
        }
        let shared = Rc::get_mut(&mut self.0).unwrap();
        shared.hash.set(0);
        shared.units.set(0);
        shared.cursor.set((0, 0));
        &mut shared.text
    }

    /// Add text at the end. A copy for other owners has room for it at once.
    pub(crate) fn append(&mut self, tail: &str) {
        if Rc::get_mut(&mut self.0).is_none() {
            let mut text = String::with_capacity(self.0.text.len() + tail.len());
            text.push_str(&self.0.text);
            *self = Self::new(text);
        }
        units::append(self.make_mut(), tail);
    }

    /// Length as scripts see it, in UTF-16 code units.
    #[inline]
    pub fn unit_len(&self) -> usize {
        match self.0.units.get() {
            0 => {
                let len = units::len(&self.0.text);
                self.0.units.set(len as u32 + 1);
                len
            }
            len => len as usize - 1,
        }
    }

    /// Whether bytes and code units are the same.
    #[inline]
    fn plain(&self) -> bool {
        self.unit_len() == self.0.text.len()
    }

    /// The byte where the character with code unit `index` starts, and
    /// whether `index` is the second half of a surrogate pair.
    fn locate(&self, index: usize) -> (usize, bool) {
        if index >= self.unit_len() {
            return (self.0.text.len(), false);
        }
        if self.plain() {
            return (index, false);
        }
        let bytes = self.0.text.as_bytes();
        let (unit, byte) = self.0.cursor.get();
        let (mut unit, mut byte) = (unit as usize, byte as usize);
        if index < unit / 2 {
            (unit, byte) = (0, 0);
        }
        while index < unit {
            byte -= 1;
            while bytes[byte] & 0xC0 == 0x80 {
                byte -= 1;
            }
            unit -= width(bytes, byte).1;
        }
        loop {
            let (size, count) = width(bytes, byte);
            if index < unit + count {
                self.0.cursor.set((unit as u32, byte as u32));
                return (byte, index > unit);
            }
            unit += count;
            byte += size;
        }
    }

    /// The code unit at `index`.
    pub fn unit_at(&self, index: usize) -> Option<u16> {
        if index >= self.unit_len() {
            return None;
        }
        let (byte, second) = self.locate(index);
        units::units(&self.0.text[byte..]).nth(second as usize)
    }

    /// The one-unit string at `index`, as returned by `s[index]`.
    pub fn char_at(&self, index: usize) -> Option<String> {
        self.unit_at(index).map(|unit| String::from(units::unit_char(unit)))
    }

    /// The code units from `start` up to `end`.
    pub fn unit_slice(&self, start: usize, end: usize) -> String {
        let end = end.min(self.unit_len());
        if start >= end {
            return String::new();
        }
        let ((mut from, tail), (to, head)) = (self.locate(start), self.locate(end));
        let mut out = String::with_capacity(to - from + 4);
        if tail {
            out.extend(self.unit_at(start).map(units::unit_char));
            from += 4;
        }
        out.push_str(&self.0.text[from..to]);
        if head {
            out.extend(self.unit_at(end - 1).map(units::unit_char));
        }
        out
    }

    /// Whether `part` can begin or end inside a surrogate pair of this text.
    fn splits_pairs(&self, part: &str) -> bool {
        !self.plain()
            && (part.chars().next().and_then(units::lone).is_some_and(|unit| unit >= 0xDC00)
                || part.chars().next_back().and_then(units::lone).is_some_and(|unit| unit < 0xDC00))
    }

    /// The first code unit at or after `from` where `part` starts.
    pub fn unit_find(&self, part: &str, from: usize) -> Option<usize> {
        if from > self.unit_len() {
            return None;
        }
        if self.splits_pairs(part) {
            let (text, part) = (units::unit_vec(&self.0.text), units::unit_vec(part));
            return (from..(text.len() + 1).saturating_sub(part.len())).find(|&at| text[at..].starts_with(&part));
        }
        if part.is_empty() {
            return Some(from);
        }
        let (mut byte, second) = self.locate(from);
        let mut unit = from;
        if second {
            byte += 4;
            unit += 1;
        }
        let rest = &self.0.text[byte..];
        let found = rest.find(part)?;
        Some(unit + if self.plain() { found } else { units::len(&rest[..found]) })
    }

    /// The last code unit up to `from` where `part` starts.
    pub fn unit_rfind(&self, part: &str, from: usize) -> Option<usize> {
        if self.splits_pairs(part) {
            let (text, part) = (units::unit_vec(&self.0.text), units::unit_vec(part));
            let last = text.len().checked_sub(part.len())?.min(from);
            return (0..=last).rev().find(|&at| text[at..].starts_with(&part));
        }
        if part.is_empty() {
            return Some(from.min(self.unit_len()));
        }
        let text = &self.0.text;
        let mut end = (self.locate(from).0 + part.len()).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let found = text[..end].rfind(part)?;
        Some(if self.plain() { found } else { units::len(&text[..found]) })
    }
}

impl Deref for JsStr {
    type Target = String;

    #[inline]
    fn deref(&self) -> &String {
        &self.0.text
    }
}

impl Default for JsStr {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl From<String> for JsStr {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&String> for JsStr {
    fn from(text: &String) -> Self {
        Self::new(text.clone())
    }
}

impl From<&str> for JsStr {
    fn from(text: &str) -> Self {
        Self::new(String::from(text))
    }
}

impl From<char> for JsStr {
    fn from(text: char) -> Self {
        Self::new(String::from(text))
    }
}

impl From<JsStr> for String {
    fn from(text: JsStr) -> Self {
        match Rc::try_unwrap(text.0) {
            Ok(shared) => shared.text,
            Err(text) => text.text.clone(),
        }
    }
}

impl PartialEq for JsStr {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other) || self.0.text == other.0.text
    }
}

impl Eq for JsStr {}

impl PartialEq<str> for JsStr {
    fn eq(&self, other: &str) -> bool {
        self.0.text == other
    }
}

impl PartialEq<&str> for JsStr {
    fn eq(&self, other: &&str) -> bool {
        self.0.text == *other
    }
}

impl PartialEq<String> for JsStr {
    fn eq(&self, other: &String) -> bool {
        self.0.text == *other
    }
}

impl PartialEq<JsStr> for str {
    fn eq(&self, other: &JsStr) -> bool {
        self == other.0.text
    }
}

impl PartialEq<JsStr> for &str {
    fn eq(&self, other: &JsStr) -> bool {
        *self == other.0.text
    }
}

impl PartialEq<JsStr> for String {
    fn eq(&self, other: &JsStr) -> bool {
        *self == other.0.text
    }
}

impl PartialOrd for JsStr {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for JsStr {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.text.cmp(&other.0.text)
    }
}

impl core::hash::Hash for JsStr {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.0.text.hash(state)
    }
}

impl Borrow<str> for JsStr {
    fn borrow(&self) -> &str {
        &self.0.text
    }
}

impl Borrow<String> for JsStr {
    fn borrow(&self) -> &String {
        &self.0.text
    }
}

impl AsRef<str> for JsStr {
    fn as_ref(&self) -> &str {
        &self.0.text
    }
}

impl fmt::Display for JsStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.text, f)
    }
}

impl fmt::Debug for JsStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0.text, f)
    }
}

#[cfg(test)]
#[test]
fn unit_access_matches_a_plain_count() {
    use alloc::vec::Vec;
    let lone = units::from_units([0xD83D, 0x61, 0xDE00].into_iter());
    for text in ["", "abc", "a\u{e4}b\u{20ac}\u{1f600}c\u{1f600}\u{1f601}", "\u{e4}\u{e4}", lone.as_str()] {
        let shared = JsStr::from(text);
        let all: Vec<u16> = units::units(text).collect();
        assert_eq!(shared.unit_len(), all.len());
        // Forwards, backwards and jumping, so that the cursor moves all ways.
        let n = all.len();
        for at in (0..n + 2).chain((0..n + 2).rev()).chain((0..n * 3).map(|i| i * 5 % (n + 1))) {
            assert_eq!(shared.unit_at(at), all.get(at).copied(), "{text} {at}");
        }
        for start in 0..=n {
            for end in start..=n {
                let part = units::from_units(all[start..end].iter().copied());
                assert_eq!(shared.unit_slice(start, end), part, "{text} {start}..{end}");
                let hit = |at: &usize| all[*at..].starts_with(&all[start..end]);
                for from in 0..=n {
                    assert_eq!(shared.unit_find(&part, from), (from..=n).find(hit), "{text} {part} {from}");
                    assert_eq!(shared.unit_rfind(&part, from), (0..=from).rev().find(hit), "{text} {part} {from}");
                }
            }
        }
    }
    let mut grown = JsStr::from("\u{e4}b");
    assert_eq!(grown.unit_at(1), Some(98));
    grown.make_mut().insert(0, 'x');
    assert_eq!((grown.unit_len(), grown.unit_at(1)), (3, Some(0xE4)));
}
