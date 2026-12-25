#![allow(dead_code)]
//! TrueType font parser for `no_std` environments.
//!
//! Zero-copy parser that operates on `&[u8]` references into raw TTF data.
//! Supports TrueType glyf outlines, cmap format 4 and 12
//! character mapping, horizontal metrics, and CBDT/CBLC color bitmap lookup.

use crate::cff;
use alloc::sync::Arc;
use alloc::vec::Vec;
use variation::{rounded, Variation};

// Belongs to this file, which others include by its path.
#[path = "variation.rs"]
mod variation;

// ---------------------------------------------------------------------------
// FontData — dual-mode storage (embedded static or heap-allocated)
// ---------------------------------------------------------------------------

/// Font data storage: either a static reference (embedded in .rodata, shared
/// across processes) or an owned heap allocation (for user-loaded fonts).
pub enum FontData {
    /// Embedded system font — points into .rodata, zero-copy, shared pages.
    Static(&'static [u8]),
    /// Dynamically loaded font — owned heap allocation.
    Owned(Vec<u8>),
    /// The file of a variable font, for all of its cuts.
    Shared(Arc<Vec<u8>>),
}

impl core::ops::Deref for FontData {
    type Target = [u8];
    #[inline]
    fn deref(&self) -> &[u8] {
        match self {
            FontData::Static(s) => s,
            FontData::Owned(v) => v,
            FontData::Shared(v) => v,
        }
    }
}

// ---------------------------------------------------------------------------
// Big-endian reader helpers
// ---------------------------------------------------------------------------

/// Read a big-endian `u16` from `data` at `offset`.
#[inline]
fn read_u16_be(data: &[u8], offset: usize) -> u16 {
    let b = &data[offset..offset + 2];
    (b[0] as u16) << 8 | b[1] as u16
}

/// Read a big-endian `i16` from `data` at `offset`.
#[inline]
fn read_i16_be(data: &[u8], offset: usize) -> i16 {
    read_u16_be(data, offset) as i16
}

/// Read a big-endian `u32` from `data` at `offset`.
#[inline]
fn read_u32_be(data: &[u8], offset: usize) -> u32 {
    let b = &data[offset..offset + 4];
    (b[0] as u32) << 24 | (b[1] as u32) << 16 | (b[2] as u32) << 8 | b[3] as u32
}

// ---------------------------------------------------------------------------
// Glyph outline types
// ---------------------------------------------------------------------------

/// A single point in a glyph outline.
#[derive(Debug, Clone, Copy)]
pub struct GlyphPoint {
    pub x: i16,
    pub y: i16,
    pub on_curve: bool,
}

/// Parsed glyph outline data (simple or flattened composite).
#[derive(Debug, Clone)]
pub struct GlyphOutline {
    pub num_contours: i16,
    pub x_min: i16,
    pub y_min: i16,
    pub x_max: i16,
    pub y_max: i16,
    pub contour_ends: Vec<u16>,
    pub points: Vec<GlyphPoint>,
}

impl GlyphOutline {
    /// Take the bounds from the points.
    fn settle_bounds(&mut self) {
        let bounds = |values: &mut dyn Iterator<Item = i16>| values.fold(None, |found: Option<(i16, i16)>, value| {
            Some(found.map_or((value, value), |(low, high)| (low.min(value), high.max(value))))
        }).unwrap_or((0, 0));
        (self.x_min, self.x_max) = bounds(&mut self.points.iter().map(|p| p.x));
        (self.y_min, self.y_max) = bounds(&mut self.points.iter().map(|p| p.y));
    }
}

// ---------------------------------------------------------------------------
// Simple-glyph flag bits
// ---------------------------------------------------------------------------

const ON_CURVE_POINT: u8 = 0x01;
const X_SHORT_VECTOR: u8 = 0x02;
const Y_SHORT_VECTOR: u8 = 0x04;
const REPEAT_FLAG: u8 = 0x08;
const X_IS_SAME_OR_POSITIVE: u8 = 0x10;
const Y_IS_SAME_OR_POSITIVE: u8 = 0x20;

// ---------------------------------------------------------------------------
// Composite-glyph flag bits
// ---------------------------------------------------------------------------

const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_XY_VALUES: u16 = 0x0002;
const WE_HAVE_A_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;

// ---------------------------------------------------------------------------
// Bitmap glyph data (from CBDT/CBLC)
// ---------------------------------------------------------------------------

/// Bitmap glyph data extracted from CBDT, with metrics from SmallGlyphMetrics.
pub struct BitmapGlyphData<'a> {
    pub width: u8,
    pub height: u8,
    pub bearing_x: i8,
    pub bearing_y: i8,
    pub advance: u8,
    /// The ppem of the strike this glyph came from.
    pub strike_ppem: u8,
    /// Raw PNG data from CBDT (imageFormat 17).
    pub png_data: &'a [u8],
}

