//! Pictures and colours from the asset catalog of a program (`Assets.car`).
//!
//! The file is a store of numbered blocks with named trees in it. The layout
//! was worked out from the catalogs of free programs. Small pictures share a
//! large one and only name their place in it.
use libdmg::codec::lzfse;
use std::ffi::{c_char, c_int, CStr};

const MAX_PIXELS: usize = 1 << 26;

// Attributes of a key.
const ELEMENT: u16 = 1;
const PART: u16 = 2;
const APPEARANCE: u16 = 7;
const SCALE: u16 = 12;
const IDENTIFIER: u16 = 17;

const LAYOUT_ATLAS: u16 = 1004;
const LAYOUT_LINK: u16 = 1003;
const LAYOUT_IMAGE: std::ops::RangeInclusive<u16> = 10..=12;
const LAYOUT_COLOR: u16 = 1009;
const TAG_LINK: u32 = 1010;
const FLAG_TEMPLATE: u32 = 8;

fn part(d: &[u8], at: usize, len: usize) -> Option<&[u8]> {
    d.get(at..at.checked_add(len)?)
}
fn big(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(part(d, at, 4)?.try_into().ok()?) as usize)
}
fn little(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(part(d, at, 4)?.try_into().ok()?))
}
fn short(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(part(d, at, 2)?.try_into().ok()?))
}

/// Pixels with the colours multiplied by alpha, alpha in the highest byte.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub template: bool,
    pub pixels: Vec<u32>,
}

type Key = Vec<(u16, u16)>;

fn attribute(key: &Key, name: u16) -> u16 {
    key.iter().find(|a| a.0 == name).map_or(0, |a| a.1)
}

/// Pairs of name and value, up to the pair of zeros at the end.
fn pairs(d: &[u8]) -> Key {
    d.chunks_exact(4).map(|p| (u16::from_le_bytes([p[0], p[1]]), u16::from_le_bytes([p[2], p[3]]))).take_while(|p| *p != (0, 0)).collect()
}

pub struct Catalog<'a> {
    data: &'a [u8],
    index: usize,
    names: usize,
    format: Vec<u16>,
}

impl<'a> Catalog<'a> {
    pub fn open(data: &'a [u8]) -> Option<Self> {
        if part(data, 0, 8)? != b"BOMStore" {
            return None;
        }
        let mut c = Catalog { data, index: big(data, 16)?, names: big(data, 24)?, format: Vec::new() };
        let format = c.block(c.named(b"KEYFORMAT")?)?;
        let count = little(format, 8)? as usize;
        c.format = part(format, 12, count.checked_mul(4)?)?.chunks_exact(4).map(|v| u16::from_le_bytes([v[0], v[1]])).collect();
        Some(c)
    }

