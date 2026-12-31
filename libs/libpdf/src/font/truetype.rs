//! Outlines of TrueType fonts. Embedded files often lack tables, so everything
//! but the outlines is optional.
use crate::{Path, Segment};
use alloc::vec::Vec;

/// Points of one letter with all its parts.
const POINTS: usize = 40_000;

pub fn u8at(d: &[u8], at: usize) -> Option<usize> {
    d.get(at).map(|v| *v as usize)
}
pub fn u16at(d: &[u8], at: usize) -> Option<usize> {
    Some(u8at(d, at)? << 8 | u8at(d, at.checked_add(1)?)?)
}
pub fn i16at(d: &[u8], at: usize) -> Option<f64> {
    u16at(d, at).map(|v| v as u16 as i16 as f64)
}
pub fn u32at(d: &[u8], at: usize) -> Option<usize> {
    Some(u16at(d, at)? << 16 | u16at(d, at.checked_add(2)?)?)
}

#[derive(Clone, Copy, Default)]
struct Table {
    at: usize,
    len: usize,
}

pub struct TrueType {
    pub data: Vec<u8>,
    glyf: Table,
    loca: Table,
    hmtx: Table,
    cmap: Table,
    post: Table,
    /// Outlines in the other format, for the reader of those.
    pub cff: Option<(usize, usize)>,
    pub units: f64,
    pub ascent: f64,
    pub descent: f64,
    long: bool,
    measured: usize,
    pub glyphs: usize,
}

impl TrueType {
    pub fn open(data: Vec<u8>) -> Option<Self> {
        let d = &data[..];
        // A collection: its first font.
        let start = if d.get(..4)? == b"ttcf" { u32at(d, 12)? } else { 0 };
        let count = u16at(d, start.checked_add(4)?)?.min(256);
        let table = |name: &[u8]| {
            (0..count).find_map(|i| {
                let entry = start + 12 + i * 16;
                (d.get(entry..entry + 4)? == name).then_some(())?;
                let at = u32at(d, entry + 8)?;
                let len = u32at(d, entry + 12)?.min(d.len().checked_sub(at)?);
                Some(Table { at, len })
            })
        };
        let head = table(b"head");
        let units = head.and_then(|t| u16at(d, t.at + 18)).filter(|u| *u > 0).unwrap_or(1000) as f64;
        let long = head.and_then(|t| u16at(d, t.at + 50)) == Some(1);
        let loca = table(b"loca").unwrap_or_default();
        let hhea = table(b"hhea");
        let side = |at| hhea.and_then(|t| i16at(d, t.at + at)).unwrap_or(0.) / units;
        let measured = hhea.and_then(|t| u16at(d, t.at + 34)).unwrap_or(0);
        let placed = (loca.len / if long { 4 } else { 2 }).saturating_sub(1);
        let glyphs = table(b"maxp").and_then(|t| u16at(d, t.at + 4)).unwrap_or(placed);
        let cff = table(b"CFF ").map(|t| (t.at, t.len));
        let glyf = table(b"glyf");
        if glyf.is_none() && cff.is_none() {
            return None;
        }
        let other = |name: &[u8]| table(name).unwrap_or_default();
        let (hmtx, cmap, post) = (other(b"hmtx"), other(b"cmap"), other(b"post"));
        let (ascent, descent) = (side(4), side(6));
        Some(TrueType { glyf: glyf.unwrap_or_default(), loca, hmtx, cmap, post, cff, units, ascent, descent, long, measured, glyphs, data })
    }

    /// Width of a glyph in units of the size.
    pub fn advance(&self, glyph: usize) -> Option<f64> {
        let last = self.measured.checked_sub(1)?;
        let at = glyph.min(last) * 4;
        (at + 2 <= self.hmtx.len).then_some(())?;
        Some(u16at(&self.data, self.hmtx.at + at)? as f64 / self.units)
    }

    /// Where the description of a glyph lies. Nothing for an empty one.
    pub fn place(&self, glyph: usize) -> Option<&[u8]> {
        let entry = |n: usize| {
            let at = n * if self.long { 4 } else { 2 };
            (at + if self.long { 4 } else { 2 } <= self.loca.len).then_some(())?;
            if self.long { u32at(&self.data, self.loca.at + at) } else { u16at(&self.data, self.loca.at + at).map(|v| v * 2) }
        };
        let (from, to) = (entry(glyph)?, entry(glyph + 1)?.min(self.glyf.len));
        (from < to).then(|| &self.data[self.glyf.at + from..self.glyf.at + to])
    }

