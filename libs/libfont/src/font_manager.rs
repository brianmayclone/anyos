//! Font manager — loads TTF fonts from disk, caches rasterized glyphs,
//! and provides text rendering into user-provided ARGB pixel buffers.
//!
//! Opaque targets use division-free source-over, with an alpha-aware
//! fallback for transparent layers. Filtered LCD coverage is cached.

use crate::emoji::{is_emoji_by_default, may_have_emoji};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, Ordering};
use alloc::vec::Vec;
use crate::ttf::TtfFont;
use crate::grid_fit::{FaceHeights, VerticalFit};
use crate::kerning::Kerning;
use crate::ligatures::Ligatures;
use crate::ttf_rasterizer::{self, Placement};
use crate::png_decode;
use crate::syscall;

/// FontManager pointer — lives in per-process .bss (zero-initialized per process).
/// Each process gets its own copy via DLIB v3 per-process .bss support.
static mut FONT_MGR_PTR: *mut FontManager = core::ptr::null_mut();

/// Size-adaptive gamma correction LUTs for font coverage — make text appear
/// thicker and more readable on dark backgrounds (like macOS/Windows).
/// Three LUTs computed once during init():
///  - GAMMA_LUT_S: strong boost for small text (≤14px)
///  - GAMMA_LUT_M: moderate boost for medium text (15-24px)
///  - >24px uses raw coverage (no LUT needed)
static mut GAMMA_LUT_S: [u8; 256] = [0u8; 256];
static mut GAMMA_LUT_M: [u8; 256] = [0u8; 256];

/// Address of the `font_smoothing` field in the uisys DLL export struct.
/// 0 = no smoothing, 1 = greyscale AA, 2 = subpixel LCD.
#[cfg(not(feature = "host"))]
const FONT_SMOOTHING_ADDR: *const u32 = 0x0400_0010 as *const u32;

/// Read the font smoothing mode from the shared uisys DLL page.
#[cfg(not(feature = "host"))]
#[inline(always)]
fn read_font_smoothing() -> u32 {
    unsafe { core::ptr::read_volatile(FONT_SMOOTHING_ADDR) }
}

/// On host: always return greyscale AA mode.
#[cfg(feature = "host")]
#[inline(always)]
fn read_font_smoothing() -> u32 {
    1 // greyscale AA
}

/// Maximum number of cached glyphs before LRU eviction.
/// Browser pages mix many webfont weights, sizes, and UI text runs. Keep a
/// larger working set hot so scrolling does not constantly re-rasterize glyphs.
const MAX_CACHE_SIZE: usize = 16384;

/// Hash table size for glyph cache lookup (must be power of 2).
const GLYPH_HASH_SIZE: usize = 16384;
const GLYPH_HASH_EMPTY: u16 = 0xFFFF;

/// System font IDs (must match kernel convention).
pub const SYSTEM_FONT_ID: u16 = 0;
pub const SYSTEM_FONT_BOLD: u16 = 1;
pub const SYSTEM_FONT_THIN: u16 = 2;
pub const SYSTEM_FONT_ITALIC: u16 = 3;
pub const SYSTEM_FONT_MONO: u16 = 4;
/// System emoji font (NotoColorEmoji), loaded as font ID 5.
pub const SYSTEM_FONT_EMOJI: u16 = 5;
/// Symbols, phonetic letters and further scripts that the others lack.
pub const SYSTEM_FONT_SYMBOLS: u16 = 6;
/// Han characters, kana and East Asian punctuation. The serif face keeps ID 7.
const SYSTEM_FONT_CJK: u16 = 8;
/// Where characters without a glyph are looked up, in this order.
const TEXT_FALLBACKS: [u16; 3] = [SYSTEM_FONT_ID, SYSTEM_FONT_SYMBOLS, SYSTEM_FONT_MONO];

/// Fast exact division by 255 (same as compositor's div255).
#[inline(always)]
fn div255(x: u32) -> u32 {
    (x + 1 + (x >> 8)) >> 8
}

/// A font slot: either a path waiting to be loaded, or an already-loaded font.
enum FontSlot {
    /// Not yet loaded — will be loaded from disk on first access.
    Pending { path: &'static [u8] },
    /// Loaded and ready to use.
    Loaded(LoadedFont),
    /// Failed to load (don't retry).
    Failed,
}

struct LoadedFont {
    ttf: TtfFont,
    /// char→glyph cache for ASCII codepoints (avoids cmap4 binary search).
    /// 0xFFFF = not cached yet.
    ascii_glyph_cache: [u16; 128],
    /// Cells of fixed-pitch fonts stay whole pixels wide, so that columns
    /// of consoles and editors line up.
    fixed_pitch: bool,
    heights: Option<FaceHeights>,
    kerning: Option<Kerning>,
    /// Icon fonts have them, and often one width for all glyphs.
    ligatures: Option<Ligatures>,
}

/// Stands for the letters of a ligature where their kerning is looked up.
const LIGATURE: char = '\0';
/// Fixed point of pen positions and advances.
const PEN_ONE: i32 = 256;
/// Larger glyphs start at whole pixels. Their spacing hides the rounding.
const MAX_PHASED_SIZE: u16 = 40;

#[inline]
fn scale_units(units: i64, scale: i64) -> i32 { ((units * scale + 0x8000) >> 16) as i32 }

fn round_pen(pen: i32) -> i32 { (pen + PEN_ONE / 2) >> 8 }

impl LoadedFont {
    fn new(ttf: TtfFont) -> Self {
        let fixed_pitch = ttf.is_fixed_pitch();
        LoadedFont {
            fixed_pitch,
            heights: FaceHeights::measure(&ttf),
            kerning: if fixed_pitch { None } else { Kerning::parse(&ttf.data) },
            ligatures: Ligatures::parse(&ttf.data),
            ttf,
            ascii_glyph_cache: [0xFFFF; 128],
        }
    }

    /// Factor from font units to 1/256 pixel with 16 fractional bits. Text
    /// layout applies it to every glyph, so it replaces two divisions there.
    fn pen_scale(&self, size: u16) -> i64 {
        ((sixty_fourths(size) as i64 * (PEN_ONE / 64) as i64) << 16) / self.ttf.units_per_em.max(1) as i64
    }

    /// Advance in 1/256 pixel. `scale` belongs to `size`.
    #[inline]
    fn advance(&self, glyph: u16, size: u16, scale: i64) -> i32 {
        let advance = scale_units(self.ttf.advance_width(glyph) as i64, scale);
        if self.fixed_pitch && size & EXACT_SIZE == 0 || !self.ttf.has_outlines { round_pen(advance) * PEN_ONE } else { advance }
    }

    /// Distance change between two neighbours in 1/256 pixel.
    #[inline]
    fn kern(&mut self, left: (char, u16), right: (char, u16), scale: i64) -> i32 {
        match &mut self.kerning {
            Some(kerning) => scale_units(kerning.pair(&self.ttf.data, left, right) as i64, scale),
            None => 0,
        }
    }

    /// A glyph for this letter together with some of those that follow, which
    /// are taken from `rest`.
    #[inline]
    fn ligature(&self, first: u16, rest: &mut (impl Iterator<Item = (char, bool)> + Clone)) -> Option<u16> {
        let ligatures = self.ligatures.as_ref()?;
        let mut ahead = rest.clone();
        let (glyph, letters) = ligatures.find(&self.ttf.data, first, || {
            ahead.next().filter(|&(ch, emoji)| !emoji && ch != '\n' && ch != '\t').map(|(ch, _)| self.ttf.char_to_glyph(ch as u32))
        })?;
        rest.nth(letters - 1);
        Some(glyph)
    }