// ---------------------------------------------------------------------------
// TtfFont
// ---------------------------------------------------------------------------

/// Parsed TrueType font.
pub struct TtfFont {
    /// Raw TTF file data (static or heap-allocated).
    pub data: FontData,

    /// Number of glyphs in the font (from `maxp`).
    pub num_glyphs: u16,
    /// Design units per em square (from `head`).
    pub units_per_em: u16,
    /// Typographic ascent (from `hhea`).
    pub ascent: i16,
    /// Typographic descent (from `hhea`, typically negative).
    pub descent: i16,
    /// Line gap (from `hhea`).
    pub line_gap: i16,
    /// Index-to-loc format: 0 = short (u16 offsets), 1 = long (u32 offsets).
    pub loca_format: i16,

    /// Byte offset of the `cmap` table in `data`.
    pub cmap_offset: usize,
    /// Byte offset of the `glyf` table in `data`.
    pub glyf_offset: usize,
    /// Byte offset of the `loca` table in `data`.
    pub loca_offset: usize,
    /// Byte offset of the `hmtx` table in `data`.
    pub hmtx_offset: usize,
    /// Byte offset and length of the `CFF ` table in `data`.
    pub cff_offset: usize,
    pub cff_length: usize,

    /// Number of long horizontal metrics (from `hhea`).
    pub num_h_metrics: u16,

    /// True if font has glyf/loca or CFF tables (outline glyphs).
    pub has_outlines: bool,
    /// True if font has glyf/loca TrueType outlines.
    pub has_glyf_outlines: bool,
    /// True if font has OpenType/CFF outlines.
    pub has_cff_outlines: bool,
    /// True if font has CBLC/CBDT tables (bitmap glyphs).
    pub has_bitmaps: bool,
    /// Byte offset of the `CBLC` table.
    pub cblc_offset: usize,
    /// Byte offset of the `CBDT` table.
    pub cbdt_offset: usize,
    /// Not the default cut of a variable font.
    variation: Option<Variation>,
}

impl TtfFont {
    // ------------------------------------------------------------------
    // Parsing
    // ------------------------------------------------------------------

    /// Parse a TrueType font from heap-allocated file data (user-loaded fonts).
    pub fn parse(data: Vec<u8>) -> Option<Self> {
        Self::parse_inner(FontData::Owned(data))
    }

    /// Parse a TrueType font from a static byte slice (embedded system fonts).
    pub fn parse_static(data: &'static [u8]) -> Option<Self> {
        Self::parse_inner(FontData::Static(data))
    }

    fn parse_inner(data: FontData) -> Option<Self> {
        if data.len() < 12 {
            return None;
        }

        let magic = read_u32_be(&data, 0);
        if magic != 0x00010000 && magic != 0x74727565 && magic != 0x4F54544F {
            return None;
        }

        let num_tables = read_u16_be(&data, 4) as usize;
        if data.len() < 12 + num_tables * 16 {
            return None;
        }

        let mut head_off: Option<usize> = None;
        let mut maxp_off: Option<usize> = None;
        let mut cmap_off: Option<usize> = None;
        let mut hhea_off: Option<usize> = None;
        let mut hmtx_off: Option<usize> = None;
        let mut loca_off: Option<usize> = None;
        let mut glyf_off: Option<usize> = None;
        let mut cff_rec: Option<(usize, usize)> = None;
        let mut cblc_off: Option<usize> = None;
        let mut cbdt_off: Option<usize> = None;

        for i in 0..num_tables {
            let rec = 12 + i * 16;
            let tag = read_u32_be(&data, rec);
            let offset = read_u32_be(&data, rec + 8) as usize;
            let length = read_u32_be(&data, rec + 12) as usize;

            match tag {
                0x68656164 => head_off = Some(offset), // 'head'
                0x6D617870 => maxp_off = Some(offset), // 'maxp'
                0x636D6170 => cmap_off = Some(offset), // 'cmap'
                0x68686561 => hhea_off = Some(offset), // 'hhea'
                0x686D7478 => hmtx_off = Some(offset), // 'hmtx'
                0x6C6F6361 => loca_off = Some(offset), // 'loca'
                0x676C7966 => glyf_off = Some(offset), // 'glyf'
                0x43464620 => cff_rec = Some((offset, length)), // 'CFF '
                0x43424C43 => cblc_off = Some(offset), // 'CBLC'
                0x43424454 => cbdt_off = Some(offset), // 'CBDT'
                _ => {}
            }
        }

        // Required tables
        let head_off = head_off?;
        let maxp_off = maxp_off?;
        let cmap_off = cmap_off?;
        let hhea_off = hhea_off?;
        let hmtx_off = hmtx_off?;

        // Outline tables are optional (bitmap-only fonts like NotoColorEmoji)
        let has_glyf_outlines = loca_off.is_some() && glyf_off.is_some();
        let glyf_off = glyf_off.unwrap_or(0);
        let loca_off = loca_off.unwrap_or(0);
        let (cff_off, cff_len) = cff_rec.unwrap_or((0, 0));
        let has_cff_outlines = cff_len > 0 && data.len() >= cff_off.saturating_add(cff_len);
        let has_outlines = has_glyf_outlines || has_cff_outlines;
        // Bitmap tables are optional
        let has_bitmaps = cblc_off.is_some() && cbdt_off.is_some();
        let cblc_off = cblc_off.unwrap_or(0);
        let cbdt_off = cbdt_off.unwrap_or(0);

        if data.len() < head_off + 54 { return None; }
        if read_u32_be(&data, head_off + 12) != 0x5F0F3CF5 {
            return None;
        }
        let units_per_em = read_u16_be(&data, head_off + 18);
        let loca_format = read_i16_be(&data, head_off + 50);
        if units_per_em == 0 || !(loca_format == 0 || loca_format == 1) {
            return None;
        }

        if data.len() < maxp_off + 6 { return None; }
        let num_glyphs = read_u16_be(&data, maxp_off + 4);
        if num_glyphs == 0 {
            return None;
        }

        if data.len() < cmap_off + 4 || read_u16_be(&data, cmap_off) != 0 {
            return None;
        }
        let cmap_subtables = read_u16_be(&data, cmap_off + 2);
        if cmap_subtables == 0 || cmap_subtables > 64 {
            return None;
        }

        if data.len() < hhea_off + 36 { return None; }
        let ascent = read_i16_be(&data, hhea_off + 4);
        let descent = read_i16_be(&data, hhea_off + 6);
        let line_gap = read_i16_be(&data, hhea_off + 8);
        let num_h_metrics = read_u16_be(&data, hhea_off + 34);

        Some(TtfFont {
            data,
            num_glyphs,
            units_per_em,
            ascent,
            descent,
            line_gap,
            loca_format,
            cmap_offset: cmap_off,
            glyf_offset: glyf_off,
            loca_offset: loca_off,
            hmtx_offset: hmtx_off,
            cff_offset: cff_off,
            cff_length: cff_len,
            num_h_metrics,
            has_outlines,
            has_glyf_outlines,
            has_cff_outlines,
            has_bitmaps,
            cblc_offset: cblc_off,
            cbdt_offset: cbdt_off,
            variation: None,
        })
    }