    pub fn outline(&self, glyph: usize) -> Path {
        let mut path = Path::new();
        self.add(glyph, [1. / self.units, 0., 0., 1. / self.units, 0., 0.], 0, &mut POINTS.clone(), &mut path);
        path
    }

    fn add(&self, glyph: usize, m: [f64; 6], deep: usize, left: &mut usize, path: &mut Path) -> Option<()> {
        let d = self.place(glyph)?;
        let contours = i16at(d, 0)?;
        if contours < 0. {
            return self.parts(d, m, deep, left, path);
        }
        let contours = contours as usize;
        let mut at = 10;
        let mut ends = Vec::with_capacity(contours);
        for _ in 0..contours {
            ends.push(u16at(d, at)?);
            at += 2;
        }
        let count = ends.last()? + 1;
        *left = left.checked_sub(count)?;
        at += 2 + u16at(d, at)?;
        let mut flags = Vec::with_capacity(count);
        while flags.len() < count {
            let flag = u8at(d, at)?;
            at += 1;
            flags.push(flag);
            if flag & 8 != 0 {
                for _ in 0..u8at(d, at)? {
                    flags.push(flag);
                }
                at += 1;
            }
        }
        flags.truncate(count);
        let mut axis = |short: usize, same: usize| {
            let mut value = 0.;
            flags.iter().map(|flag| {
                if flag & short != 0 {
                    let step = u8at(d, at)? as f64;
                    at += 1;
                    value += if flag & same != 0 { step } else { -step };
                } else if flag & same == 0 {
                    value += i16at(d, at)?;
                    at += 2;
                }
                Some(value)
            }).collect::<Option<Vec<f64>>>()
        };
        let (x, y) = (axis(2, 16)?, axis(4, 32)?);
        let points: Vec<_> = (0..count).map(|i| {
            ([x[i] * m[0] + y[i] * m[2] + m[4], x[i] * m[1] + y[i] * m[3] + m[5]], flags[i] & 1 != 0)
        }).collect();
        let mut first = 0;
        for end in ends {
            if end >= first {
                contour(points.get(first..=end)?, path);
                first = end + 1;
            }
        }
        Some(())
    }

    /// A letter made of others, such as those with accents.
    fn parts(&self, d: &[u8], m: [f64; 6], deep: usize, left: &mut usize, path: &mut Path) -> Option<()> {
        if deep > 6 {
            return None;
        }
        let mut at = 10;
        loop {
            *left = left.checked_sub(8)?;
            let (flags, glyph) = (u16at(d, at)?, u16at(d, at + 2)?);
            at += 4;
            let (dx, dy);
            if flags & 1 != 0 {
                (dx, dy) = (i16at(d, at)?, i16at(d, at + 2)?);
                at += 4;
            } else {
                (dx, dy) = (u8at(d, at)? as u8 as i8 as f64, u8at(d, at + 1)? as u8 as i8 as f64);
                at += 2;
            }
            let mut part = [1., 0., 0., 1.];
            let mut scale = || {
                let v = i16at(d, at)? / 16384.;
                at += 2;
                Some(v)
            };
            if flags & 8 != 0 {
                part[0] = scale()?;
                part[3] = part[0];
            } else if flags & 0x40 != 0 {
                (part[0], part[3]) = (scale()?, scale()?);
            } else if flags & 0x80 != 0 {
                part = [scale()?, scale()?, scale()?, scale()?];
            }
            // Points to match instead of a distance are rare; the part stays at the origin.
            let (dx, dy) = if flags & 2 != 0 { (dx, dy) } else { (0., 0.) };
            self.add(glyph, crate::draw::join([part[0], part[1], part[2], part[3], dx, dy], m), deep + 1, left, path);
            if flags & 0x20 == 0 {
                return Some(());
            }
        }
    }

    /// The glyphs that a glyph consists of, for a smaller copy of the font.
    pub fn used_by(&self, glyph: usize) -> Vec<usize> {
        let mut all = Vec::new();
        let Some(d) = self.place(glyph) else { return all };
        if i16at(d, 0).is_none_or(|n| n >= 0.) {
            return all;
        }
        let mut at = 10;
        while let (Some(flags), Some(part), true) = (u16at(d, at), u16at(d, at + 2), all.len() < 64) {
            all.push(part);
            at += 4 + if flags & 1 != 0 { 4 } else { 2 };
            at += if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
            if flags & 0x20 == 0 {
                break;
            }
        }
        all
    }