    /// Get glyph ID for a codepoint, using ASCII cache for common characters.
    fn char_to_glyph_cached(&mut self, codepoint: u32) -> u16 {
        if codepoint < 128 {
            let cached = self.ascii_glyph_cache[codepoint as usize];
            if cached != 0xFFFF {
                return cached;
            }
            let gid = self.ttf.char_to_glyph(codepoint);
            self.ascii_glyph_cache[codepoint as usize] = gid;
            gid
        } else {
            self.ttf.char_to_glyph(codepoint)
        }
    }
}

struct CachedGlyph {
    font_id: u16,
    glyph_id: u16,
    size: u16,
    subpixel: bool,
    /// Horizontal start in quarter pixels.
    phase: u8,
    /// True if `coverage` contains RGBA data (4 bytes per pixel) instead of greyscale.
    is_color: bool,
    width: u32,
    height: u32,
    x_offset: i32,
    y_offset: i32,
    /// In 1/256 pixel.
    advance: i32,
    coverage: Vec<u8>,
    use_count: u32,
}

pub struct FontManager {
    fonts: Vec<FontSlot>,
    cache: Vec<CachedGlyph>,
    /// Direct-mapped hash table for O(1) glyph cache lookup.
    /// Value = index into `cache` Vec, GLYPH_HASH_EMPTY = empty slot.
    glyph_hash: [u16; GLYPH_HASH_SIZE],
    access_counter: u32,
    smoothing_override: Option<u32>,
    /// Fonts and those that complete them, see `font_join`.
    joined: Vec<(u16, u16)>,
}

/// Compute hash table index from glyph cache key.
#[inline]
fn glyph_hash_index(font_id: u16, glyph_id: u16, size: u16, subpixel: bool, phase: u8) -> usize {
    let k = (font_id as u32) << 16 | (glyph_id as u32);
    let h = k.wrapping_mul(2654435761) ^ ((size as u32) << 3 | (phase as u32) << 1 | subpixel as u32);
    (h as usize) & (GLYPH_HASH_SIZE - 1)
}

impl FontManager {
    fn new() -> Self {
        FontManager {
            fonts: Vec::new(),
            cache: Vec::new(),
            glyph_hash: [GLYPH_HASH_EMPTY; GLYPH_HASH_SIZE],
            access_counter: 0,
            smoothing_override: None,
            joined: Vec::new(),
        }
    }

    /// Register a font path for lazy loading. Returns the assigned font ID.
    fn register_lazy(&mut self, path: &'static [u8]) -> u16 {
        let id = self.fonts.len() as u16;
        self.fonts.push(FontSlot::Pending { path });
        id
    }

    fn add_font(&mut self, ttf: TtfFont) -> u16 {
        let font = LoadedFont::new(ttf);
        // Even a missing optional system face keeps its fallback ID.
        for (i, slot) in self.fonts.iter_mut().enumerate().skip(SYSTEM_FONTS) {
            if matches!(slot, FontSlot::Failed) {
                *slot = FontSlot::Loaded(font);
                return i as u16;
            }
        }
        let id = self.fonts.len() as u16;
        self.fonts.push(FontSlot::Loaded(font));
        id
    }

    /// Ensure a font slot is loaded. If Pending, load via fontd or disk fallback.
    fn ensure_loaded(&mut self, font_id: u16) {
        let slot = match self.fonts.get_mut(font_id as usize) {
            Some(s) => s,
            None => return,
        };
        if let FontSlot::Pending { path } = slot {
            let p = *path;
            // Extract just the filename from the full path for fontd
            let filename = extract_filename(p);

            // Try fontd first
            #[cfg(not(feature = "host"))]
            {
                if let Some(data) = crate::fontd_client::request_font(filename) {
                    if let Some(ttf) = TtfFont::parse_static(data) {
                        *slot = FontSlot::Loaded(LoadedFont::new(ttf));
                        return;
                    }
                }
            }

            // Disk fallback
            let path_str = core::str::from_utf8(p).unwrap_or("?");
            syscall::log(b"[libfont] lazy-load (disk): ");
            syscall::log(path_str.as_bytes());
            if let Some(data) = syscall::read_file(p) {
                let size_kb = data.len() / 1024;
                if let Some(ttf) = TtfFont::parse(data) {
                    *slot = FontSlot::Loaded(LoadedFont::new(ttf));
                    let mut num_buf = [0u8; 16];
                    let num_str = format_u32(size_kb as u32, &mut num_buf);
                    syscall::log(b" (");
                    syscall::log(num_str.as_bytes());
                    syscall::log(b" KB) OK\n");
                    return;
                }
                syscall::log_str(" PARSE FAILED");
            } else {
                syscall::log_str(" NOT FOUND");
            }
            *slot = FontSlot::Failed;
        }
    }

    fn get_font(&mut self, font_id: u16) -> Option<&TtfFont> {
        self.ensure_loaded(font_id);
        match self.fonts.get(font_id as usize) {
            Some(FontSlot::Loaded(f)) => Some(&f.ttf),
            _ => None,
        }
    }

    fn get_font_mut(&mut self, font_id: u16) -> Option<&mut LoadedFont> {
        self.ensure_loaded(font_id);
        match self.fonts.get_mut(font_id as usize) {
            Some(FontSlot::Loaded(f)) => Some(f),
            _ => None,
        }
    }

    // Keep measurement and painting on the same face and outline.
    fn missing_glyph(&mut self, primary: u16, ch: char) -> (u16, u16) {
        // The other files of the same typeface come first.
        for at in 0..self.joined.len() {
            let (font, other) = self.joined[at];
            if font != primary { continue; }
            if let Some(gid) = self.get_font_mut(other).map(|font| font.char_to_glyph_cached(ch as u32)).filter(|&gid| gid != 0) {
                return (gid, other);
            }
        }
        // Try the CJK outlines only when needed. A missing Latin symbol or
        // an Arabic letter should not cause a 4 MB font to be loaded.
        if primary != SYSTEM_FONT_CJK && crate::cjk::may_cover(ch) {
            if let Some(font) = self.get_font_mut(SYSTEM_FONT_CJK) {
                let gid = font.char_to_glyph_cached(ch as u32);
                if gid != 0 { return (gid, SYSTEM_FONT_CJK); }
            }
        }
        // Symbols such as arrows and hearts are text unless asked otherwise.
        if !is_emoji_by_default(ch) {
            for id in TEXT_FALLBACKS {
                if id == primary { continue; }
                if let Some(font) = self.get_font_mut(id) {
                    let gid = font.char_to_glyph_cached(ch as u32);
                    if gid != 0 { return (gid, id); }
                }
            }
        }
        if primary != SYSTEM_FONT_EMOJI && may_have_emoji(ch) {
            if let Some(font) = self.get_font_mut(SYSTEM_FONT_EMOJI) {
                let gid = font.char_to_glyph_cached(ch as u32);
                if gid != 0 { return (gid, SYSTEM_FONT_EMOJI); }
            }
        }
        for id in TEXT_FALLBACKS {
            if id == primary { continue; }
            if let Some(font) = self.get_font_mut(id) {
                let gid = font.char_to_glyph_cached(ch as u32);
                if gid != 0 { return (gid, id); }
            }
        }
        // Better a character of the same shape than an empty box.
        crate::lookalike::of(ch).map_or((0, primary), |twin| self.resolve(primary, twin, false))
    }

    /// Glyph and face that show a character. Measuring and drawing share it.
    fn resolve(&mut self, primary: u16, ch: char, emoji: bool) -> (u16, u16) {
        if emoji && may_have_emoji(ch) {
            if let Some(font) = self.get_font_mut(SYSTEM_FONT_EMOJI) {
                let gid = font.char_to_glyph_cached(ch as u32);
                if gid != 0 { return (gid, SYSTEM_FONT_EMOJI); }
            }
        }
        match self.get_font_mut(primary).map(|f| f.char_to_glyph_cached(ch as u32)) {
            Some(gid) if gid != 0 => (gid, primary),
            _ => self.missing_glyph(primary, ch),
        }
    }

    /// Kerning before a glyph. Only neighbours of one face have any.
    fn kern(&mut self, last: Option<(char, u16, u16)>, ch: char, gid: u16, face: u16, size: u16) -> i32 {
        match last {
            Some((left, left_gid, left_face)) if left_face == face => self.get_font_mut(face)
                .map_or(0, |f| f.kern((left, left_gid), (ch, gid), f.pen_scale(size))),
            _ => 0,
        }
    }

    /// Four spaces.
    fn tab_advance(&mut self, face: u16, size: u16) -> i32 {
        self.get_font_mut(face).map_or(0, |f| {
            let gid = f.char_to_glyph_cached(' ' as u32);
            f.advance(gid, size, f.pen_scale(size)) * 4
        })
    }

    fn get_font_or_fallback(&mut self, font_id: u16) -> Option<&TtfFont> {
        self.ensure_loaded(font_id);
        if matches!(self.fonts.get(font_id as usize), Some(FontSlot::Loaded(_))) {
            return match &self.fonts[font_id as usize] {
                FontSlot::Loaded(f) => Some(&f.ttf),
                _ => None,
            };
        }
        if font_id != SYSTEM_FONT_ID {
            self.ensure_loaded(SYSTEM_FONT_ID);
            match self.fonts.get(SYSTEM_FONT_ID as usize) {
                Some(FontSlot::Loaded(f)) => Some(&f.ttf),
                _ => None,
            }
        } else {
            None
        }
    }

    /// Another weight of a variable font, as a font of its own.
    fn add_cut(&mut self, font_id: u16, weight: u16, width: u16) -> Option<u16> {
        let cut = self.get_font_mut(font_id)?.ttf.with_cut(weight, width)?;
        Some(self.add_font(cut))
    }