    /// Another weight or width of a variable font. Both share the file.
    pub(crate) fn with_cut(&mut self, weight: u16, width: u16) -> Option<Self> {
        if !self.has_glyf_outlines {
            return None;
        }
        let variation = Variation::cut(&self.data, self.num_glyphs, weight, width)?;
        let data = match &mut self.data {
            FontData::Static(data) => FontData::Static(data),
            FontData::Shared(data) => FontData::Shared(Arc::clone(data)),
            FontData::Owned(data) => {
                let data = Arc::new(core::mem::take(data));
                self.data = FontData::Shared(Arc::clone(&data));
                FontData::Shared(data)
            }
        };
        let mut cut = Self::parse_inner(data)?;
        cut.variation = Some(variation);
        Some(cut)
    }

    /// Whether both are cuts of one loaded file.
    pub(crate) fn shares_file(&self, other: &Self) -> bool {
        matches!((&self.data, &other.data), (FontData::Shared(a), FontData::Shared(b)) if Arc::ptr_eq(a, b))
    }

    /// Points of a glyph, or parts of one made of others.
    fn point_count(&self, glyph_id: u16) -> usize {
        let d = &self.data;
        let Some(abs) = self.glyph_offset(glyph_id).map(|offset| self.glyf_offset + offset) else { return 0 };
        if d.len() < abs + 10 { return 0; }
        let contours = read_i16_be(d, abs);
        if contours >= 0 {
            let last = abs + 8 + contours as usize * 2;
            return if contours == 0 || d.len() < last + 2 { 0 } else { read_u16_be(d, last) as usize + 1 };
        }
        let (mut off, mut count) = (abs + 10, 0);
        while off + 2 <= d.len() {
            let flags = read_u16_be(d, off);
            count += 1;
            off += 4 + if flags & ARG_1_AND_2_ARE_WORDS != 0 { 4 } else { 2 };
            off += if flags & WE_HAVE_A_SCALE != 0 { 2 }
                else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 { 4 }
                else if flags & WE_HAVE_A_TWO_BY_TWO != 0 { 8 } else { 0 };
            if flags & MORE_COMPONENTS == 0 { break; }
        }
        count
    }

    // ------------------------------------------------------------------
    // cmap: character -> glyph mapping (format 4 + format 12)
    // ------------------------------------------------------------------

