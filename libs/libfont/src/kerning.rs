// SPDX-License-Identifier: MIT
//! Pair kerning from the OpenType GPOS table.
//!
//! Only horizontal pair adjustments of the `kern` feature are read, in both
//! subtable formats and through extension lookups. All offsets are checked
//! because web pages supply fonts too.

use alloc::vec::Vec;

const ASCII: usize = 95;
const UNKNOWN: i16 = i16::MIN;

pub struct Kerning {
    /// Absolute offsets of the pair subtables, grouped by lookup.
    lookups: Vec<Vec<usize>>,
    /// Pairs of printable ASCII, filled on first use.
    ascii: Vec<i16>,
}

pub(crate) fn u16_at(d: &[u8], p: usize) -> Option<usize> {
    Some(u16::from_be_bytes(d.get(p..p + 2)?.try_into().ok()?) as usize)
}
pub(crate) fn u32_at(d: &[u8], p: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(p..p + 4)?.try_into().ok()?) as usize)
}

impl Kerning {
    pub fn parse(d: &[u8]) -> Option<Self> {
        let tables = u16_at(d, 4)?;
        let rec = (0..tables).map(|i| 12 + i * 16).find(|&r| d.get(r..r + 4) == Some(b"GPOS"))?;
        let gpos = u32_at(d, rec + 8)?;
        let features = gpos + u16_at(d, gpos + 6)?;
        let list = gpos + u16_at(d, gpos + 8)?;
        let mut ids = Vec::new();
        for i in 0..u16_at(d, features)? {
            let item = features + 2 + i * 6;
            if d.get(item..item + 4)? != b"kern" { continue; }
            let feature = features + u16_at(d, item + 4)?;
            for j in 0..u16_at(d, feature + 2)? {
                let id = u16_at(d, feature + 4 + j * 2)?;
                if !ids.contains(&id) { ids.push(id); }
            }
        }
        ids.sort_unstable();
        let mut lookups = Vec::new();
        for id in ids {
            if id >= u16_at(d, list)? { continue; }
            let lookup = list + u16_at(d, list + 2 + id * 2)?;
            let kind = u16_at(d, lookup)?;
            let mut parts = Vec::new();
            for j in 0..u16_at(d, lookup + 4)? {
                let mut sub = lookup + u16_at(d, lookup + 6 + j * 2)?;
                let mut inner = kind;
                if kind == 9 {
                    inner = u16_at(d, sub + 2)?;
                    sub += u32_at(d, sub + 4)?;
                }
                if inner == 2 { parts.push(sub); }
            }
            if !parts.is_empty() { lookups.push(parts); }
        }
        (!lookups.is_empty()).then(|| Kerning { lookups, ascii: Vec::new() })
    }

    /// Adjustment between two glyphs in font units.
    #[inline]
    pub fn pair(&mut self, d: &[u8], (a, left): (char, u16), (b, right): (char, u16)) -> i32 {
        let printable = |c: char| (' '..='~').contains(&c).then(|| c as usize - 32);
        let (Some(i), Some(j)) = (printable(a), printable(b)) else {
            return self.lookup(d, left, right) as i32;
        };
        if self.ascii.is_empty() { self.ascii.resize(ASCII * ASCII, UNKNOWN); }
        let slot = i * ASCII + j;
        if self.ascii[slot] == UNKNOWN {
            self.ascii[slot] = self.lookup(d, left, right).max(UNKNOWN + 1);
        }
        self.ascii[slot] as i32
    }

    fn lookup(&self, d: &[u8], left: u16, right: u16) -> i16 {
        self.lookups.iter().map(|parts| {
            // The first subtable that covers the pair decides.
            parts.iter().find_map(|&sub| pair_value(d, sub, left, right)).unwrap_or(0)
        }).fold(0i16, |sum, v| sum.saturating_add(v))
    }
}

fn pair_value(d: &[u8], sub: usize, left: u16, right: u16) -> Option<i16> {
    let covered = coverage(d, sub + u16_at(d, sub + 2)?, left)?;
    let (first, second) = (u16_at(d, sub + 4)?, u16_at(d, sub + 6)?);
    let size = 2 * (first.count_ones() + second.count_ones()) as usize;
    // XAdvance follows XPlacement and YPlacement when those are present.
    let advance = |record: usize| -> Option<i16> {
        if first & 4 == 0 { return Some(0); }
        u16_at(d, record + 2 * (first & 3).count_ones() as usize).map(|v| v as i16)
    };
    match u16_at(d, sub)? {
        1 => {
            if covered >= u16_at(d, sub + 8)? { return None; }
            let set = sub + u16_at(d, sub + 10 + covered * 2)?;
            let step = 2 + size;
            let (mut lo, mut hi) = (0, u16_at(d, set)?);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let rec = set + 2 + mid * step;
                match u16_at(d, rec)?.cmp(&(right as usize)) {
                    core::cmp::Ordering::Equal => return advance(rec + 2),
                    core::cmp::Ordering::Less => lo = mid + 1,
                    core::cmp::Ordering::Greater => hi = mid,
                }
            }
            None
        }
        2 => {
            let a = class(d, sub + u16_at(d, sub + 8)?, left)?;
            let b = class(d, sub + u16_at(d, sub + 10)?, right)?;
            let (rows, cols) = (u16_at(d, sub + 12)?, u16_at(d, sub + 14)?);
            if a >= rows || b >= cols { return None; }
            advance(sub + 16 + (a * cols + b) * size)
        }
        _ => None,
    }
}

/// Index of the six byte range record that contains a glyph.
fn range(d: &[u8], base: usize, count: usize, glyph: usize) -> Option<usize> {
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let rec = base + mid * 6;
        if glyph < u16_at(d, rec)? { hi = mid; }
        else if glyph > u16_at(d, rec + 2)? { lo = mid + 1; }
        else { return Some(rec); }
    }
    None
}

pub(crate) fn coverage(d: &[u8], table: usize, glyph: u16) -> Option<usize> {
    let glyph = glyph as usize;
    let count = u16_at(d, table + 2)?;
    if u16_at(d, table)? == 2 {
        let rec = range(d, table + 4, count, glyph)?;
        return Some(u16_at(d, rec + 4)? + glyph - u16_at(d, rec)?);
    }
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let g = u16_at(d, table + 4 + mid * 2)?;
        if g == glyph { return Some(mid); }
        if g < glyph { lo = mid + 1 } else { hi = mid }
    }
    None
}

/// Glyphs outside the table belong to class 0.
fn class(d: &[u8], table: usize, glyph: u16) -> Option<usize> {
    let glyph = glyph as usize;
    if u16_at(d, table)? == 1 {
        let first = u16_at(d, table + 2)?;
        if glyph < first || glyph - first >= u16_at(d, table + 4)? { return Some(0); }
        return u16_at(d, table + 6 + (glyph - first) * 2);
    }
    match range(d, table + 4, u16_at(d, table + 2)?, glyph) {
        Some(rec) => u16_at(d, rec + 4),
        None => Some(0),
    }
}