    /// Remove a font and the weights that came from its file.
    fn remove_file(&mut self, font_id: u16) {
        let Some(FontSlot::Loaded(font)) = self.fonts.get(font_id as usize) else { return self.remove_font(font_id) };
        let ids: Vec<u16> = self.fonts.iter().enumerate()
            .filter(|(id, slot)| *id == font_id as usize || matches!(slot, FontSlot::Loaded(other) if other.ttf.shares_file(&font.ttf)))
            .map(|(id, _)| id as u16).collect();
        ids.into_iter().for_each(|id| self.remove_font(id));
    }

    fn remove_font(&mut self, font_id: u16) {
        self.joined.retain(|&(font, other)| font != font_id && other != font_id);
        if let Some(slot) = self.fonts.get_mut(font_id as usize) {
            *slot = FontSlot::Failed;
        }
        // Invalidate all hash entries for this font, then remove from cache
        for i in (0..self.cache.len()).rev() {
            if self.cache[i].font_id == font_id {
                self.invalidate_hash_entry(i);
                self.cache.swap_remove(i);
                // Update hash entry for the element that was swapped in
                if i < self.cache.len() {
                    self.update_hash_entry(i);
                }
            }
        }
    }

    /// O(1) glyph cache lookup using hash table with linear-search fallback.
    fn find_cached(&mut self, font_id: u16, glyph_id: u16, size: u16, subpixel: bool, phase: u8) -> Option<usize> {
        let hash = glyph_hash_index(font_id, glyph_id, size, subpixel, phase);
        let slot = self.glyph_hash[hash];

        // Fast path: direct hash hit
        if slot != GLYPH_HASH_EMPTY {
            let idx = slot as usize;
            if idx < self.cache.len() {
                let g = &self.cache[idx];
                if g.font_id == font_id && g.glyph_id == glyph_id && g.size == size && g.subpixel == subpixel && g.phase == phase {
                    self.access_counter += 1;
                    self.cache[idx].use_count = self.access_counter;
                    return Some(idx);
                }
            }
        }

        // Slow fallback: linear search (hash collision)
        for i in 0..self.cache.len() {
            let g = &self.cache[i];
            if g.font_id == font_id && g.glyph_id == glyph_id && g.size == size && g.subpixel == subpixel && g.phase == phase {
                self.access_counter += 1;
                self.cache[i].use_count = self.access_counter;
                // Update hash table for next time
                self.glyph_hash[hash] = i as u16;
                return Some(i);
            }
        }
        None
    }

    /// Invalidate the hash entry pointing to cache index `idx`.
    fn invalidate_hash_entry(&mut self, idx: usize) {
        let g = &self.cache[idx];
        let hash = glyph_hash_index(g.font_id, g.glyph_id, g.size, g.subpixel, g.phase);
        if self.glyph_hash[hash] == idx as u16 {
            self.glyph_hash[hash] = GLYPH_HASH_EMPTY;
        }
    }

    /// Update the hash entry for cache index `idx` (after swap_remove moved an element).
    fn update_hash_entry(&mut self, idx: usize) {
        let g = &self.cache[idx];
        let hash = glyph_hash_index(g.font_id, g.glyph_id, g.size, g.subpixel, g.phase);
        // Only update if this slot was pointing to the old (now moved) index,
        // or if it's empty (safe to claim).
        let old_slot = self.glyph_hash[hash];
        if old_slot == GLYPH_HASH_EMPTY || old_slot as usize >= self.cache.len() {
            self.glyph_hash[hash] = idx as u16;
        }
    }

    fn evict_if_needed(&mut self) {
        if self.cache.len() < MAX_CACHE_SIZE {
            return;
        }
        let mut min_use = u32::MAX;
        let mut min_idx = 0;
        for (i, g) in self.cache.iter().enumerate() {
            if g.use_count < min_use {
                min_use = g.use_count;
                min_idx = i;
            }
        }
        // Invalidate hash entry for the evicted glyph
        self.invalidate_hash_entry(min_idx);
        self.cache.swap_remove(min_idx);
        // Update hash entry for the element that was swapped into min_idx
        if min_idx < self.cache.len() {
            self.update_hash_entry(min_idx);
        }
    }

    fn cache_glyph(
        &mut self, font_id: u16, glyph_id: u16, size: u16, subpixel: bool, phase: u8,
        bitmap: ttf_rasterizer::GlyphBitmap, advance: i32,
    ) -> usize {
        self.evict_if_needed();
        self.access_counter += 1;
        let idx = self.cache.len();
        self.cache.push(CachedGlyph {
            font_id, glyph_id, size, subpixel, phase,
            is_color: false,
            width: bitmap.width, height: bitmap.height,
            x_offset: bitmap.x_offset, y_offset: bitmap.y_offset,
            advance,
            coverage: bitmap.coverage,
            use_count: self.access_counter,
        });
        // Store in hash table
        let hash = glyph_hash_index(font_id, glyph_id, size, subpixel, phase);
        self.glyph_hash[hash] = idx as u16;
        idx
    }

    fn cache_color_glyph(
        &mut self, font_id: u16, glyph_id: u16, size: u16, subpixel: bool, phase: u8,
        width: u32, height: u32, x_offset: i32, y_offset: i32, advance: i32,
        rgba_data: Vec<u8>,
    ) -> usize {
        self.evict_if_needed();
        self.access_counter += 1;
        let idx = self.cache.len();
        self.cache.push(CachedGlyph {
            font_id, glyph_id, size, subpixel, phase,
            is_color: true,
            width, height, x_offset, y_offset, advance,
            coverage: rgba_data,
            use_count: self.access_counter,
        });
        let hash = glyph_hash_index(font_id, glyph_id, size, subpixel, phase);
        self.glyph_hash[hash] = idx as u16;
        idx
    }

    fn rasterize_and_cache(
        &mut self, font_id: u16, glyph_id: u16, size: u16, subpixel: bool, phase: u8,
    ) -> Option<usize> {
        let font = self.get_font_mut(font_id)?;
        let advance = font.advance(glyph_id, size, font.pen_scale(size));
        let ttf = &font.ttf;
        let units_per_em = ttf.units_per_em.max(1);

        // Try outline rasterization first
        if ttf.has_outlines {
            if let Some(outline) = ttf.glyph_outline(glyph_id) {
                let fit = font.heights.as_ref()
                    .and_then(|h| VerticalFit::new(h, &outline, sixty_fourths(size), units_per_em));
                let at = Placement { shift: phase as i32 * PEN_ONE / 4, fit: fit.as_ref() };
                let mut bitmap = if subpixel {
                    ttf_rasterizer::rasterize_subpixel(&outline, sixty_fourths(size), units_per_em, at)?
                } else {
                    ttf_rasterizer::rasterize(&outline, sixty_fourths(size), units_per_em, at)?
                };
                if subpixel {
                    filter_lcd(&mut bitmap.coverage, bitmap.width as usize);
                    // Reduce chromatic contrast on hard edges while retaining
                    // the luminance of the three filtered samples.
                    let lut = gamma_lut_for_size(size);
                    for rgb in bitmap.coverage.chunks_exact_mut(3) {
                        if let Some(t) = lut {
                            for v in rgb.iter_mut() { *v = t[*v as usize]; }
                        }
                        let sum = rgb[0] as u16 + rgb[1] as u16 + rgb[2] as u16;
                        for v in rgb.iter_mut() {
                            *v = ((3 * *v as u16 + sum + 3) / 6) as u8;
                        }
                    }
                }
                return Some(self.cache_glyph(font_id, glyph_id, size, subpixel, phase, bitmap, advance));
            }
        }

        // Try bitmap glyph (CBDT/CBLC) — e.g. NotoColorEmoji
        if ttf.has_bitmaps {
            if let Some(bmp) = ttf.get_bitmap_glyph(glyph_id) {
                if let Some(png) = png_decode::decode_png(bmp.png_data) {
                    let scale_num = whole_size(size);
                    let scale_den = bmp.strike_ppem as u32;
                    if scale_den == 0 { return None; }
                    let scaled_w = ((png.width * scale_num) + scale_den / 2) / scale_den;
                    let scaled_h = ((png.height * scale_num) + scale_den / 2) / scale_den;
                    if scaled_w == 0 || scaled_h == 0 { return None; }

                    let rgba = if scaled_w == png.width && scaled_h == png.height {
                        png.data
                    } else {
                        png_decode::scale_rgba(&png.data, png.width, png.height, scaled_w, scaled_h)
                    };

                    let x_offset = (bmp.bearing_x as i32 * scale_num as i32) / scale_den as i32;
                    let y_offset = (bmp.bearing_y as i32 * scale_num as i32) / scale_den as i32;

                    return Some(self.cache_color_glyph(
                        font_id, glyph_id, size, subpixel, phase,
                        scaled_w, scaled_h, x_offset, y_offset, advance, rgba,
                    ));
                }
            }
        }

        None
    }
}

/// Marks a size in 1/64 of a pixel. Letters of fixed-pitch fonts then keep the
/// width of their design; with whole sizes they fill cells of whole pixels.
const EXACT_SIZE: u16 = 0x8000;

fn sixty_fourths(size: u16) -> u32 {
    if size & EXACT_SIZE != 0 { (size & !EXACT_SIZE) as u32 } else { size as u32 * 64 }
}

/// The nearest whole pixel.
fn whole_size(size: u16) -> u32 {
    (sixty_fourths(size) + 32) / 64
}

/// A height in font units, rounded to pixels.
fn scale_height(units: u32, size: u16, units_per_em: u32) -> u32 {
    let em = units_per_em * 64;
    ((units as u64 * sixty_fourths(size) as u64 + em as u64 / 2) / em as u64) as u32
}

fn line_height_internal(ttf: &TtfFont, size: u16) -> u32 {
    let upm = (ttf.units_per_em as u32).max(1);
    let ascent = ttf.ascent.unsigned_abs() as u32;
    let descent = ttf.descent.unsigned_abs() as u32;
    let line_gap = ttf.line_gap.max(0) as u32;
    // Round like the baseline in the drawing path. Truncating the sum would
    // cut the last row of descenders.
    let px = |units: u32| scale_height(units, size, upm);
    px(ascent) + px(descent) + px(line_gap)
}

// ─── Gamma correction ────────────────────────────────────────────────────

/// Integer square root via Newton's method (for gamma LUT computation).
fn isqrt_u32(n: u32) -> u32 {
    if n == 0 { return 0; }
    let mut x = 1u32 << ((32 - n.leading_zeros() + 1) / 2);
    loop {
        let nx = (x + n / x) / 2;
        if nx >= x { return x; }
        x = nx;
    }
}

/// Build size-adaptive gamma LUTs. Called once from init().
///  - Strong (≤14px): (input + isqrt(input*255)) / 2 — ~50% boost on thin strokes
///  - Moderate (15-24px): (2*input + isqrt(input*255)) / 3 — ~33% boost
fn init_gamma_lut() {
    unsafe {
        GAMMA_LUT_S[0] = 0;
        GAMMA_LUT_M[0] = 0;
        for i in 1..256u32 {
            let sq = isqrt_u32(i * 255);
            GAMMA_LUT_S[i as usize] = ((i + sq + 1) / 2).min(255) as u8;
            GAMMA_LUT_M[i as usize] = ((i * 2 + sq + 1) / 3).min(255) as u8;
        }
    }
}

/// Select the appropriate gamma LUT for a given glyph size.
/// Returns a pointer to the 256-byte LUT, or None for large text (no correction).
#[inline(always)]
fn gamma_lut_for_size(size: u16) -> Option<&'static [u8; 256]> {
    let size = whole_size(size);
    if size <= 14 {
        Some(unsafe { &GAMMA_LUT_S })
    } else if size <= 24 {
        Some(unsafe { &GAMMA_LUT_M })
    } else {
        None
    }
}

