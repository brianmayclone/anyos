//! Translations in a form in which a program only looks up what it shows.
//!
//! `scripts/build_translations.py` makes these files from the JSON files:
//! the magic, the number of texts, the sizes of the JSON file and of the one
//! it falls back on, a reserved field, then for each text the position and
//! length of the English and of the translated wording, sorted by the bytes
//! of the English one. All numbers are little endian `u32`.

use alloc::vec::Vec;

const MAGIC: &[u8; 8] = b"ANYTR001";
const HEADER: usize = 24;
const ENTRY: usize = 16;

pub struct Catalog {
    bytes: Vec<u8>,
    count: usize,
}

impl Catalog {
    /// `None` if this is no catalogue, or one of other JSON files than those
    /// with the given sizes.
    pub fn new(bytes: Vec<u8>, own: u32, fallback: u32) -> Option<Self> {
        let count = number(&bytes, 8)? as usize;
        let known = bytes.starts_with(MAGIC)
            && count > 0
            && number(&bytes, 12) == Some(own)
            && number(&bytes, 16) == Some(fallback)
            && bytes.len() >= count.checked_mul(ENTRY)?.checked_add(HEADER)?;
        known.then_some(Self { bytes, count })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        let (mut from, mut to) = (0, self.count);
        while from < to {
            let middle = from + (to - from) / 2;
            let entry = HEADER + middle * ENTRY;
            match self.text(entry)?.cmp(key.as_bytes()) {
                core::cmp::Ordering::Less => from = middle + 1,
                core::cmp::Ordering::Greater => to = middle,
                core::cmp::Ordering::Equal => return core::str::from_utf8(self.text(entry + 8)?).ok(),
            }
        }
        None
    }

    fn text(&self, at: usize) -> Option<&[u8]> {
        let start = number(&self.bytes, at)? as usize;
        let end = start.checked_add(number(&self.bytes, at + 4)? as usize)?;
        self.bytes.get(start..end)
    }
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
