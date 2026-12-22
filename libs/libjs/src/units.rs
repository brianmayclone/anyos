// SPDX-License-Identifier: MIT
//! UTF-16 view of JavaScript strings.
//!
//! The engine stores text as UTF-8, which cannot hold a lone surrogate.
//! D800..DFFF are therefore kept as U+10F800..U+10FFFF, the last 2048
//! private-use code points. All script-visible indexing must go through
//! this module. Text leaving the engine passes through `well_formed`.
use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

const LONE: u32 = 0x10_F800;

/// The surrogate represented by this character, if any.
#[inline]
pub fn lone(c: char) -> Option<u16> {
    let value = c as u32;
    (value >= LONE).then(|| (0xD800 + (value - LONE)) as u16)
}

/// One code unit as a storable character.
#[inline]
pub fn unit_char(unit: u16) -> char {
    let value = unit as u32;
    let stored = if (0xD800..0xE000).contains(&value) { LONE + (value - 0xD800) } else { value };
    char::from_u32(stored).unwrap_or('\u{FFFD}')
}

/// A code point from an escape or String.fromCodePoint. None above 10FFFF.
#[inline]
pub fn point_char(value: u32) -> Option<char> {
    if value <= 0xFFFF { Some(unit_char(value as u16)) } else { char::from_u32(value) }
}

/// Code point value as observed by script.
#[inline]
pub fn point(c: char) -> u32 {
    lone(c).map_or(c as u32, u32::from)
}

pub fn units(s: &str) -> impl Iterator<Item = u16> + '_ {
    s.chars().flat_map(|c| {
        let mut pair = [0u16; 2];
        let (first, second) = match lone(c) {
            Some(unit) => (unit, None),
            None => {
                let encoded = c.encode_utf16(&mut pair);
                (encoded[0], encoded.get(1).copied())
            }
        };
        core::iter::once(first).chain(second)
    })
}

pub fn len(s: &str) -> usize {
    if s.is_ascii() {
        return s.len();
    }
    s.chars().map(|c| if c as u32 >= 0x1_0000 && lone(c).is_none() { 2 } else { 1 }).sum()
}

/// One storable character per code unit.
pub fn unit_vec(s: &str) -> Vec<char> {
    if s.is_ascii() {
        return s.bytes().map(char::from).collect();
    }
    units(s).map(unit_char).collect()
}

/// Append one character, combining a split surrogate pair.
#[inline]
pub fn push(out: &mut String, c: char) {
    if let Some(low @ 0xDC00..=0xDFFF) = lone(c) {
        if let Some(high @ 0xD800..=0xDBFF) = out.chars().next_back().and_then(lone) {
            out.pop();
            let value = 0x1_0000 + (((high as u32) - 0xD800) << 10) + (low as u32 - 0xDC00);
            out.push(char::from_u32(value).unwrap_or('\u{FFFD}'));
            return;
        }
    }
    out.push(c);
}

/// String concatenation. A pair can be split across the two operands.
#[inline]
pub fn append(out: &mut String, tail: &str) {
    // Every stored surrogate starts with this lead byte.
    if tail.as_bytes().first() == Some(&0xF4) {
        let mut chars = tail.chars();
        if let Some(first) = chars.next() {
            push(out, first);
            out.push_str(chars.as_str());
        }
    } else {
        out.push_str(tail);
    }
}

pub fn collect(chars: &[char]) -> String {
    let mut out = String::with_capacity(chars.len());
    for &c in chars {
        push(&mut out, c);
    }
    out
}

pub fn from_units(units: impl Iterator<Item = u16>) -> String {
    let mut out = String::new();
    for unit in units {
        push(&mut out, unit_char(unit));
    }
    out
}

pub fn at(s: &str, index: usize) -> Option<u16> {
    if index >= s.len() {
        return None;
    }
    if s.as_bytes()[..=index].is_ascii() {
        return Some(s.as_bytes()[index] as u16);
    }
    units(s).nth(index)
}

/// The one-unit string at `index`, as returned by `s[index]`.
pub fn char_at(s: &str, index: usize) -> Option<String> {
    at(s, index).map(|unit| String::from(unit_char(unit)))
}

pub fn slice(s: &str, start: usize, end: usize) -> String {
    if s.is_ascii() {
        let end = end.min(s.len());
        return String::from(&s[start.min(end)..end]);
    }
    from_units(units(s).skip(start).take(end.saturating_sub(start)))
}

pub fn is_well_formed(s: &str) -> bool {
    !s.as_bytes().contains(&0xF4) || s.chars().all(|c| lone(c).is_none())
}

/// Replace lone surrogates for encoders, the network and the DOM parser.
pub fn well_formed(s: &str) -> Cow<'_, str> {
    if is_well_formed(s) {
        return Cow::Borrowed(s);
    }
    Cow::Owned(s.chars().map(|c| if lone(c).is_some() { '\u{FFFD}' } else { c }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surrogates_survive_splitting_and_joining() {
        let text = "a\u{1F600}\u{e9}";
        assert_eq!(len(text), 4);
        assert_eq!(units(text).collect::<Vec<_>>(), [0x61, 0xD83D, 0xDE00, 0xE9]);
        let (mut left, right) = (slice(text, 0, 2), slice(text, 2, 4));
        assert_eq!((len(&left), len(&right)), (2, 2));
        assert!(!is_well_formed(&left));
        assert_eq!(well_formed(&right), "\u{FFFD}\u{e9}");
        append(&mut left, &right);
        assert_eq!(left, text);
        assert_eq!(collect(&unit_vec(text)), text);
        for unit in 0..=u16::MAX {
            assert_eq!(at(&String::from(unit_char(unit)), 0), Some(unit));
        }
    }
}