// ─── State access ────────────────────────────────────────────────────────

// A process can measure text in several layout workers while another
// thread rasterizes the same face. Even measurements mutate the glyph cache.
// Keep the manager borrow tied to the guard, including lazy fontd requests.
static MANAGER_BUSY: AtomicBool = AtomicBool::new(false);

struct ManagerLock;

impl ManagerLock {
    fn acquire() -> Self {
        while MANAGER_BUSY.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            for _ in 0..32 {
                if !MANAGER_BUSY.load(Ordering::Relaxed) {
                    break;
                }
                core::hint::spin_loop();
            }
            if MANAGER_BUSY.load(Ordering::Relaxed) {
                #[cfg(feature = "host")]
                std::thread::yield_now();
                #[cfg(not(feature = "host"))]
                libsyscall::yield_cpu();
            }
        }
        Self
    }

    fn manager(&mut self) -> &mut FontManager {
        // SAFETY: only the guard may read or publish the pointer. Neither the
        // manager nor references into its caches escape the guard's lifetime.
        unsafe {
            if FONT_MGR_PTR.is_null() {
                FONT_MGR_PTR = Box::into_raw(create_manager());
            }
            &mut *FONT_MGR_PTR
        }
    }
}

impl Drop for ManagerLock {
    fn drop(&mut self) {
        MANAGER_BUSY.store(false, Ordering::Release);
    }
}

// ─── Public API (called from extern "C" exports) ────────────────────────

pub const SYSTEM_FONTS: usize = 9;

/// System font filenames, indexed by font ID.
const FONT_FILENAMES: [&[u8]; SYSTEM_FONTS] = [
    b"inter-regular.ttf",           // ID 0 — primary UI font
    b"inter-bold.ttf",      // ID 1
    b"inter-light.ttf",      // ID 2
    b"inter-italic.ttf",    // ID 3
    b"jetbrains-mono.ttf",     // ID 4 — monospace
    b"NotoColorEmoji.ttf",  // ID 5 — emoji
    b"dejavu-sans.ttf",     // ID 6 — symbols and further scripts
    b"eb-garamond.ttf",     // ID 7 — serif for books, lazy
    b"DroidSansFallbackFull.ttf", // ID 8 — CJK, lazy
];

/// Initialize the font manager.
///
/// Fonts are loaded from fontd (shared memory, zero-copy) if available.
/// Falls back to direct disk loading if fontd is not running.
///
/// The primary UI font (Inter, ID 0) and monospace font (JetBrains Mono, ID 4)
/// are loaded immediately. All others are lazy (loaded on first use).
pub fn init() {
    ManagerLock::acquire().manager();
}

fn create_manager() -> Box<FontManager> {
    let mut mgr = Box::new(FontManager::new());

    // Register all system fonts. IDs 0 and 4 are loaded immediately,
    // the rest are lazy (loaded on first access).
    for (id, filename) in FONT_FILENAMES.iter().enumerate() {
        let eager = id == 0 || id == 4; // interface + mono
        if eager {
            load_font_slot(&mut mgr, filename);
        } else {
            mgr.fonts.push(FontSlot::Pending { path: crate::font_paths_by_id(id) });
        }
    }

    init_gamma_lut();
    mgr
}

/// Load a font by filename — tries fontd first, falls back to disk.
fn load_font_slot(mgr: &mut FontManager, filename: &[u8]) {
    let fname_str = core::str::from_utf8(filename).unwrap_or("?");

    // Try fontd (SHM, shared across processes)
    #[cfg(not(feature = "host"))]
    {
        if let Some(data) = crate::fontd_client::request_font(filename) {
            if let Some(ttf) = TtfFont::parse_static(data) {
                mgr.fonts.push(FontSlot::Loaded(LoadedFont::new(ttf)));
                return;
            }
            syscall::log(b"[libfont] parse failed for fontd data: ");
            syscall::log_str(fname_str);
        }
    }

    // Fallback: load from disk directly
    let path = alloc::format!("/System/fonts/{}", fname_str);
    syscall::log(b"[libfont] disk fallback: ");
    syscall::log(path.as_bytes());
    if let Some(data) = syscall::read_file(path.as_bytes()) {
        let size_kb = data.len() / 1024;
        if let Some(ttf) = TtfFont::parse(data) {
            mgr.fonts.push(FontSlot::Loaded(LoadedFont::new(ttf)));
            let mut num_buf = [0u8; 16];
            let num_str = format_u32(size_kb as u32, &mut num_buf);
            syscall::log(b" (");
            syscall::log(num_str.as_bytes());
            syscall::log(b" KB) OK\n");
            return;
        }
        syscall::log_str(" PARSE FAILED");
    } else {
        syscall::log_str(" NOT FOUND");
    }
    mgr.fonts.push(FontSlot::Failed);
}

/// Extract filename from a path like b"/System/fonts/inter-regular.ttf" → b"inter-regular.ttf".
fn extract_filename(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|&b| b == b'/') {
        Some(pos) => &path[pos + 1..],
        None => path,
    }
}