    fn cmap_subtables(&self) -> (Option<usize>, Option<usize>) {
        let d = &self.data;
        let cmap = self.cmap_offset;

        if d.len() < cmap + 4 { return (None, None); }

        let num_subtables = read_u16_be(d, cmap + 2) as usize;
        if d.len() < cmap + 4 + num_subtables * 8 { return (None, None); }

        // Scan subtables: prefer format 12 (full Unicode), fall back to format 4 (BMP)
        let mut fmt12_offset: Option<usize> = None;
        let mut fmt4_offset: Option<usize> = None;

        for i in 0..num_subtables {
            let rec = cmap + 4 + i * 8;
            let platform = read_u16_be(d, rec);
            let encoding = read_u16_be(d, rec + 2);
            let offset = read_u32_be(d, rec + 4) as usize;
            let abs = cmap + offset;

            if d.len() < abs + 4 { continue; }
            let format = read_u16_be(d, abs);

            if format == 12 && platform == 3 && encoding == 10 {
                fmt12_offset = Some(abs);
            } else if format == 4 {
                if platform == 3 && encoding == 1 {
                    fmt4_offset = Some(abs);
                } else if platform == 0 && fmt4_offset.is_none() {
                    fmt4_offset = Some(abs);
                }
            }
        }

        (fmt12_offset, fmt4_offset)
    }

    /// Find a test character within this face, including symbol-only webfonts.
    /// Bound both segment visits and glyph lookups for sparse/untrusted cmaps.
    pub fn probe_char(&self) -> Option<char> {
        let d = &self.data;
        let subtables = self.cmap_subtables();
        for (format12, sub) in [(true, subtables.0), (false, subtables.1)] {
            let Some(sub) = sub else { continue };
            if d.len() < sub + 16 { continue; }
            let groups = if format12 {
                read_u32_be(d, sub + 12) as usize
            } else {
                read_u16_be(d, sub + 6) as usize / 2
            };
            let stride = if format12 { 12 } else { 8 };
            if groups > (d.len() - sub - 16) / stride { continue; }
            let mut remaining = 512;
            for i in 0..groups.min(512) {
                let (start, end) = if format12 {
                    let pos = sub + 16 + i * 12;
                    (read_u32_be(d, pos), read_u32_be(d, pos + 4))
                } else {
                    let pos = sub + 14 + i * 2;
                    (read_u16_be(d, pos + 2 + groups * 2) as u32, read_u16_be(d, pos) as u32)
                };
                for cp in (start..=end.min(0x10ffff)).take(remaining) {
                    remaining -= 1;
                    let Some(ch) = char::from_u32(cp) else { continue };
                    if ch.is_control() || ch.is_whitespace() { continue; }
                    let gid = self.lookup_glyph(cp, subtables);
                    if gid == 0 || gid >= self.num_glyphs || self.advance_width(gid) == 0 { continue; }
                    if let Some(offset) = self.glyph_offset(gid) {
                        let glyph = self.glyf_offset + offset;
                        if d.len() >= glyph + 10 && read_i16_be(d, glyph) != 0 {
                            return Some(ch);
                        }
                    }
                }
                if remaining == 0 { break; }
            }
        }
        None
    }

    /// Whether the `post` table declares one width for all glyphs.
    pub fn is_fixed_pitch(&self) -> bool {
        let d = &self.data;
        (0..read_u16_be(d, 4) as usize).map(|i| 12 + i * 16)
            .find(|&r| d.get(r..r + 4) == Some(b"post"))
            .map(|r| read_u32_be(d, r + 8) as usize)
            .and_then(|p| d.get(p.checked_add(12)?..p.checked_add(16)?))
            .is_some_and(|v| v != [0; 4])
    }

    pub fn char_to_glyph(&self, codepoint: u32) -> u16 {
        self.lookup_glyph(codepoint, self.cmap_subtables())
    }

    fn lookup_glyph(&self, codepoint: u32, (fmt12_offset, fmt4_offset): (Option<usize>, Option<usize>)) -> u16 {
        // Try format 12 first (supports all Unicode codepoints)
        if let Some(sub) = fmt12_offset {
            let gid = self.cmap_format12_lookup(sub, codepoint);
            if gid != 0 { return gid; }
        }

        // Fall back to format 4 (BMP only)
        if codepoint <= 0xFFFF {
            if let Some(sub) = fmt4_offset {
                return self.cmap_format4_lookup(sub, codepoint as u16);
            }
        }

        0
    }

    /// Lookup codepoint in a cmap format 12 subtable (segmented coverage, 32-bit).
    fn cmap_format12_lookup(&self, sub: usize, codepoint: u32) -> u16 {
        let d = &self.data;
        // Format 12 header: format(2) + reserved(2) + length(4) + language(4) + numGroups(4) = 16 bytes
        if d.len() < sub + 16 { return 0; }
        let num_groups = read_u32_be(d, sub + 12) as usize;
        if d.len() < sub + 16 + num_groups * 12 { return 0; }

        // Binary search through groups
        let groups_base = sub + 16;
        let mut lo: usize = 0;
        let mut hi: usize = num_groups;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let entry = groups_base + mid * 12;
            let end_char = read_u32_be(d, entry + 4);
            if end_char < codepoint {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }

        if lo >= num_groups { return 0; }
        let entry = groups_base + lo * 12;
        let start_char = read_u32_be(d, entry);
        let end_char = read_u32_be(d, entry + 4);
        let start_glyph = read_u32_be(d, entry + 8);

        if codepoint >= start_char && codepoint <= end_char {
            start_glyph.checked_add(codepoint - start_char)
                .and_then(|id| u16::try_from(id).ok()).unwrap_or(0)
        } else {
            0
        }
    }

