//! Fonts in the compact format of PostScript, bare or inside OpenType.
use super::strokes::{self, Letter};
use super::truetype::{u16at, u8at};
use crate::tables::{NAMES, STANDARD};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

/// A list of parts of different length.
#[derive(Clone, Copy, Default)]
struct Index {
    at: usize,
    count: usize,
    size: usize,
}
impl Index {
    fn read(d: &[u8], at: usize) -> Option<(Index, usize)> {
        let count = u16at(d, at)?;
        if count == 0 {
            return Some((Index::default(), at + 2));
        }
        let index = Index { at, count, size: u8at(d, at + 2).filter(|s| (1..=4).contains(s))? };
        let end = index.data().checked_add(index.offset(d, count)?)?;
        Some((index, end))
    }
    fn data(&self) -> usize {
        self.at + 2 + (self.count + 1) * self.size
    }
    fn offset(&self, d: &[u8], i: usize) -> Option<usize> {
        let at = self.at + 3 + i * self.size;
        Some(d.get(at..at + self.size)?.iter().fold(0, |v, b| v << 8 | *b as usize))
    }
    fn part<'a>(&self, d: &'a [u8], i: usize) -> Option<&'a [u8]> {
        if i >= self.count {
            return None;
        }
        let base = self.data();
        d.get(base.checked_add(self.offset(d, i)?)?..base.checked_add(self.offset(d, i + 1)?)?)
    }
    /// The numbers of common parts begin below zero.
    fn common<'a>(&self, d: &'a [u8], n: i32) -> Option<&'a [u8]> {
        let shift = if self.count < 1240 { 107 } else if self.count < 33900 { 1131 } else { 32768 };
        self.part(d, usize::try_from(n + shift).ok()?)
    }
}

/// Commands with the numbers before them. Two-byte commands count from 1200.
fn dictionary(d: &[u8]) -> BTreeMap<usize, Vec<f64>> {
    let (mut all, mut given, mut at) = (BTreeMap::new(), Vec::new(), 0);
    while let Some(op) = u8at(d, at) {
        at += 1;
        let next = |n| u8at(d, at + n).unwrap_or(0) as i32;
        let (value, used) = match op {
            0..=21 => {
                let mut key = op;
                if op == 12 {
                    key = 1200 + next(0) as usize;
                    at += 1;
                }
                all.insert(key, core::mem::take(&mut given));
                continue;
            }
            28 => ((next(0) << 8 | next(1)) as i16 as f64, 2),
            29 => ((next(0) << 24 | next(1) << 16 | next(2) << 8 | next(3)) as f64, 4),
            30 => {
                let mut text = String::new();
                let mut used = 0;
                'text: while let Some(byte) = u8at(d, at + used) {
                    used += 1;
                    for digit in [byte >> 4, byte & 15] {
                        match digit {
                            0..=9 => text.push((b'0' + digit as u8) as char),
                            10 => text.push('.'),
                            11 => text.push('E'),
                            12 => text.push_str("E-"),
                            14 => text.push('-'),
                            _ => break 'text,
                        }
                    }
                }
                (text.parse().unwrap_or(0.), used)
            }
            32..=246 => (op as f64 - 139., 0),
            247..=250 => (((op as i32 - 247) * 256 + next(0) + 108) as f64, 1),
            251..=254 => ((-(op as i32 - 251) * 256 - next(0) - 108) as f64, 1),
            _ => continue,
        };
        at += used;
        if given.len() < 64 {
            given.push(value);
        }
    }
    all
}

/// Common parts and widths for a group of glyphs.
#[derive(Clone, Copy, Default)]
struct Private {
    common: Index,
    usual: f64,
    nominal: f64,
}

pub struct Cff {
    data: Vec<u8>,
    glyphs: Index,
    shared: Index,
    texts: Index,
    groups: Vec<(Private, Option<[f64; 6]>)>,
    /// Which group each glyph has: format and place.
    choice: Option<usize>,
    /// Names, or numbers of characters in fonts that have those.
    charset: Vec<u16>,
    /// Glyphs by code.
    encoding: Vec<u16>,
    pub numbered: bool,
    matrix: [f64; 6],
}

fn matrix(d: &BTreeMap<usize, Vec<f64>>) -> Option<[f64; 6]> {
    let m: [f64; 6] = d.get(&1207)?.as_slice().try_into().ok()?;
    m.iter().all(|v| v.is_finite()).then_some(m)
}