/// Simple u32-to-string for debug output (no alloc needed).
pub fn format_u32(mut val: u32, buf: &mut [u8; 16]) -> &str {
    if val == 0 {
        buf[0] = b'0';
        return core::str::from_utf8(&buf[..1]).unwrap();
    }
    let mut pos = 16;
    while val > 0 && pos > 0 {
        pos -= 1;
        buf[pos] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    core::str::from_utf8(&buf[pos..]).unwrap()
}

/// Load a custom TTF font from disk. Returns font_id or u32::MAX.
pub fn load_font(path: &[u8]) -> u32 {
    let data = match syscall::read_file(path) {
        Some(d) => d,
        None => return u32::MAX,
    };
    match TtfFont::parse(data) {
        Some(ttf) => ManagerLock::acquire().manager().add_font(ttf) as u32,
        None => u32::MAX,
    }
}

/// Load a font from raw data in memory.
///
/// Supports raw TrueType data plus WOFF/WOFF2 containers.
///
/// Fonts without usable outlines fail closed. Callers should
/// keep their CSS/system fallback family when this returns u32::MAX.
/// Returns font_id or u32::MAX on failure.
pub fn load_font_data(data: alloc::vec::Vec<u8>) -> u32 {

    // Detect format by magic bytes
    let ttf_data = if data.len() >= 4 && &data[..4] == b"wOF2" {
        match crate::woff2::convert_to_ttf(&data) {
            Some(converted) => converted,
            None => return u32::MAX,
        }
    } else if data.len() >= 4 && &data[..4] == b"wOFF" {
        match crate::woff::convert_to_sfnt(&data) {
            Some(converted) => converted,
            None => return u32::MAX,
        }
    } else {
        data
    };

    match TtfFont::parse(ttf_data) {
        Some(ttf) => ManagerLock::acquire().manager().add_font(ttf) as u32,
        None => u32::MAX,
    }
}

/// Unload a font by ID. Cannot unload system font (ID 0).
pub fn unload_font(font_id: u16) {
    if font_id == SYSTEM_FONT_ID {
        return;
    }
    ManagerLock::acquire().manager().remove_file(font_id);
}

/// See `font_weight`.
pub fn cut(font_id: u16, weight: u16, width: u16) -> Option<u16> {
    ManagerLock::acquire().manager().add_cut(font_id, weight, width)
}

/// See `font_join`.
pub fn join(font_id: u16, other: u16) -> bool {
    let mut guard = ManagerLock::acquire();
    let manager = guard.manager();
    let known = font_id != other && manager.get_font(font_id).is_some() && manager.get_font(other).is_some();
    if known && !manager.joined.contains(&(font_id, other)) {
        manager.joined.push((font_id, other));
    }
    known
}

/// Set subpixel (LCD) rendering mode.
pub fn set_subpixel(enabled: bool) {
    ManagerLock::acquire().manager().smoothing_override = Some(if enabled { 2 } else { 1 });
}

/// Do not substitute system fonts when testing a downloaded face.
pub fn probe_char(font_id: u16) -> Option<char> {
    let mut guard = ManagerLock::acquire();
    guard.manager().get_font(font_id)?.probe_char()
}

/// See `font_glyph_outline`.
pub fn outline(font_id: u16, letter: u32) -> Option<alloc::vec::Vec<i16>> {
    let mut guard = ManagerLock::acquire();
    let ttf = guard.manager().get_font(font_id)?;
    let glyph = ttf.char_to_glyph(letter);
    if glyph == 0 {
        return None;
    }
    let mut all = alloc::vec![i16::try_from(ttf.units_per_em).ok()?.max(1), i16::try_from(ttf.advance_width(glyph)).ok()?];
    // A blank has no outline.
    if let Some(outline) = ttf.glyph_outline(glyph) {
        for (i, p) in outline.points.iter().enumerate() {
            let last = outline.contour_ends.iter().any(|end| *end as usize == i);
            all.extend([p.x, p.y, p.on_curve as i16 | (last as i16) << 1]);
        }
    }
    Some(all)
}

/// Get line height for a font at a given size.
pub fn line_height(font_id: u16, size: u16) -> u32 {
    let mut guard = ManagerLock::acquire();
    let mgr = guard.manager();
    if let Some(ttf) = mgr.get_font_or_fallback(font_id) {
        return line_height_internal(ttf, size);
    }
    whole_size(size)
}

/// Distance from the draw origin to the baseline, as drawing uses it.
pub fn ascent(font_id: u16, size: u16) -> u32 {
    let mut guard = ManagerLock::acquire();
    let Some(ttf) = guard.manager().get_font_or_fallback(font_id) else { return whole_size(size) };
    let upm = (ttf.units_per_em as u32).max(1);
    scale_height(ttf.ascent.unsigned_abs() as u32, size, upm)
}

/// Twice the distance from the draw origin to the centre of a capital.
/// Use a stable reference so editing, accents and descenders never shift the baseline.
pub fn caption_center(font_id: u16, size: u16) -> i32 {
    let mut guard = ManagerLock::acquire();
    let mgr = guard.manager();
    let id = if mgr.get_font(font_id).is_some() { font_id } else { SYSTEM_FONT_ID };
    let Some(ttf) = mgr.get_font(id) else { return whole_size(size) as i32 };
    let fallback = line_height_internal(ttf, size) as i32;
    let upm = (ttf.units_per_em as u32).max(1);
    let ascent = (scale_height(ttf.ascent.unsigned_abs() as u32, size, upm)) as i32;
    let gid = ttf.char_to_glyph('H' as u32);
    if gid == 0 { return fallback; }
    let Some(i) = mgr.find_cached(id, gid, size, false, 0)
        .or_else(|| mgr.rasterize_and_cache(id, gid, size, false, 0)) else { return fallback };
    let g = &mgr.cache[i];
    if g.width == 0 || g.is_color { return fallback; }
    let mut rows = g.coverage.chunks_exact(g.width as usize);
    let lut = gamma_lut_for_size(size);
    let ink = |row: &[u8]| row.iter().any(|&v| lut.map_or(v, |t| t[v as usize]) >= 128);
    let Some(first) = rows.clone().position(ink) else { return fallback };
    let last = rows.rposition(ink).unwrap_or(first);
    2 * (ascent - g.y_offset) + (first + last + 1) as i32
}

/// The characters that produce glyphs, and whether a variation selector asks
/// for the emoji. Controls for order, joining and hyphenation show nothing.
/// Measuring and drawing both skip them before looking for a font.
#[inline]
fn drawable_chars(text: &str) -> impl Iterator<Item = (char, bool)> + Clone + '_ {
    let mut chars = text.chars().peekable();
    core::iter::from_fn(move || {
        let ch = chars.next()?;
        Some((ch, ch > '\u{a0}' && chars.peek() == Some(&'\u{fe0f}')))
    }).filter(|&(ch, _)| ch < '\u{ad}' || !matches!(ch,
        '\u{ad}' | '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2069}' | '\u{20e3}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
    ))
}

/// Measure the pixel dimensions of a text string.
pub fn measure_string(text: &str, font_id: u16, size: u16) -> (u32, u32) {
    let (pen, height) = measure_pen(text, font_id, size);
    (round_pen(pen).max(0) as u32, height)
}

/// Width in 1/256 of a pixel and height in pixels.
pub fn measure_pen(text: &str, font_id: u16, size: u16) -> (i32, u32) {
    let mut guard = ManagerLock::acquire();
    let mgr = guard.manager();

    let actual_font_id = if mgr.get_font(font_id).is_some() { font_id } else { SYSTEM_FONT_ID };

    let Some(scale) = mgr.get_font_mut(actual_font_id).map(|f| f.pen_scale(size)) else {
        let char_w = (whole_size(size) * 6) / 10;
        let w = drawable_chars(text).filter(|c| c.0 != '\n').count() as u32 * char_w;
        return (w as i32 * PEN_ONE, whole_size(size));
    };

    let mut pen = 0i32;
    let mut max_pen = 0i32;
    let mut lines = 1u32;
    let mut last = None;
    let mut chars = drawable_chars(text);
    while let Some((mut ch, emoji)) = chars.next() {
        if ch == '\n' {
            max_pen = max_pen.max(pen);
            pen = 0;
            last = None;
            lines += 1;
            continue;
        }
        if ch == '\t' {
            pen += mgr.tab_advance(actual_font_id, size);
            last = None;
            continue;
        }
        // Nearly all text stays within one face.
        if let Some(FontSlot::Loaded(font)) = mgr.fonts.get_mut(actual_font_id as usize).filter(|_| !emoji) {
            let mut gid = font.char_to_glyph_cached(ch as u32);
            if gid != 0 {
                if let Some(joined) = font.ligature(gid, &mut chars) { (ch, gid) = (LIGATURE, joined); }
                if let Some((left, left_gid, face)) = last {
                    if face == actual_font_id { pen += font.kern((left, left_gid), (ch, gid), scale); }
                }
                pen += font.advance(gid, size, scale);
                last = Some((ch, gid, actual_font_id));
                continue;
            }
        }
        let (gid, face) = mgr.resolve(actual_font_id, ch, emoji);
        pen += mgr.kern(last, ch, gid, face, size);
        pen += mgr.get_font_mut(face).map_or(0, |f| f.advance(gid, size, f.pen_scale(size)));
        last = Some((ch, gid, face));
    }
    let lh = match mgr.get_font(actual_font_id) {
        Some(ttf) => line_height_internal(ttf, size),
        None => whole_size(size),
    };
    (max_pen.max(pen), lines * lh)
}