    /// Lookup codepoint in a cmap format 4 subtable (segmented mapping, 16-bit BMP).
    fn cmap_format4_lookup(&self, sub: usize, cp: u16) -> u16 {
        let d = &self.data;

        if d.len() < sub + 14 { return 0; }
        let seg_count_x2 = read_u16_be(d, sub + 6) as usize;
        let seg_count = seg_count_x2 / 2;
        if seg_count == 0 { return 0; }

        let end_code_base = sub + 14;
        let start_code_base = end_code_base + seg_count_x2 + 2;
        let id_delta_base = start_code_base + seg_count_x2;
        let id_range_offset_base = id_delta_base + seg_count_x2;

        let table_end = id_range_offset_base + seg_count_x2;
        if d.len() < table_end { return 0; }

        let mut lo: usize = 0;
        let mut hi: usize = seg_count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let end_code = read_u16_be(d, end_code_base + mid * 2);
            if end_code < cp {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }

        if lo >= seg_count { return 0; }

        let seg = lo;
        let end_code = read_u16_be(d, end_code_base + seg * 2);
        let start_code = read_u16_be(d, start_code_base + seg * 2);

        if cp < start_code || cp > end_code { return 0; }

        let id_delta = read_i16_be(d, id_delta_base + seg * 2);
        let id_range_offset = read_u16_be(d, id_range_offset_base + seg * 2);

        if id_range_offset == 0 {
            return (cp as i32 + id_delta as i32) as u16;
        }

        let glyph_id_addr = id_range_offset_base
            + seg * 2
            + id_range_offset as usize
            + (cp as usize - start_code as usize) * 2;

        if glyph_id_addr + 2 > d.len() { return 0; }

        let glyph_id = read_u16_be(d, glyph_id_addr);
        if glyph_id == 0 { return 0; }

        (glyph_id as i32 + id_delta as i32) as u16
    }

    // ------------------------------------------------------------------
    // loca: glyph -> byte offset inside `glyf`
    // ------------------------------------------------------------------

    pub fn glyph_offset(&self, glyph_id: u16) -> Option<usize> {
        if !self.has_glyf_outlines { return None; }
        if glyph_id >= self.num_glyphs {
            return None;
        }
        let d = &self.data;
        let loca = self.loca_offset;
        let id = glyph_id as usize;

        let (off, next_off) = if self.loca_format == 0 {
            let base = loca + id * 2;
            if d.len() < base + 4 { return None; }
            let o = read_u16_be(d, base) as usize * 2;
            let n = read_u16_be(d, base + 2) as usize * 2;
            (o, n)
        } else {
            let base = loca + id * 4;
            if d.len() < base + 8 { return None; }
            let o = read_u32_be(d, base) as usize;
            let n = read_u32_be(d, base + 4) as usize;
            (o, n)
        };

        if off == next_off {
            return None;
        }

        Some(off)
    }

    // ------------------------------------------------------------------
    // hmtx: horizontal metrics
    // ------------------------------------------------------------------

    pub fn advance_width(&self, glyph_id: u16) -> u16 {
        let d = &self.data;
        let hmtx = self.hmtx_offset;

        let idx = if glyph_id < self.num_h_metrics {
            glyph_id as usize
        } else {
            (self.num_h_metrics as usize).saturating_sub(1)
        };

        let off = hmtx + idx * 4;
        if d.len() < off + 2 { return 0; }
        let usual = read_u16_be(d, off);
        match &self.variation {
            Some(variation) => variation.advance(d, glyph_id, usual, || self.point_count(glyph_id)),
            None => usual,
        }
    }

    pub fn lsb(&self, glyph_id: u16) -> i16 {
        let d = &self.data;
        let hmtx = self.hmtx_offset;
        let nhm = self.num_h_metrics as usize;

        if (glyph_id as usize) < nhm {
            let off = hmtx + glyph_id as usize * 4 + 2;
            if d.len() < off + 2 { return 0; }
            read_i16_be(d, off)
        } else {
            let lsb_base = hmtx + nhm * 4;
            let idx = glyph_id as usize - nhm;
            let off = lsb_base + idx * 2;
            if d.len() < off + 2 { return 0; }
            read_i16_be(d, off)
        }
    }

    // ------------------------------------------------------------------
    // glyf: glyph outlines
    // ------------------------------------------------------------------