    fn block(&self, number: usize) -> Option<&'a [u8]> {
        if number >= big(self.data, self.index)? {
            return None;
        }
        let at = self.index.checked_add(4)?.checked_add(number.checked_mul(8)?)?;
        part(self.data, big(self.data, at)?, big(self.data, at.checked_add(4)?)?)
    }

    fn named(&self, name: &[u8]) -> Option<usize> {
        let mut at = self.names.checked_add(4)?;
        for _ in 0..big(self.data, self.names)?.min(256) {
            let len = *self.data.get(at.checked_add(4)?)? as usize;
            if part(self.data, at + 5, len)? == name {
                return big(self.data, at);
            }
            at += 5 + len;
        }
        None
    }

    /// Calls `each` with key and value until it returns something.
    fn walk<T>(&self, tree: &[u8], mut each: impl FnMut(&'a [u8], &'a [u8]) -> Option<T>) -> Option<T> {
        let head = self.block(self.named(tree)?)?;
        if part(head, 0, 4)? != b"tree" {
            return None;
        }
        let mut node = self.block(big(head, 8)?)?;
        let count = |n: &[u8]| Some(u16::from_be_bytes(part(n, 2, 2)?.try_into().ok()?) as usize);
        // A damaged file could lead in circles.
        for _ in 0..32 {
            if part(node, 0, 2)? != [0, 0] {
                break;
            }
            node = self.block(big(node, 12)?)?;
        }
        for _ in 0..4096 {
            for i in 0..count(node)? {
                let (value, key) = (big(node, 12 + 8 * i)?, big(node, 16 + 8 * i)?);
                if let (Some(key), Some(value)) = (self.block(key), self.block(value)) {
                    if let Some(found) = each(key, value) {
                        return Some(found);
                    }
                }
            }
            match big(node, 4)? {
                0 => break,
                next => node = self.block(next)?,
            }
        }
        None
    }

    fn key(&self, d: &[u8]) -> Key {
        self.format.iter().zip(d.chunks_exact(2)).map(|(name, v)| (*name, u16::from_le_bytes([v[0], v[1]]))).collect()
    }

    /// The entry with this name whose key is the wanted one.
    fn entry(&self, name: &str, wanted: impl Fn(&Key) -> bool) -> Option<Head<'a>> {
        let facet = self.walk(b"FACETKEYS", |k, v| (k == name.as_bytes()).then(|| pairs(v.get(6..).unwrap_or(&[]))))?;
        let entry = self.walk(b"RENDITIONS", |k, v| {
            let key = self.key(k);
            let same = [ELEMENT, PART, IDENTIFIER].iter().all(|a| attribute(&key, *a) == attribute(&facet, *a));
            (same && wanted(&key)).then_some(v)
        })?;
        Head::read(entry)
    }

    /// The colour with this name: red, green, blue and alpha. Without one for
    /// the dark look the usual one counts.
    pub fn color(&self, name: &str, dark: bool) -> Option<[f64; 4]> {
        let look = |wanted| self.entry(name, |key| attribute(key, APPEARANCE) == wanted).and_then(|h| h.color());
        let dark = dark.then(|| self.walk(b"APPEARANCEKEYS", |k, v| (k == b"NSAppearanceNameDarkAqua").then(|| short(v, 0))).flatten()).flatten();
        dark.and_then(look).or_else(|| look(0))
    }

    /// The picture with this name for a scale (1, 2, 3), in the usual look.
    pub fn picture(&self, name: &str, scale: u16) -> Option<Picture> {
        let head = self.entry(name, |key| attribute(key, SCALE) == scale && attribute(key, APPEARANCE) == 0)?;
        let mut picture = if head.layout == LAYOUT_LINK {
            self.linked(&head)?
        } else if LAYOUT_IMAGE.contains(&head.layout) {
            head.pixels()?
        } else {
            return None;
        };
        picture.template = head.flags & FLAG_TEMPLATE != 0;
        Some(picture)
    }

    fn linked(&self, head: &Head) -> Option<Picture> {
        let link = head.tag(TAG_LINK)?;
        if part(link, 0, 4)? != b"KLNI" {
            return None;
        }
        let place = |i: usize| Some(little(link, 8 + 4 * i)? as usize);
        let (x, y, width, height) = (place(0)?, place(1)?, place(2)?, place(3)?);
        let wanted = pairs(link.get(30..)?);
        let atlas = self.walk(b"RENDITIONS", |k, v| {
            let key = self.key(k);
            (key.iter().all(|a| a.1 == attribute(&wanted, a.0)) && Head::read(v)?.layout == LAYOUT_ATLAS).then_some(v)
        })?;
        let all = Head::read(atlas)?.pixels()?;
        if width == 0 || height == 0 || x.checked_add(width)? > all.width || y.checked_add(height)? > all.height {
            return None;
        }
        // Places are counted from the lower edge.
        let top = all.height - y - height;
        let pixels = (top..top + height).flat_map(|row| &all.pixels[row * all.width + x..][..width]).copied().collect();
        Some(Picture { width, height, template: false, pixels })
    }
}

struct Head<'a> {
    flags: u32,
    width: usize,
    height: usize,
    gray: bool,
    layout: u16,
    tags: &'a [u8],
    data: &'a [u8],
}

impl<'a> Head<'a> {
    fn read(d: &'a [u8]) -> Option<Self> {
        if part(d, 0, 4)? != b"ISTC" {
            return None;
        }
        let tags = little(d, 168)? as usize;
        Some(Head {
            flags: little(d, 8)?,
            width: little(d, 12)? as usize,
            height: little(d, 16)? as usize,
            gray: part(d, 24, 4)? == b" 8AG",
            layout: short(d, 36)?,
            tags: part(d, 184, tags)?,
            data: d.get(184 + tags..)?,
        })
    }