/// Draw a string into an ARGB pixel buffer.
pub fn draw_string_buf(
    buf: *mut u32, buf_w: u32, buf_h: u32,
    x: i32, y: i32, color: u32,
    font_id: u16, size: u16, text: &str,
) {
    draw_string_buf_clipped(buf, buf_w, buf_h, x, y, color, font_id, size, text,
        0, 0, buf_w as i32, buf_h as i32);
}

/// Draw a string into an ARGB pixel buffer, clipped to a rectangle.
/// Clip rect is (clip_x, clip_y, clip_r, clip_b) — left/top/right/bottom in pixels.
pub fn draw_string_buf_clipped(
    buf: *mut u32, buf_w: u32, buf_h: u32,
    x: i32, y: i32, color: u32,
    font_id: u16, size: u16, text: &str,
    clip_x: i32, clip_y: i32, clip_r: i32, clip_b: i32,
) {
    let mut guard = ManagerLock::acquire();
    let mgr = guard.manager();

    // Clamp clip rect to buffer bounds
    let clip_x = clip_x.max(0);
    let clip_y = clip_y.max(0);
    let clip_r = clip_r.min(buf_w as i32);
    let clip_b = clip_b.min(buf_h as i32);
    if clip_x >= clip_r || clip_y >= clip_b { return; }

    // Read font smoothing mode from shared uisys page
    let smoothing = mgr.smoothing_override.unwrap_or_else(read_font_smoothing);
    let subpixel = smoothing == 2;
    let actual_font_id = if mgr.get_font(font_id).is_some() { font_id } else { SYSTEM_FONT_ID };
    let (ascent_px, lh) = {
        let ttf = match mgr.get_font(actual_font_id) {
            Some(t) => t,
            None => return,
        };
        let upm = (ttf.units_per_em as u32).max(1);
        // Avoid losing a full row of accents at fractional DPI scales.
        let ascent_px = scale_height(ttf.ascent.unsigned_abs() as u32, size, upm);
        let lh = line_height_internal(ttf, size) as i32;
        (ascent_px, lh)
    };
    let tab_advance = mgr.tab_advance(actual_font_id, size);

    // Pen position relative to x in 1/256 pixel. It is never rounded, so
    // the distances between letters follow the design of the font.
    let mut pen = 0i32;
    let mut last = None;
    let mut cy = y;

    let col_a = ((color >> 24) & 0xFF) as u32;
    let col_r = ((color >> 16) & 0xFF) as u8;
    let col_g = ((color >> 8) & 0xFF) as u8;
    let col_b = (color & 0xFF) as u8;

    let mut chars = drawable_chars(text);
    while let Some((mut ch, emoji)) = chars.next() {
        if ch == '\n' {
            pen = 0;
            last = None;
            cy += lh;
            continue;
        }
        if x.saturating_add(pen >> 8) >= clip_r { continue; }
        if ch == '\t' {
            pen += tab_advance;
            last = None;
            continue;
        }

        let (mut gid, render_font_id) = mgr.resolve(actual_font_id, ch, emoji);
        if !emoji && render_font_id == actual_font_id && gid != 0 {
            if let Some(joined) = mgr.get_font_mut(render_font_id).and_then(|font| font.ligature(gid, &mut chars)) {
                (ch, gid) = (LIGATURE, joined);
            }
        }
        pen += mgr.kern(last, ch, gid, render_font_id, size);
        last = Some((ch, gid, render_font_id));
        // Nearest quarter pixel. Cells of fixed-pitch fonts are whole pixels.
        let (cx, phase) = if whole_size(size) <= MAX_PHASED_SIZE as u32 {
            let quarters = (pen + PEN_ONE / 8) >> 6;
            (x + (quarters >> 2), (quarters & 3) as u8)
        } else {
            (x + round_pen(pen), 0)
        };

        // The cached glyph includes the advance of the face that drew it.
        let idx = match mgr.find_cached(render_font_id, gid, size, subpixel, phase)
            .or_else(|| mgr.rasterize_and_cache(render_font_id, gid, size, subpixel, phase))
        {
            Some(i) => i,
            None => {
                // Spaces and other empty outlines can still move the pen.
                pen += mgr.get_font_mut(render_font_id).map_or(0, |f| f.advance(gid, size, f.pen_scale(size)));
                continue;
            }
        };

        let glyph = &mgr.cache[idx];
        if glyph.width > 0 && glyph.height > 0 {
            if glyph.is_color {
                // Color bitmap glyph (emoji)
                let gx = cx + glyph.x_offset;
                let gy = cy + ascent_px as i32 - glyph.y_offset;
                draw_glyph_color_buf(buf, buf_w, buf_h, gx, gy, glyph, col_a,
                    clip_x, clip_y, clip_r, clip_b);
            } else {
                let gx = cx + if glyph.subpixel { glyph.x_offset / 3 } else { glyph.x_offset };
                let gy = cy + ascent_px as i32 - glyph.y_offset;

                if subpixel && glyph.subpixel {
                    draw_glyph_subpixel_buf(buf, buf_w, buf_h, gx, gy, glyph, col_a, col_r, col_g, col_b,
                        clip_x, clip_y, clip_r, clip_b);
                } else {
                    draw_glyph_greyscale_buf(buf, buf_w, buf_h, gx, gy, glyph, col_a, col_r, col_g, col_b,
                        clip_x, clip_y, clip_r, clip_b, smoothing);
                }
            }
        }

        pen += glyph.advance;
    }
}

// ─── Internal rendering ──────────────────────────────────────────────────

fn draw_glyph_greyscale_buf(
    buf: *mut u32, sw: u32, sh: u32,
    x: i32, y: i32, glyph: &CachedGlyph,
    col_a: u32, col_r: u8, col_g: u8, col_b: u8,
    clip_x: i32, clip_y: i32, clip_r: i32, clip_b: i32,
    smoothing: u32,
) {
    let bw = glyph.width as i32;
    let bh = glyph.height as i32;
    let buf_len = sh as usize * sw as usize;
    let lut = if smoothing == 0 { None } else { gamma_lut_for_size(glyph.size) };

    let left = clip_x.saturating_sub(x).max(0);
    let right = clip_r.saturating_sub(x).min(bw);
    if left >= right { return; }
    for row in clip_y.saturating_sub(y).max(0)..clip_b.saturating_sub(y).min(bh) {
        let py = y + row;
        for col in left..right {
            let px = x + col;
            let raw_cov = glyph.coverage[(row * bw + col) as usize];
            if raw_cov == 0 { continue; }

            // The threshold applies to coverage, preserving text opacity.
            let coverage = if smoothing == 0 {
                if raw_cov < 128 { continue; }
                255
            } else if let Some(tbl) = lut { tbl[raw_cov as usize] } else { raw_cov };
            let alpha = div255(coverage as u32 * col_a);
            if alpha == 0 { continue; }

            let idx = py as usize * sw as usize + px as usize;
            if idx >= buf_len { continue; }
            let dst = unsafe { *buf.add(idx) };
            let blended = alpha_blend_pixel(dst, alpha, col_r, col_g, col_b);
            unsafe { *buf.add(idx) = blended; }
        }
    }
}

/// LCD filter with equal total weight for all three subpixel phases.
/// Run once on insertion in the glyph cache, including both padded edges.
fn filter_lcd(coverage: &mut [u8], stride: usize) {
    for row in coverage.chunks_exact_mut(stride) {
        let (mut prev2, mut prev1) = (0u32, 0u32);
        for i in 0..stride {
            let current = row[i] as u32;
            let next1 = row.get(i + 1).copied().unwrap_or(0) as u32;
            let next2 = row.get(i + 2).copied().unwrap_or(0) as u32;
            let sum = prev2 + 3 * prev1 + 4 * current + 3 * next1 + next2;
            row[i] = ((sum + 6) / 12) as u8;
            prev2 = prev1;
            prev1 = current;
        }
    }
}

fn draw_glyph_subpixel_buf(
    buf: *mut u32, sw: u32, sh: u32,
    x: i32, y: i32, glyph: &CachedGlyph,
    col_a: u32, col_r: u8, col_g: u8, col_b: u8,
    clip_x: i32, clip_y: i32, clip_r: i32, clip_b: i32,
) {
    let pixel_w = (glyph.width / 3) as i32;
    let stride = glyph.width as usize;
    let bh = glyph.height as i32;
    let buf_len = sh as usize * sw as usize;

    let left = clip_x.saturating_sub(x).max(0);
    let right = clip_r.saturating_sub(x).min(pixel_w);
    if left >= right { return; }
    for row in clip_y.saturating_sub(y).max(0)..clip_b.saturating_sub(y).min(bh) {
        let py = y + row;
        let row_start = row as usize * stride;
        if row_start + stride > glyph.coverage.len() { continue; }
        let cov_row = &glyph.coverage[row_start..row_start + stride];

        for col in left..right {
            let px = x + col;
            let ci = col as usize * 3;
            let (r_val, g_val, b_val) = (cov_row[ci], cov_row[ci + 1], cov_row[ci + 2]);
            if (r_val | g_val | b_val) == 0 { continue; }
            let idx = py as usize * sw as usize + px as usize;
            if idx >= buf_len { continue; }
            let dst = unsafe { *buf.add(idx) };
            let blended = subpixel_blend(dst, r_val, g_val, b_val, col_a, col_r, col_g, col_b);
            unsafe { *buf.add(idx) = blended; }
        }
    }
}