impl Cff {
    pub fn open(data: Vec<u8>) -> Option<Self> {
        let d = &data[..];
        let (_, at) = Index::read(d, u8at(d, 2)?)?;
        let (tops, at) = Index::read(d, at)?;
        let (texts, at) = Index::read(d, at)?;
        let (shared, _) = Index::read(d, at)?;
        let top = dictionary(tops.part(d, 0)?);
        let place = |key| top.get(&key).and_then(|v| v.first()).filter(|v| **v > 0.).map(|v| *v as usize);
        let (glyphs, _) = Index::read(d, place(17)?)?;
        let private = |top: &BTreeMap<usize, Vec<f64>>| {
            let Some(&[size, at]) = top.get(&18).map(|v| v.as_slice()) else { return Private::default() };
            let (size, at) = (size.max(0.) as usize, at.max(0.) as usize);
            let own = dictionary(d.get(at..at.saturating_add(size).min(d.len())).unwrap_or(&[]));
            let one = |key| own.get(&key).and_then(|v| v.first()).copied();
            let common = one(19).filter(|v| *v > 0.).and_then(|v| Index::read(d, at + v as usize)).map_or(Index::default(), |i| i.0);
            Private { common, usual: one(20).unwrap_or(0.), nominal: one(21).unwrap_or(0.) }
        };
        let numbered = top.contains_key(&1230);
        let mut groups = Vec::new();
        if let (true, Some((all, _))) = (numbered, place(1236).and_then(|at| Index::read(d, at))) {
            for i in 0..all.count.min(256) {
                let group = dictionary(all.part(d, i).unwrap_or(&[]));
                groups.push((private(&group), matrix(&group)));
            }
        }
        if groups.is_empty() {
            groups.push((private(&top), None));
        }
        let charset = charset(d, place(15), glyphs.count, numbered);
        let encoding = place(16).filter(|p| *p > 1).map_or(Vec::new(), |at| encoding(d, at));
        // Groups with a matrix of their own bring the scale if the font has none.
        let scaled = groups.iter().any(|g| g.1.is_some());
        let usual = if scaled { [1., 0., 0., 1., 0., 0.] } else { [0.001, 0., 0., 0.001, 0., 0.] };
        let matrix = matrix(&top).unwrap_or(usual);
        Some(Cff { glyphs, shared, texts, groups, choice: if numbered { place(1237) } else { None }, charset, encoding, numbered, matrix, data })
    }
    pub fn glyphs(&self) -> usize {
        self.glyphs.count
    }
    /// The glyph for a character number.
    pub fn numbered(&self, cid: usize) -> usize {
        if !self.numbered {
            return cid;
        }
        self.charset.iter().position(|c| *c as usize == cid).unwrap_or(0)
    }
    pub fn encoded(&self, code: usize) -> Option<usize> {
        self.encoding.get(code).map(|g| *g as usize).filter(|g| *g != 0)
    }
    pub fn has_encoding(&self) -> bool {
        !self.encoding.is_empty()
    }
    pub fn name(&self, glyph: usize) -> Option<&[u8]> {
        if self.numbered {
            return None;
        }
        let id = *self.charset.get(glyph)? as usize;
        if id < STRINGS.len() { Some(STRINGS[id].as_bytes()) } else { self.texts.part(&self.data, id - 391) }
    }
    pub fn named(&self, name: &[u8]) -> Option<usize> {
        (0..self.charset.len()).find(|g| self.name(*g) == Some(name))
    }
    fn letter(&self, glyph: usize) -> Option<(Letter, [f64; 6], f64)> {
        let d = &self.data[..];
        let group = self.choice.and_then(|at| choose(d, at, glyph)).unwrap_or(0);
        let (private, own) = self.groups.get(group).or(self.groups.first())?;
        let letter = strokes::type2(self.glyphs.part(d, glyph)?, &|n| private.common.common(d, n), &|n| self.shared.common(d, n));
        let width = letter.width.map_or(private.usual, |w| w + private.nominal);
        Some((letter, own.map_or(self.matrix, |own| crate::draw::join(own, self.matrix)), width))
    }
    /// Outline and width in units of the size.
    pub fn outline(&self, glyph: usize) -> Option<(crate::Path, f64)> {
        let (mut letter, m, width) = self.letter(glyph)?;
        if let Some((base, accent, x, y)) = letter.accent {
            let part = |code: usize| {
                let c = *STANDARD.get(code)?;
                let name = NAMES.iter().find(|n| n.1 == c && c != 0)?.0;
                self.letter(self.named(name.as_bytes())?).map(|l| l.0.path)
            };
            letter.path.extend(part(base).unwrap_or_default());
            letter.path.extend(crate::draw::moved(&part(accent).unwrap_or_default(), [1., 0., 0., 1., x, y]));
        }
        Some((crate::draw::moved(&letter.path, m), width * m[0]))
    }
}

fn choose(d: &[u8], at: usize, glyph: usize) -> Option<usize> {
    match u8at(d, at)? {
        0 => u8at(d, at + 1 + glyph),
        3 => {
            let count = u16at(d, at + 1)?;
            let i = (0..count).take_while(|i| u16at(d, at + 3 + i * 3).is_some_and(|first| first <= glyph)).last()?;
            u8at(d, at + 5 + i * 3)
        }
        _ => None,
    }
}

fn charset(d: &[u8], at: Option<usize>, glyphs: usize, numbered: bool) -> Vec<u16> {
    let Some(at) = at.filter(|at| *at > 2) else {
        // The usual one has the same order as the strings.
        return (0..if numbered { glyphs } else { glyphs.min(229) } as u16).collect();
    };
    let mut all = Vec::from([0u16]);
    let format = u8at(d, at).unwrap_or(9);
    let mut at = at + 1;
    while all.len() < glyphs {
        let Some(first) = u16at(d, at) else { break };
        let more = match format {
            0 => Some(0),
            1 => u8at(d, at + 2),
            2 => u16at(d, at + 2),
            _ => None,
        };
        let Some(more) = more else { break };
        at += 2 + format.min(2);
        all.extend((0..=more).take(glyphs - all.len()).map(|i| (first + i) as u16));
    }
    all
}

fn encoding(d: &[u8], at: usize) -> Vec<u16> {
    let mut all = Vec::from([0u16; 256]);
    let (format, count) = (u8at(d, at).unwrap_or(9), u8at(d, at + 1).unwrap_or(0));
    let mut glyph = 1;
    for i in 0..count {
        match format & 0x7f {
            0 => {
                if let Some(code) = u8at(d, at + 2 + i) {
                    all[code] = glyph;
                }
                glyph += 1;
            }
            1 => {
                let (Some(first), Some(more)) = (u8at(d, at + 2 + 2 * i), u8at(d, at + 3 + 2 * i)) else { break };
                for code in first..=first + more {
                    if code < 256 {
                        all[code] = glyph;
                    }
                    glyph += 1;
                }
            }
            _ => break,
        }
    }
    all
}

/// The names that every font of this format knows, by number.
static STRINGS: [&str; 391] = include!("strings.in");