    fn tag(&self, wanted: u32) -> Option<&'a [u8]> {
        let mut at = 0;
        loop {
            let (tag, len) = (little(self.tags, at)?, little(self.tags, at + 4)? as usize);
            if tag == wanted {
                return part(self.tags, at + 8, len);
            }
            at = at.checked_add(8)?.checked_add(len)?;
        }
    }

    /// Colours of a wide space are taken as they are.
    fn color(&self) -> Option<[f64; 4]> {
        if self.layout != LAYOUT_COLOR || part(self.data, 0, 4)? != b"RLOC" {
            return None;
        }
        let value = |i: usize| {
            let v = f64::from_le_bytes(part(self.data, 16 + 8 * i, 8)?.try_into().ok()?);
            v.is_finite().then_some(v.clamp(0.0, 1.0))
        };
        match little(self.data, 12)? {
            2 => Some([value(0)?, value(0)?, value(0)?, value(1)?]),
            4 => Some([value(0)?, value(1)?, value(2)?, value(3)?]),
            _ => None,
        }
    }

    fn pixels(&self) -> Option<Picture> {
        let (width, height) = (self.width, self.height);
        let count = width.checked_mul(height).filter(|n| (1..=MAX_PIXELS).contains(n))?;
        let d = self.data;
        if part(d, 0, 4)? != b"MLEC" {
            return None;
        }
        let depth = if self.gray { 2 } else { 4 };
        let body = d.get(16..)?;
        let pixels = match little(d, 8)? {
            0 => plain(part(body, 0, count * depth)?, self.gray),
            // LZFSE, in pieces of some rows each.
            4 => {
                let mut bytes = Vec::with_capacity(count * depth);
                if body.starts_with(b"KCBC") {
                    let mut at = 0;
                    while bytes.len() < count * depth {
                        if part(body, at, 4)? != b"KCBC" {
                            return None;
                        }
                        let len = little(body, at + 16)? as usize;
                        let piece = lzfse::decode(part(body, at + 20, len)?, count * depth - bytes.len()).ok()?;
                        if piece.is_empty() {
                            return None;
                        }
                        bytes.extend(piece);
                        at += 20 + len;
                    }
                } else {
                    bytes = lzfse::decode(body, count * depth).ok()?;
                }
                plain(part(&bytes, 0, count * depth)?, self.gray)
            }
            11 => filtered(body.get(16..)?, width, height, self.gray)?,
            _ => return None,
        };
        Some(Picture { width, height, template: false, pixels })
    }
}

fn plain(d: &[u8], gray: bool) -> Vec<u32> {
    if gray {
        d.chunks_exact(2).map(|p| p[0] as u32 * 0x010101 | (p[1] as u32) << 24).collect()
    } else {
        d.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect()
    }
}