    pub fn glyph_outline(&self, glyph_id: u16) -> Option<GlyphOutline> {
        if !self.has_outlines { return None; }
        if self.has_cff_outlines && !self.has_glyf_outlines {
            let end = self.cff_offset.checked_add(self.cff_length)?;
            let cff_data = self.data.get(self.cff_offset..end)?;
            return cff::glyph_outline(cff_data, glyph_id);
        }
        self.glyph_outline_depth(glyph_id, 0)
    }

    fn glyph_outline_depth(&self, glyph_id: u16, depth: u32) -> Option<GlyphOutline> {
        if depth > 32 { return None; }

        let rel_off = self.glyph_offset(glyph_id)?;
        let abs = self.glyf_offset + rel_off;
        let d = &self.data;

        if d.len() < abs + 10 { return None; }

        let num_contours = read_i16_be(d, abs);
        let x_min = read_i16_be(d, abs + 2);
        let y_min = read_i16_be(d, abs + 4);
        let x_max = read_i16_be(d, abs + 6);
        let y_max = read_i16_be(d, abs + 8);

        if num_contours >= 0 {
            self.parse_simple_glyph(glyph_id, abs, num_contours, x_min, y_min, x_max, y_max)
        } else {
            self.parse_composite_glyph(glyph_id, abs, x_min, y_min, x_max, y_max, depth)
        }
    }

    fn parse_simple_glyph(
        &self, glyph_id: u16, abs: usize, num_contours: i16,
        x_min: i16, y_min: i16, x_max: i16, y_max: i16,
    ) -> Option<GlyphOutline> {
        let d = &self.data;
        let nc = num_contours as usize;

        let mut off = abs + 10;
        if d.len() < off + nc * 2 { return None; }

        let mut contour_ends = Vec::with_capacity(nc);
        for i in 0..nc {
            contour_ends.push(read_u16_be(d, off + i * 2));
        }
        off += nc * 2;

        let num_points = match contour_ends.last() {
            Some(&last) => last as usize + 1,
            None => {
                return Some(GlyphOutline {
                    num_contours, x_min, y_min, x_max, y_max,
                    contour_ends, points: Vec::new(),
                });
            }
        };

        if d.len() < off + 2 { return None; }
        let instruction_len = read_u16_be(d, off) as usize;
        off += 2 + instruction_len;
        if off > d.len() { return None; }

        let mut flags: Vec<u8> = Vec::with_capacity(num_points);
        while flags.len() < num_points {
            if off >= d.len() { return None; }
            let flag = d[off];
            off += 1;
            flags.push(flag);

            if flag & REPEAT_FLAG != 0 {
                if off >= d.len() { return None; }
                let repeat = d[off] as usize;
                off += 1;
                for _ in 0..repeat {
                    if flags.len() >= num_points { break; }
                    flags.push(flag);
                }
            }
        }

        let mut x_coords: Vec<i16> = Vec::with_capacity(num_points);
        let mut x: i16 = 0;
        for i in 0..num_points {
            let f = flags[i];
            if f & X_SHORT_VECTOR != 0 {
                if off >= d.len() { return None; }
                let dx = d[off] as i16;
                off += 1;
                if f & X_IS_SAME_OR_POSITIVE != 0 { x += dx; } else { x -= dx; }
            } else if f & X_IS_SAME_OR_POSITIVE != 0 {
                // same
            } else {
                if off + 2 > d.len() { return None; }
                x += read_i16_be(d, off);
                off += 2;
            }
            x_coords.push(x);
        }

        let mut y_coords: Vec<i16> = Vec::with_capacity(num_points);
        let mut y: i16 = 0;
        for i in 0..num_points {
            let f = flags[i];
            if f & Y_SHORT_VECTOR != 0 {
                if off >= d.len() { return None; }
                let dy = d[off] as i16;
                off += 1;
                if f & Y_IS_SAME_OR_POSITIVE != 0 { y += dy; } else { y -= dy; }
            } else if f & Y_IS_SAME_OR_POSITIVE != 0 {
                // same
            } else {
                if off + 2 > d.len() { return None; }
                y += read_i16_be(d, off);
                off += 2;
            }
            y_coords.push(y);
        }

        let mut points = Vec::with_capacity(num_points);
        for i in 0..num_points {
            points.push(GlyphPoint {
                x: x_coords[i], y: y_coords[i],
                on_curve: flags[i] & ON_CURVE_POINT != 0,
            });
        }

        let mut outline = GlyphOutline {
            num_contours, x_min, y_min, x_max, y_max, contour_ends, points,
        };
        if let Some(variation) = &self.variation {
            let places: Vec<(i16, i16)> = outline.points.iter().map(|p| (p.x, p.y)).collect();
            if let Some(moves) = variation.moves(d, glyph_id, num_points, Some((&places, &outline.contour_ends))) {
                for (point, (x, y)) in outline.points.iter_mut().zip(moves.points) {
                    point.x = rounded(point.x as f32 + x) as i16;
                    point.y = rounded(point.y as f32 + y) as i16;
                }
            }
            outline.settle_bounds();
        }
        Some(outline)
    }