    /// Tables that assign characters: platform, encoding and place.
    fn maps(&self) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
        let start = self.cmap.at;
        let count = if self.cmap.len < 4 { 0 } else { u16at(&self.data, start + 2).unwrap_or(0).min(64) };
        (0..count).filter_map(move |i| {
            let entry = start + 4 + i * 8;
            Some((u16at(&self.data, entry)?, u16at(&self.data, entry + 2)?, start + u32at(&self.data, entry + 4)?))
        })
    }
    pub fn has_map(&self, platform: usize, encoding: usize) -> bool {
        self.maps().any(|m| (m.0, m.1) == (platform, encoding))
    }
    /// The glyph for a code in one table. 0 is none.
    pub fn map(&self, platform: usize, encoding: usize, code: usize) -> usize {
        self.maps().find(|m| (m.0, m.1) == (platform, encoding)).and_then(|m| self.search(m.2, code)).unwrap_or(0)
    }
    pub fn character(&self, c: usize) -> usize {
        self.maps().filter(|m| m.0 == 0 || (m.0 == 3 && matches!(m.1, 1 | 10)))
            .filter_map(|m| self.search(m.2, c)).find(|g| *g != 0).unwrap_or(0)
    }
    fn search(&self, at: usize, code: usize) -> Option<usize> {
        let d = &self.data[..];
        match u16at(d, at)? {
            0 if code < 256 => u8at(d, at + 6 + code),
            4 if code < 65536 => {
                let twice = u16at(d, at + 6)? & !1;
                let (mut low, mut high) = (0, twice / 2);
                while low < high {
                    let middle = (low + high) / 2;
                    if u16at(d, at + 14 + middle * 2)? < code { low = middle + 1 } else { high = middle }
                }
                let i = low * 2;
                let start = u16at(d, at + 16 + twice + i)?;
                if i >= twice || code < start {
                    return None;
                }
                let delta = u16at(d, at + 16 + 2 * twice + i)?;
                let place = at + 16 + 3 * twice + i;
                match u16at(d, place)? {
                    0 => Some((code + delta) & 0xffff),
                    offset => match u16at(d, place + offset + 2 * (code - start))? {
                        0 => None,
                        glyph => Some((glyph + delta) & 0xffff),
                    },
                }
            }
            6 => {
                let i = code.checked_sub(u16at(d, at + 6)?)?;
                (i < u16at(d, at + 8)?).then(|| u16at(d, at + 10 + 2 * i))?
            }
            12 => {
                let (mut low, mut high) = (0, u32at(d, at + 12)?.min(d.len() / 12));
                while low < high {
                    let middle = (low + high) / 2;
                    let group = at + 16 + middle * 12;
                    if code > u32at(d, group + 4)? {
                        low = middle + 1;
                    } else if code < u32at(d, group)? {
                        high = middle;
                    } else {
                        return u32at(d, group + 8)?.checked_add(code - u32at(d, group)?);
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// The glyph with this name, from the table for printers.
    pub fn named(&self, name: &[u8]) -> Option<usize> {
        let d = self.data.get(self.post.at..self.post.at + self.post.len)?;
        if u32at(d, 0)? != 0x20000 {
            return None;
        }
        let count = u16at(d, 32)?;
        let mut at = 34 + 2 * count;
        let mut index = 258;
        while let Some(len) = u8at(d, at) {
            if d.get(at + 1..at + 1 + len)? == name {
                return (0..count).find(|g| u16at(d, 34 + 2 * g) == Some(index));
            }
            at += 1 + len;
            index += 1;
        }
        None
    }
}

/// Curves with one control point each become those with two.
fn contour(points: &[([f64; 2], bool)], path: &mut Path) {
    let half = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
    let n = points.len();
    if n < 2 {
        return;
    }
    let on = points.iter().position(|p| p.1);
    let start = on.map_or(half(points[0].0, points[n - 1].0), |i| points[i].0);
    path.push(Segment::Move(start));
    let mut now = start;
    let mut control: Option<[f64; 2]> = None;
    let curve = |now: [f64; 2], c: [f64; 2], to: [f64; 2]| {
        let near = |p: [f64; 2]| [p[0] + (c[0] - p[0]) * 2. / 3., p[1] + (c[1] - p[1]) * 2. / 3.];
        Segment::Curve([near(now), near(to), to])
    };
    let from = on.map_or(0, |i| i + 1);
    let around = (0..n - on.is_some() as usize).map(|i| points[(from + i) % n]).chain([(start, true)]);
    for (p, on) in around {
        match (control.take(), on) {
            (Some(c), true) => {
                path.push(curve(now, c, p));
                now = p;
            }
            (Some(c), false) => {
                let middle = half(c, p);
                path.push(curve(now, c, middle));
                (now, control) = (middle, Some(p));
            }
            (None, true) => {
                path.push(Segment::Line(p));
                now = p;
            }
            (None, false) => control = Some(p),
        }
    }
    path.push(Segment::Close);
}