/// Draw a color (RGBA) bitmap glyph — used for emoji.
fn draw_glyph_color_buf(
    buf: *mut u32, sw: u32, sh: u32,
    x: i32, y: i32, glyph: &CachedGlyph, col_a: u32,
    clip_x: i32, clip_y: i32, clip_r: i32, clip_b: i32,
) {
    let bw = glyph.width as i32;
    let bh = glyph.height as i32;
    let buf_len = sh as usize * sw as usize;

    let left = clip_x.saturating_sub(x).max(0);
    let right = clip_r.saturating_sub(x).min(bw);
    if left >= right { return; }
    for row in clip_y.saturating_sub(y).max(0)..clip_b.saturating_sub(y).min(bh) {
        let py = y + row;
        for col in left..right {
            let px = x + col;

            let si = (row * bw + col) as usize * 4;
            if si + 3 >= glyph.coverage.len() { continue; }
            let sa = div255(glyph.coverage[si + 3] as u32 * col_a);
            if sa == 0 { continue; }
            let idx = py as usize * sw as usize + px as usize;
            if idx >= buf_len { continue; }
            let dst = unsafe { *buf.add(idx) };
            let pixel = alpha_blend_pixel(dst, sa, glyph.coverage[si],
                glyph.coverage[si + 1], glyph.coverage[si + 2]);
            unsafe { *buf.add(idx) = pixel; }
        }
    }
}

/// Source-over for straight ARGB buffers. Most UI text lands on opaque
/// surfaces, where output alpha is known and the denominator is constant.
#[inline(always)]
fn alpha_blend_pixel(dst: u32, alpha: u32, r: u8, g: u8, b: u8) -> u32 {
    if alpha == 0 { return dst; }
    let da = dst >> 24;
    let src = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
    if alpha == 255 || da == 0 { return (alpha << 24) | src; }
    let inv = 255 - alpha;
    if da == 255 {
        // Paired red/blue multiply, with rounding and exact division by 255.
        let rb = (src & 0x00ff00ff) * alpha + (dst & 0x00ff00ff) * inv + 0x00800080;
        let rb = ((rb + ((rb >> 8) & 0x00ff00ff)) >> 8) & 0x00ff00ff;
        let g = div255(g as u32 * alpha + ((dst >> 8) & 255) * inv + 127);
        return 0xff000000 | rb | (g << 8);
    }
    let src_weight = alpha * 255;
    let dst_weight = da * inv;
    let weight = src_weight + dst_weight;
    let channel = |s: u8, d: u32| {
        (s as u32 * src_weight + (d & 255) * dst_weight + weight / 2) / weight
    };
    (div255(weight + 127) << 24) | (channel(r, dst >> 16) << 16)
        | (channel(g, dst >> 8) << 8) | channel(b, dst)
}

#[inline(always)]
fn subpixel_blend(
    dst: u32, r_cov: u8, g_cov: u8, b_cov: u8,
    col_a: u32, col_r: u8, col_g: u8, col_b: u8,
) -> u32 {
    if dst >> 24 != 255 {
        // A translucent layer has one alpha value. Use neutral coverage so
        // later composition or resampling cannot expose coloured fringes.
        let cov = (r_cov as u32 + g_cov as u32 + b_cov as u32 + 1) / 3;
        return alpha_blend_pixel(dst, div255(cov * col_a), col_r, col_g, col_b);
    }
    let channel = |src: u8, d: u32, cov: u8| {
        let a = div255(cov as u32 * col_a);
        div255(src as u32 * a + (d & 255) * (255 - a) + 127)
    };
    0xff000000 | (channel(col_r, dst >> 16, r_cov) << 16)
        | (channel(col_g, dst >> 8, g_cov) << 8) | channel(col_b, dst, b_cov)
}

#[cfg(all(test, feature = "host"))]
#[test]
fn concurrent_font_measure_and_draw() {
    use std::{sync::Barrier, thread};

    let face = load_font_data(include_bytes!("../../../sysroot/System/fonts/jetbrains-mono.ttf").to_vec());
    assert_ne!(face, u32::MAX);
    let face = face as u16;
    let start = Barrier::new(6);
    let sample = "Hello, anyOS";
    let expected = measure_string(sample, face, 16);
    assert!(expected.0 > 0 && expected.1 > 0);
    thread::scope(|scope| {
        for worker in 0..6 {
            let start = &start;
            scope.spawn(move || {
                let mut pixels = vec![0; 256 * 32];
                start.wait();
                for i in 0..200 {
                    assert_eq!(measure_string(sample, face, 16), expected);
                    let size = 10 + (i + worker) % 12;
                    draw_string_buf(pixels.as_mut_ptr(), 256, 32, 0, 0, u32::MAX, face, size, sample);
                }
                assert!(pixels.iter().any(|pixel| *pixel != 0));
            });
        }
    });
    unload_font(face);
}

#[cfg(all(test, feature = "host"))]
mod rendering_tests {
    use super::*;

    const INTER: &[u8] = include_bytes!("../../../sysroot/System/fonts/inter-regular.ttf");
    const MONO: &[u8] = include_bytes!("../../../sysroot/System/fonts/jetbrains-mono.ttf");
    /// Widths in font units, calculated with HarfBuzz.
    const KERNED: &[(&str, u32)] = &[
        ("AVATAR", 7664), ("Type", 4793), ("To, We", 6664), ("LTV.", 4089), ("7. 11", 3735), ("Ärger Tür", 9147), ("Ты ГУ.", 6399),
    ];

    #[test]
    fn kerning_and_fractional_advances_match_the_font() {
        let id = load_font_data(INTER.to_vec()) as u16;
        // At 2048 px one pixel is one font unit.
        for (text, width) in KERNED { assert_eq!(measure_string(text, id, 2048).0, *width, "{text}"); }
        // Rounding every advance would make ten letters several pixels off.
        let ten = measure_string("nnnnnnnnnn", id, 2048).0;
        assert_eq!(measure_string("nnnnnnnnnn", id, 13).0, (ten * 13 + 1024) / 2048);
        unload_font(id);
    }

    #[test]
    fn ligatures_replace_their_letters_in_width_and_ink() {
        let id = load_font_data(include_bytes!("../../../sysroot/System/fonts/dejavu-sans.ttf").to_vec()) as u16;
        let render = |text| {
            let mut pixels = vec![0; 256 * 48];
            draw_string_buf(pixels.as_mut_ptr(), 256, 48, 0, 0, u32::MAX, id, 24, text);
            pixels
        };
        for (letters, joined) in [("fi", "\u{fb01}"), ("ffi", "\u{fb03}"), ("a fl", "a \u{fb02}"), ("fi\nffl", "\u{fb01}\n\u{fb04}")] {
            assert_eq!(measure_string(letters, id, 2048), measure_string(joined, id, 2048), "{letters}");
            assert!(render(letters) == render(joined), "{letters}");
        }
        assert!(render("f i") != render("\u{fb01}"));
        unload_font(id);
    }

    #[test]
    fn broken_ligature_tables_are_harmless() {
        let font = include_bytes!("../../../sysroot/System/fonts/dejavu-sans.ttf");
        let table = (0..64).map(|i| 12 + i * 16).find(|&at| &font[at..at + 4] == b"GSUB").unwrap();
        let start = u32::from_be_bytes(font[table + 8..table + 12].try_into().unwrap()) as usize;
        let length = u32::from_be_bytes(font[table + 12..table + 16].try_into().unwrap()) as usize;
        for at in (start..start + length).step_by(37) {
            let mut broken = font.to_vec();
            broken[at] = 0xff;
            if let Some(ligatures) = Ligatures::parse(&broken) {
                for glyph in 0..200 { ligatures.find(&broken, glyph, || Some(76)); }
            }
        }
    }

    #[test]
    fn fixed_pitch_columns_are_whole_pixels() {
        let id = load_font_data(MONO.to_vec()) as u16;
        for size in 8..=32 {
            let cell = measure_string("W", id, size).0;
            for text in ["iiii", "AVAV", "To. ", "├──┤"] {
                assert_eq!(measure_string(text, id, size).0, cell * 4, "{text} {size}");
            }
        }
        unload_font(id);
    }