    fn parse_composite_glyph(
        &self, glyph_id: u16, abs: usize,
        x_min: i16, y_min: i16, x_max: i16, y_max: i16,
        depth: u32,
    ) -> Option<GlyphOutline> {
        let d = &self.data;
        let mut off = abs + 10;

        let moves = self.variation.as_ref()
            .and_then(|variation| variation.moves(d, glyph_id, self.point_count(glyph_id), None));
        let mut part = 0;
        let mut all_points: Vec<GlyphPoint> = Vec::new();
        let mut all_contour_ends: Vec<u16> = Vec::new();

        loop {
            if off + 4 > d.len() { return None; }

            let flags = read_u16_be(d, off);
            let component_glyph = read_u16_be(d, off + 2);
            off += 4;

            let (mut arg1, mut arg2): (i32, i32);
            if flags & ARG_1_AND_2_ARE_WORDS != 0 {
                if off + 4 > d.len() { return None; }
                if flags & ARGS_ARE_XY_VALUES != 0 {
                    arg1 = read_i16_be(d, off) as i32;
                    arg2 = read_i16_be(d, off + 2) as i32;
                } else {
                    arg1 = read_u16_be(d, off) as i32;
                    arg2 = read_u16_be(d, off + 2) as i32;
                }
                off += 4;
            } else {
                if off + 2 > d.len() { return None; }
                if flags & ARGS_ARE_XY_VALUES != 0 {
                    arg1 = d[off] as i8 as i32;
                    arg2 = d[off + 1] as i8 as i32;
                } else {
                    arg1 = d[off] as i32;
                    arg2 = d[off + 1] as i32;
                }
                off += 2;
            }

            if let Some(&(x, y)) = moves.as_ref().and_then(|moves| moves.points.get(part)) {
                arg1 += rounded(x);
                arg2 += rounded(y);
            }
            part += 1;

            let mut a: i32 = 0x4000;
            let mut b: i32 = 0;
            let mut c: i32 = 0;
            let mut dd: i32 = 0x4000;

            if flags & WE_HAVE_A_SCALE != 0 {
                if off + 2 > d.len() { return None; }
                a = read_i16_be(d, off) as i32;
                dd = a;
                off += 2;
            } else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 {
                if off + 4 > d.len() { return None; }
                a = read_i16_be(d, off) as i32;
                dd = read_i16_be(d, off + 2) as i32;
                off += 4;
            } else if flags & WE_HAVE_A_TWO_BY_TWO != 0 {
                if off + 8 > d.len() { return None; }
                a = read_i16_be(d, off) as i32;
                b = read_i16_be(d, off + 2) as i32;
                c = read_i16_be(d, off + 4) as i32;
                dd = read_i16_be(d, off + 6) as i32;
                off += 8;
            }

            if let Some(component) = self.glyph_outline_depth(component_glyph, depth + 1) {
                let point_base = all_points.len() as u16;

                for pt in &component.points {
                    let px = pt.x as i32;
                    let py = pt.y as i32;

                    let tx = if flags & ARGS_ARE_XY_VALUES != 0 { arg1 } else { 0 };
                    let ty = if flags & ARGS_ARE_XY_VALUES != 0 { arg2 } else { 0 };

                    let new_x = ((a * px + b * py) >> 14) + tx;
                    let new_y = ((c * px + dd * py) >> 14) + ty;

                    all_points.push(GlyphPoint {
                        x: new_x as i16, y: new_y as i16, on_curve: pt.on_curve,
                    });
                }

                for &end in &component.contour_ends {
                    all_contour_ends.push(end + point_base);
                }
            }

            if flags & MORE_COMPONENTS == 0 { break; }
        }

        let mut outline = GlyphOutline {
            num_contours: all_contour_ends.len() as i16,
            x_min, y_min, x_max, y_max,
            contour_ends: all_contour_ends,
            points: all_points,
        };
        if self.variation.is_some() {
            outline.settle_bounds();
        }
        Some(outline)
    }

    // ------------------------------------------------------------------
    // CBLC/CBDT: bitmap glyph lookup
    // ------------------------------------------------------------------