/// Rows with a filter each, similar to PNG. Alpha comes first and as it is,
/// then one filter for each row, then the high and the low bytes of the
/// differences. Colours are split into brightness and two hues.
fn filtered(d: &[u8], width: usize, height: usize, gray: bool) -> Option<Vec<u32>> {
    let channels = if gray { 1 } else { 3 };
    if part(d, 0, 4)? != b"dmp2" {
        return None;
    }
    let (kind, depth) = (d.get(4)?, *d.get(7)? as usize);
    if (short(d, 8)? as usize, short(d, 10)? as usize, depth) != (width, height, channels + 1) {
        return None;
    }
    let count = width * height;
    let size = count * (1 + 2 * channels) + height;
    let data = lzfse::decode(part(d, 16, little(d, 12)? as usize)?, size + 64).ok()?;
    match kind {
        2 => {}
        3 => return Some(plain(part(&data, 0, count * depth)?, gray)),
        _ => return None,
    }
    let data = part(&data, 0, size)?;
    let (alpha, rest) = data.split_at(count);
    let (filters, rest) = rest.split_at(height);
    let (high, low) = rest.split_at(count * channels);
    // The lowest bit is the sign.
    let difference = |i: usize| {
        let v = (high[i] as i32) << 8 | low[i] as i32;
        if v & 1 != 0 { -(v >> 1) } else { v >> 1 }
    };
    let mut above = vec![[0i32; 3]; width + 1];
    let mut row = above.clone();
    let mut out = Vec::with_capacity(count);
    for y in 0..height {
        for x in 0..width {
            let (left, up, corner) = (row[x], above[x + 1], above[x]);
            let guess = match filters[y] {
                0 => [0; 3],
                1 if (up[0] - corner[0]).abs() <= (left[0] - corner[0]).abs() => left,
                1 | 3 => up,
                2 => left,
                4 => std::array::from_fn(|c| (left[c] + up[c] + 1) >> 1),
                _ => return None,
            };
            let i = y * width + x;
            for c in 0..channels {
                // Damaged data must not add up without limit.
                row[x + 1][c] = (guess[c] + difference(i * channels + c)).clamp(-0xFFFF, 0xFFFF);
            }
            let [light, blue, green] = row[x + 1];
            let limit = |v: i32| v.clamp(0, alpha[i] as i32) as u32;
            let (r, g, b) = (light - green - blue, light + green, light - green + blue);
            out.push((alpha[i] as u32) << 24 | limit(r) << 16 | limit(g) << 8 | limit(b));
        }
        std::mem::swap(&mut row, &mut above);
        row[0] = [0; 3];
    }
    Some(out)
}

/// Writes red, green, blue and alpha. Returns 0 if there is no such colour.
pub unsafe extern "C" fn mxe_catalog_color(data: *const u8, len: usize, name: *const c_char, dark: c_int, out: *mut f64) -> c_int {
    if data.is_null() || name.is_null() {
        return 0;
    }
    let found = Catalog::open(std::slice::from_raw_parts(data, len)).and_then(|c| c.color(CStr::from_ptr(name).to_str().ok()?, dark != 0));
    let Some(color) = found else { return 0 };
    out.copy_from_nonoverlapping(color.as_ptr(), 4);
    1
}