    #[test]
    fn characters_that_no_font_has_show_one_of_the_same_shape() {
        let id = load_font_data(MONO.to_vec()) as u16;
        let render = |text| {
            let mut pixels = vec![0; 64 * 32];
            draw_string_buf(pixels.as_mut_ptr(), 64, 32, 0, 0, u32::MAX, id, 16, text);
            pixels
        };
        for (missing, twin) in [("⏵⏵", "▶▶"), ("⎿ a", "└ a")] {
            assert!(render(missing) == render(twin) && measure_string(missing, id, 16) == measure_string(twin, id, 16), "{missing}");
        }
        unload_font(id);
    }

    #[test]
    fn small_text_has_sharp_horizontal_strokes() {
        let id = load_font_data(INTER.to_vec()) as u16;
        for size in 11..=20 {
            for letter in ["H", "z", "E"] {
                let mut px = vec![0u32; 32 * 32];
                draw_string_buf(px.as_mut_ptr(), 32, 32, 2, 0, u32::MAX, id, size, letter);
                let rows: Vec<u32> = px.chunks_exact(32)
                    .map(|r| r.iter().map(|p| p >> 24).max().unwrap()).collect();
                let first = rows.iter().position(|&v| v > 0).unwrap();
                let last = rows.iter().rposition(|&v| v > 0).unwrap();
                // A blurred edge would start with a faint row.
                assert!(rows[first] > 200 && rows[last] > 200, "{letter} {size}: {rows:?}");
            }
        }
        unload_font(id);
    }

    #[test]
    fn missing_system_fonts_keep_their_ids() {
        let mut fonts = FontManager::new();
        fonts.fonts.resize_with(SYSTEM_FONTS, || FontSlot::Failed);
        assert_eq!(fonts.add_font(TtfFont::parse(INTER.to_vec()).unwrap()) as usize, SYSTEM_FONTS);
    }

    #[test]
    fn common_symbols_and_letters_have_a_glyph() {
        let mut lock = ManagerLock::acquire();
        let fonts = lock.manager();
        for face in [SYSTEM_FONT_ID, SYSTEM_FONT_BOLD, SYSTEM_FONT_MONO] {
            for ch in "☰☐☑✔✖✉☎❮❯⋮⋯⚙✎─│█ʃŋʁҚאبԱ".chars() {
                let (glyph, id) = fonts.resolve(face, ch, false);
                assert!(glyph != 0 && id != SYSTEM_FONT_EMOJI, "{ch} in face {face}");
            }
            // The own glyph wins, and emoji stay in colour.
            assert_eq!(fonts.resolve(face, 'a', false).1, face);
            assert_eq!(fonts.resolve(face, '😀', false).1, SYSTEM_FONT_EMOJI);
            assert_eq!(fonts.resolve(face, '✔', true).1, SYSTEM_FONT_EMOJI);
        }
    }

    #[test]
    fn bidi_controls_have_no_ink_or_advance() {
        let font = load_font_data(include_bytes!("../../../sysroot/System/fonts/inter-regular.ttf").to_vec());
        assert_ne!(font, u32::MAX);
        let id = font as u16;
        let plain = "Ready";
        let expected = measure_string(plain, id, 16);
        let render = |text| {
            let mut pixels = vec![0; 128 * 32];
            draw_string_buf(pixels.as_mut_ptr(), 128, 32, 0, 0, u32::MAX, id, 16, text);
            pixels
        };
        let pixels = render(plain);
        assert!(pixels.iter().any(|&p| p != 0));
        for marked in [
            "\u{202a}Ready\u{202c}",
            "\u{200e}Re\u{200f}a\u{061c}dy",
            "\u{2066}R\u{2069}e\u{2067}a\u{2069}d\u{2068}y\u{2069}",
            "\u{202b}\u{202c}Re\u{202d}ad\u{202c}y\u{202e}\u{202c}",
        ] {
            assert_eq!(measure_string(marked, id, 16), expected);
            assert!(render(marked) == pixels);
        }
        assert!(measure_string("Re ady", id, 16).0 > expected.0);
        unload_font(id);
    }

    #[test]
    fn opaque_blend_matches_reference_at_every_coverage() {
        for bg in [0x00, 0x31, 0x88, 0xbf, 0xff] {
            for fg in [0x00, 0x45, 0xaa, 0xff] {
                for a in 0..=255 {
                    let chan = |src: u32, dst: u32| (src * a + dst * (255 - a) + 127) / 255;
                    let want = 0xff000000 | chan(fg, bg) << 16 | chan(183, 41) << 8
                        | chan(255 - fg, 255 - bg);
                    let dst = 0xff000000 | bg << 16 | 41 << 8 | (255 - bg);
                    assert_eq!(alpha_blend_pixel(dst, a, fg as u8, 183, (255 - fg) as u8), want);
                }
            }
        }
        assert_eq!(alpha_blend_pixel(0, 127, 2, 4, 6), 0x7f020406);
        assert_eq!(alpha_blend_pixel(0x800000ff, 128, 255, 0, 0), 0xc0aa0055);
    }

    #[test]
    fn lcd_has_neutral_weight_and_cannot_color_an_identical_background() {
        for offset in 3..6 {
            let mut row = [0; 12];
            row[offset] = 240;
            filter_lcd(&mut row, 12);
            for phase in 0..3 {
                assert_eq!(row[phase..].iter().step_by(3).copied().sum::<u8>(), 80);
            }
        }
        let same = subpixel_blend(0xff00aaff, 20, 33, 99, 255, 0, 0xaa, 0xff);
        assert_eq!(same, 0xff00aaff);
        let black = subpixel_blend(0xffffffff, 51, 102, 153, 255, 0, 0, 0);
        assert_eq!(black, 0xffcc9966);
        let transparent = subpixel_blend(0, 51, 102, 153, 255, 255, 255, 255);
        assert_eq!(transparent, 0x66ffffff);
    }

    #[test]
    fn caption_origin_centres_rendered_ink_at_odd_and_even_heights() {
        let font = load_font_data(include_bytes!("../../../sysroot/System/fonts/inter-regular.ttf").to_vec());
        assert_ne!(font, u32::MAX);
        for size in [11, 12, 13, 14, 15, 16, 18, 20, 24, 28] {
            let center = caption_center(font as u16, size);
            for h in [size as u32 + 7, size as u32 + 8, 41] {
                let mut pixels = vec![0; (64*h) as usize];
                let top = (h as i32 - center).div_euclid(2);
                draw_string_buf(pixels.as_mut_ptr(), 64, h, 0, top, u32::MAX, font as u16, size, "H");
                let ink = |row: &[u32]| row.iter().any(|p| p >> 24 >= 128);
                let first = pixels.chunks_exact(64).position(ink).unwrap() as i32;
                let last = pixels.chunks_exact(64).rposition(ink).unwrap() as i32;
                assert!((first + last + 1 - h as i32).abs() <= 1, "size={size}, h={h}, {first}..{last}");
            }
        }
        unload_font(font as u16);
    }

    #[test]
    fn fractional_dpi_accents_and_clipped_multiline_text() {
        let font = load_font_data(include_bytes!("../../../sysroot/System/fonts/inter-regular.ttf").to_vec());
        assert_ne!(font, u32::MAX);
        let id = font as u16;
        for size in [12, 13, 14, 15, 16, 18, 20, 21, 24, 28] {
            let sample = "Schriftgrößen für Straße / Büro   TWíÆ Åÿ üÖ yjp   AaBbCcD";
            let (w, h) = measure_string(sample, id, size);
            let mut pixels = vec![0; (w * (h + 4)) as usize];
            draw_string_buf(pixels.as_mut_ptr(), w, h + 4, 0, 2, u32::MAX, id, size, sample);
            // Allow low-coverage antialiasing bleed at the typographic extents.
            for row in [0, 1, h + 2, h + 3] {
                let edge = &pixels[(row * w) as usize..][..w as usize];
                assert!(edge.iter().all(|px| px >> 24 < 16), "clipped size={size} row={row}");
            }
            assert!(pixels.iter().any(|&px| px >> 24 >= 128));
            pixels.fill(0);
            let multiline = "Long line crossing clip\nAa";
            draw_string_buf_clipped(pixels.as_mut_ptr(), w, h + 4, 0, 1 - h as i32,
                u32::MAX, id, size, multiline, 0, 1, 16, h as i32 + 1);
            assert!(pixels.iter().any(|&px| px >> 24 >= 128), "second line missing");
            assert!(pixels.chunks_exact(w as usize).all(|row| row[16..].iter().all(|&p| p == 0)));
        }
        unload_font(id);
    }
}