    /// Look up a bitmap glyph from CBLC/CBDT tables.
    /// Returns the raw PNG data and metrics for imageFormat 17.
    pub fn get_bitmap_glyph(&self, glyph_id: u16) -> Option<BitmapGlyphData> {
        if !self.has_bitmaps { return None; }
        let d = &self.data;
        let cblc = self.cblc_offset;
        let cbdt = self.cbdt_offset;

        if d.len() < cblc + 8 { return None; }
        let num_sizes = read_u32_be(d, cblc + 4) as usize;

        // Iterate BitmapSize records (48 bytes each, starting at offset 8)
        for s in 0..num_sizes {
            let bs = cblc + 8 + s * 48;
            if d.len() < bs + 48 { continue; }

            let start_glyph = read_u16_be(d, bs + 40);
            let end_glyph = read_u16_be(d, bs + 42);
            if glyph_id < start_glyph || glyph_id > end_glyph { continue; }

            let ppem_x = d[bs + 44];
            let index_sub_array_off = read_u32_be(d, bs) as usize;
            let num_index_sub_tables = read_u32_be(d, bs + 8) as usize;

            let arr_base = cblc + index_sub_array_off;

            // Search IndexSubTableArray entries (8 bytes each)
            for ist in 0..num_index_sub_tables {
                let entry = arr_base + ist * 8;
                if d.len() < entry + 8 { continue; }

                let first = read_u16_be(d, entry);
                let last = read_u16_be(d, entry + 2);
                if glyph_id < first || glyph_id > last { continue; }

                let additional_off = read_u32_be(d, entry + 4) as usize;
                let sub_table = arr_base + additional_off;
                if d.len() < sub_table + 8 { continue; }

                let index_format = read_u16_be(d, sub_table);
                let image_format = read_u16_be(d, sub_table + 2);
                let image_data_offset = read_u32_be(d, sub_table + 4) as usize;

                // Only support imageFormat 17 (SmallGlyphMetrics + PNG data)
                if image_format != 17 { continue; }

                let glyph_idx = (glyph_id - first) as usize;

                let data_offset = match index_format {
                    1 => {
                        // IndexSubTable1: array of u32 sbitOffsets
                        let off_entry = sub_table + 8 + glyph_idx * 4;
                        if d.len() < off_entry + 4 { continue; }
                        let off = read_u32_be(d, off_entry) as usize;
                        cbdt + image_data_offset + off
                    }
                    3 => {
                        // IndexSubTable3: array of u16 sbitOffsets
                        let off_entry = sub_table + 8 + glyph_idx * 2;
                        if d.len() < off_entry + 2 { continue; }
                        let off = read_u16_be(d, off_entry) as usize;
                        cbdt + image_data_offset + off
                    }
                    _ => continue,
                };

                // SmallGlyphMetrics (5 bytes) + dataLen (4 bytes) + PNG data
                if d.len() < data_offset + 9 { continue; }
                let height = d[data_offset];
                let width = d[data_offset + 1];
                let bearing_x = d[data_offset + 2] as i8;
                let bearing_y = d[data_offset + 3] as i8;
                let advance = d[data_offset + 4];
                let data_len = read_u32_be(d, data_offset + 5) as usize;

                if d.len() < data_offset + 9 + data_len { continue; }
                let png_data = &d[data_offset + 9..data_offset + 9 + data_len];

                return Some(BitmapGlyphData {
                    width, height, bearing_x, bearing_y, advance,
                    strike_ppem: ppem_x,
                    png_data,
                });
            }
        }

        None
    }
}


#[cfg(all(test, feature = "host"))]
mod probe_tests {
    use super::*;

    // Re-map the local face's A to a private character. The probe must
    // discover it via cmap, without needing that character in a system face.
    fn remap(code: u32) -> TtfFont {
        let mut face = TtfFont::parse_static(include_bytes!("../../../sysroot/System/fonts/jetbrains-mono.ttf")).unwrap();
        let glyph = face.char_to_glyph('A' as u32);
        assert_ne!(glyph, 0);
        let mut bytes = face.data.to_vec();
        face.cmap_offset = bytes.len();
        let mut word = |n: u16| bytes.extend_from_slice(&n.to_be_bytes());
        for v in [0, 1, 3, if code > 0xffff { 10 } else { 1 }, 0, 12] {
            word(v);
        }
        if code > 0xffff {
            for v in [12 << 16, 28, 0, 1, code, code, u32::from(glyph)] {
                bytes.extend_from_slice(&v.to_be_bytes());
            }
        } else {
            let code = code as u16;
            for v in [4, 32, 0, 4, 4, 1, 0, code, 0xffff, 0, code, 0xffff,
                      glyph.wrapping_sub(code), 1, 0, 0] {
                word(v);
            }
        }
        face.data = FontData::Owned(bytes);
        face
    }

    #[test]
    fn probes_private_characters_in_both_cmap_formats() {
        for cp in [0xe813, 0xf0123] {
            let face = remap(cp);
            assert_eq!(face.char_to_glyph('A' as u32), 0);
            assert_eq!(face.probe_char(), char::from_u32(cp));
        }
    }

    #[test]
    fn skips_surrogates_whitespace_and_incomplete_ranges() {
        assert_eq!(remap(0xd809).probe_char(), None);
        assert_eq!(remap(32).probe_char(), None);
        for cp in [0xe813, 0xf0123] {
            let mut face = remap(cp);
            if let FontData::Owned(bytes) = &mut face.data {
                bytes.pop();
            }
            assert_eq!(face.probe_char(), None);
        }
    }
}
