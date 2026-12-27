// SPDX-License-Identifier: MIT
//! Ligatures from the OpenType GSUB table: several letters drawn as one glyph.
//!
//! Icon fonts depend on them, there the word `search` is one picture. Only
//! the ligatures that are always on are read (`liga`, `clig` and `rlig`), for
//! Latin and for text of no certain script. All offsets are checked because
//! web pages supply fonts too.

use crate::kerning::{coverage, u16_at, u32_at};
use alloc::vec::Vec;

/// Names of icons are long, those of `Material Symbols` up to 45 letters.
const MAX_LETTERS: usize = 64;

pub struct Ligatures {
    /// Absolute offsets of the ligature subtables, in the order of the lookups.
    parts: Vec<usize>,
}

impl Ligatures {
    pub fn parse(d: &[u8]) -> Option<Self> {
        let tables = u16_at(d, 4)?;
        let rec = (0..tables).map(|i| 12 + i * 16).find(|&r| d.get(r..r + 4) == Some(b"GSUB"))?;
        let gsub = u32_at(d, rec + 8)?;
        let scripts = gsub + u16_at(d, gsub + 4)?;
        let features = gsub + u16_at(d, gsub + 6)?;
        let list = gsub + u16_at(d, gsub + 8)?;
        let mut ids = Vec::new();
        for i in 0..u16_at(d, scripts)? {
            let item = scripts + 2 + i * 6;
            if !matches!(d.get(item..item + 4)?, b"DFLT" | b"latn") { continue; }
            let script = scripts + u16_at(d, item + 4)?;
            let language = match u16_at(d, script)? {
                0 => continue,
                offset => script + offset,
            };
            for j in 0..u16_at(d, language + 4)? {
                let item = features + 2 + u16_at(d, language + 6 + j * 2)? * 6;
                if !matches!(d.get(item..item + 4)?, b"liga" | b"clig" | b"rlig") { continue; }
                let feature = features + u16_at(d, item + 4)?;
                for k in 0..u16_at(d, feature + 2)? {
                    let id = u16_at(d, feature + 4 + k * 2)?;
                    if !ids.contains(&id) { ids.push(id); }
                }
            }
        }
        ids.sort_unstable();
        let mut parts = Vec::new();
        for id in ids {
            if id >= u16_at(d, list)? { continue; }
            let lookup = list + u16_at(d, list + 2 + id * 2)?;
            let kind = u16_at(d, lookup)?;
            for j in 0..u16_at(d, lookup + 4)? {
                let mut sub = lookup + u16_at(d, lookup + 6 + j * 2)?;
                let mut inner = kind;
                if kind == 7 {
                    inner = u16_at(d, sub + 2)?;
                    sub += u32_at(d, sub + 4)?;
                }
                if inner == 4 { parts.push(sub); }
            }
        }
        (!parts.is_empty()).then_some(Ligatures { parts })
    }

    /// The glyph for `first` and the letters after it, and how many of those
    /// it takes. `next` gives the glyphs that follow, 0 for a foreign one.
    pub fn find(&self, d: &[u8], first: u16, mut next: impl FnMut() -> Option<u16>) -> Option<(u16, usize)> {
        let mut known = [0u16; MAX_LETTERS];
        let mut count = 0;
        self.parts.iter().find_map(|&sub| {
            let index = coverage(d, sub + u16_at(d, sub + 2)?, first)?;
            if index >= u16_at(d, sub + 4)? { return None; }
            let set = sub + u16_at(d, sub + 6 + index * 2)?;
            // The font lists the preferred ones first.
            (0..u16_at(d, set)?).find_map(|i| {
                let entry = set + u16_at(d, set + 2 + i * 2)?;
                let rest = u16_at(d, entry + 2)?.checked_sub(1).filter(|&rest| rest > 0 && rest <= MAX_LETTERS)?;
                for at in 0..rest {
                    if at == count {
                        known[at] = next().unwrap_or(0);
                        count += 1;
                    }
                    if known[at] == 0 || known[at] as usize != u16_at(d, entry + 4 + at * 2)? { return None; }
                }
                Some((u16_at(d, entry)? as u16, rest))
            })
        })
    }
}