/// Writes width, height and 1 for a template. The caller frees the pixels.
pub unsafe extern "C" fn mxe_catalog_picture(data: *const u8, len: usize, name: *const c_char, scale: c_int, out: *mut u32) -> *mut u32 {
    let found = (|| {
        if data.is_null() || name.is_null() {
            return None;
        }
        Catalog::open(std::slice::from_raw_parts(data, len))?.picture(CStr::from_ptr(name).to_str().ok()?, scale as u16)
    })();
    let Some(p) = found else { return std::ptr::null_mut() };
    let memory = libc::malloc(p.pixels.len() * 4) as *mut u32;
    if !memory.is_null() {
        memory.copy_from_nonoverlapping(p.pixels.as_ptr(), p.pixels.len());
        [p.width as u32, p.height as u32, p.template as u32].iter().enumerate().for_each(|(i, v)| *out.add(i) = *v);
    }
    memory
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Data in an LZFSE block without compression.
    fn stored(d: &[u8]) -> Vec<u8> {
        [b"bvx-", &(d.len() as u32).to_le_bytes()[..], d, b"bvx$"].concat()
    }
    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
    fn shorts(v: &[u16]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
    fn entry(flags: u32, w: u32, h: u32, gray: bool, layout: u16, tags: &[u8], data: &[u8]) -> Vec<u8> {
        let mut d = [b"ISTC", &words(&[17, flags, w, h, 100])[..], if gray { b" 8AG" } else { b"BGRA" }, &[0; 8], &shorts(&[layout, 0]), &[0; 128]].concat();
        d.extend(words(&[tags.len() as u32, 1, 0, data.len() as u32]));
        [&d, tags, data].concat()
    }
    fn packed(kind: u32, body: &[u8]) -> Vec<u8> {
        [b"MLEC", &words(&[0, kind, body.len() as u32])[..], body].concat()
    }
    fn deep(kind: u8, w: u16, h: u16, channels: u8, body: &[u8]) -> Vec<u8> {
        let body = stored(body);
        packed(11, &[&words(&[1, channels as u32, 0, 0])[..], b"dmp2", &[kind, 1, 10, channels], &shorts(&[w, h]), &words(&[body.len() as u32]), &body].concat())
    }

    fn store(facets: &[(&str, u16)], entries: &[(Vec<u16>, Vec<u8>)]) -> Vec<u8> {
        let mut blocks: Vec<Vec<u8>> = vec![vec![]];
        let mut names = vec![];
        let tree = |blocks: &mut Vec<Vec<u8>>, items: Vec<(Vec<u8>, Vec<u8>)>| {
            let mut leaf = [&1u16.to_be_bytes()[..], &(items.len() as u16).to_be_bytes(), &[0; 8]].concat();
            for (k, v) in items {
                leaf.extend((blocks.len() as u32 + 1).to_be_bytes());
                leaf.extend((blocks.len() as u32).to_be_bytes());
                blocks.extend([k, v]);
            }
            blocks.push(leaf);
            blocks.push([b"tree", &1u32.to_be_bytes()[..], &(blocks.len() as u32 - 1).to_be_bytes(), &[0; 8]].concat());
            blocks.len() as u32 - 1
        };
        blocks.push([b"tmfk", &words(&[0, 5])[..], &words(&[7, 1, 2, 17, 12])].concat());
        names.push(("KEYFORMAT", 1));
        let facets = facets.iter().map(|(n, id)| (n.as_bytes().to_vec(), shorts(&[0, 0, 3, 1, 85, 2, 181, 17, *id]))).collect();
        names.push(("FACETKEYS", tree(&mut blocks, facets)));
        names.push(("APPEARANCEKEYS", tree(&mut blocks, vec![(b"NSAppearanceNameDarkAqua".to_vec(), shorts(&[1]))])));
        let entries = entries.iter().map(|(k, v)| (shorts(k), v.clone())).collect();
        names.push(("RENDITIONS", tree(&mut blocks, entries)));
        let (mut out, mut index) = (vec![0u8; 32], (blocks.len() as u32).to_be_bytes().to_vec());
        for b in &blocks {
            index.extend([(out.len() as u32).to_be_bytes(), (b.len() as u32).to_be_bytes()].concat());
            out.extend(b);
        }
        let mut list = (names.len() as u32).to_be_bytes().to_vec();
        for (n, i) in names {
            list.extend([&i.to_be_bytes()[..], &[n.len() as u8], n.as_bytes()].concat());
        }
        let (a, b) = (out.len() as u32, (out.len() + index.len()) as u32);
        out.extend(index);
        out.extend(list);
        out[..8].copy_from_slice(b"BOMStore");
        out[16..20].copy_from_slice(&a.to_be_bytes());
        out[24..28].copy_from_slice(&b.to_be_bytes());
        out
    }

    fn sample() -> Vec<u8> {
        let sheet: Vec<u32> = (0..12).map(|i| 0xFF000000 | i).collect();
        let link = [b"KLNI", &words(&[0, 1, 0, 2, 2])[..], &shorts(&[12, 20, 0]), &shorts(&[1, 9, 2, 181, 12, 1, 0, 0])].concat();
        let tags = [&words(&[1001, 4, 7, TAG_LINK, link.len() as u32])[..], &link].concat();
        let rows = [&words(&[0x4342434B, 0, 0, 1, 20])[..], &stored(&words(&[1, 2]))].concat();
        let color = |v: &[f64]| {
            let data = [b"RLOC", &words(&[1, 1, v.len() as u32])[..], &v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()].concat();
            entry(0, 0, 0, false, LAYOUT_COLOR, &[], &data)
        };
        store(&[("Direct", 5), ("Linked", 6), ("Rows", 7), ("Both", 8), ("Grey", 9)], &[
            (vec![1, 85, 181, 8, 1], color(&[0.0, 0.25, 0.5, 1.0])),
            (vec![0, 85, 181, 8, 1], color(&[1.0, 0.75, 2.0, 0.5])),
            (vec![0, 85, 181, 9, 1], color(&[0.5, 1.0])),
            (vec![0, 85, 181, 5, 1], entry(FLAG_TEMPLATE, 2, 1, true, 12, &[], &packed(0, &[9, 255, 3, 128]))),
            (vec![0, 9, 181, 0, 1], entry(0, 4, 3, false, LAYOUT_ATLAS, &[], &packed(4, &stored(&words(&sheet))))),
            (vec![0, 85, 181, 6, 1], entry(0, 2, 2, false, LAYOUT_LINK, &tags, &[])),
            (vec![0, 85, 181, 7, 2], entry(0, 2, 1, false, 12, &[], &packed(4, &rows))),
        ])
    }

    #[test]
    fn names_scales_and_places() {
        let data = sample();
        let c = Catalog::open(&data).unwrap();
        assert_eq!(c.picture("Direct", 1), Some(Picture { width: 2, height: 1, template: true, pixels: vec![0xFF090909, 0x80030303] }));
        // Two by two, one from the left, at the lower edge.
        assert_eq!(c.picture("Linked", 1).unwrap().pixels, [0xFF000005, 0xFF000006, 0xFF000009, 0xFF00000A]);
        assert_eq!(c.picture("Rows", 2).unwrap().pixels, [1, 2]);
        assert!(c.picture("Rows", 1).is_none() && c.picture("Nothing", 1).is_none());
    }

    #[test]
    fn colors_by_look() {
        let data = sample();
        let c = Catalog::open(&data).unwrap();
        assert_eq!(c.color("Both", false), Some([1.0, 0.75, 1.0, 0.5]));
        assert_eq!(c.color("Both", true), Some([0.0, 0.25, 0.5, 1.0]));
        assert_eq!(c.color("Grey", true), Some([0.5, 0.5, 0.5, 1.0]));
        assert!(c.color("Direct", false).is_none() && c.color("Nothing", false).is_none() && c.picture("Both", 1).is_none());
    }

    #[test]
    fn every_filter() {
        // One channel, three pixels in a row; all differences are +10, then 0.
        let rows = |filters: &[u8]| {
            let n = 3 * filters.len();
            [&vec![255; n][..], filters, &vec![0; n], &[20, 20, 20], &vec![0; n - 3]].concat()
        };
        let read = |f: &[u8]| {
            let d = deep(2, 3, f.len() as u16, 2, &rows(f));
            filtered(&d[32..], 3, f.len(), true).map(|p| p.iter().map(|v| v & 255).collect::<Vec<_>>())
        };
        assert_eq!(read(&[0, 3]).unwrap(), [10, 10, 10, 10, 10, 10]);
        assert_eq!(read(&[2, 0]).unwrap(), [10, 20, 30, 0, 0, 0]);
        assert_eq!(read(&[2, 3, 2]).unwrap(), [10, 20, 30, 10, 20, 30, 0, 0, 0]);
        assert_eq!(read(&[2, 4]).unwrap(), [10, 20, 30, 5, 13, 22]);
        assert_eq!(read(&[2, 1]).unwrap(), [10, 20, 30, 10, 20, 30]);
        assert!(read(&[2, 5]).is_none());
    }

    #[test]
    fn colours_stay_below_alpha() {
        // Brightness 100, blue against red 50, green 20.
        let d = deep(2, 1, 1, 4, &[&[200, 0][..], &[0, 0, 0], &[200, 100, 40]].concat());
        assert_eq!(filtered(&d[32..], 1, 1, false).unwrap(), [200 << 24 | 30 << 16 | 120 << 8 | 130]);
        let d = deep(2, 1, 1, 4, &[&[100, 0][..], &[1, 0, 0], &[200, 100, 40]].concat());
        assert_eq!(filtered(&d[32..], 1, 1, false).unwrap(), [100 << 24 | 0x646464]);
    }

    #[test]
    fn damaged_files_are_refused() {
        let data = sample();
        for len in 0..data.len() {
            let _ = Catalog::open(&data[..len]).map(|c| ["Direct", "Linked", "Rows"].map(|n| c.picture(n, 1).is_some()));
        }
        for at in 0..data.len() {
            for value in [0, 1, 127, 255] {
                let mut bad = data.clone();
                bad[at] = value;
                let _ = Catalog::open(&bad).map(|c| ["Direct", "Linked", "Rows"].map(|n| (c.picture(n, 1), c.picture(n, 2), c.color("Both", true), c.color("Grey", false))));
            }
        }
    }
}
