// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Client library for libfont — TTF font engine.
//!
//! On anyOS: loads libfont.so at runtime via dl_open/dl_sym.
//! On host:  links directly against the libfont crate.

#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;
use alloc::vec::Vec;

/// The outline of a letter in units of its font.
pub struct Outline {
    pub units_per_em: i16,
    pub advance: i16,
    /// `x, y, flags`: bit 0 is a point on the curve, bit 1 the last one of its contour.
    pub points: Vec<[i16; 3]>,
}

/// Nothing if the font has no such letter.
pub fn outline(font_id: u32, letter: char) -> Option<Outline> {
    #[cfg(not(feature = "host"))]
    let get = |out: &mut [i16]| (lib().font_glyph_outline)(font_id, letter as u32, out.as_mut_ptr(), out.len() as u32) as usize;
    #[cfg(feature = "host")]
    let get = |out: &mut [i16]| unsafe { font_glyph_outline(font_id, letter as u32, out.as_mut_ptr(), out.len() as u32) as usize };
    let mut all = alloc::vec![0i16; 512];
    let mut count = get(&mut all);
    if count > all.len() {
        all.resize(count, 0);
        count = get(&mut all);
    }
    let all = all.get(..count)?;
    let ([units_per_em, advance], points) = (all.get(..2)?, &all[2..]) else { return None };
    Some(Outline { units_per_em: *units_per_em, advance: *advance, points: points.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect() })
}

/// A letter that is a picture in its font, as emoji are.
pub struct Coloured {
    pub width: usize,
    pub height: usize,
    /// Red, green, blue and alpha, not multiplied, first row on top.
    pub pixels: Vec<u8>,
    /// Left, bottom, right and top for a size of 1, with the base line at 0.
    pub area: [f64; 4],
}

/// The letter in the colours that text drawn with this font shows, for printing.
/// `emoji` asks for the coloured form of signs that are usually text. Nothing if
/// the letter is drawn in the colour of the text; then it has an [`outline`].
pub fn coloured(font_id: u32, letter: char, emoji: bool) -> Option<Coloured> {
    // The pictures of the system's font are this large.
    const SIZE: usize = 109;
    const SIDE: usize = SIZE * 2;
    const EDGE: usize = SIZE / 2;
    if letter < '\u{a9}' || letter.is_alphabetic() || !emoji && outline(font_id, letter).is_some() {
        return None;
    }
    let mut text = alloc::string::String::from(letter);
    if emoji {
        text.push('\u{fe0f}');
    }
    let mut ground = alloc::vec![0u32; SIDE * SIDE];
    draw_string_buf(ground.as_mut_ptr(), SIDE as u32, SIDE as u32, EDGE as i32, EDGE as i32, 0xFF00_0000, font_id, SIZE as u16, &text);
    // Black text leaves only black behind.
    if ground.iter().all(|p| p & 0xFF_FFFF == 0) {
        return None;
    }
    let seen = |p: &u32| p >> 24 != 0;
    let top = ground.chunks_exact(SIDE).position(|row| row.iter().any(seen))?;
    let bottom = ground.chunks_exact(SIDE).rposition(|row| row.iter().any(seen))? + 1;
    let column = |x: &usize| ground.iter().skip(*x).step_by(SIDE).any(seen);
    let left = (0..SIDE).find(column)?;
    let right = (0..SIDE).rev().find(column)? + 1;
    let base = EDGE + ascent(font_id, SIZE as u16).unwrap_or(SIZE as u32 * 97 / 100) as usize;
    let pixels = ground[top * SIDE..bottom * SIDE].chunks_exact(SIDE).flat_map(|row| &row[left..right]).flat_map(|p| {
        let [a, r, g, b] = p.to_be_bytes();
        [r, g, b, a]
    }).collect();
    let part = |from: usize, to: usize| (to as f64 - from as f64) / SIZE as f64;
    Some(Coloured {
        width: right - left,
        height: bottom - top,
        pixels,
        area: [part(EDGE, left), part(bottom, base), part(EDGE, right), part(top, base)],
    })
}

// ═══════════════════════════════════════════════════════════
// anyOS mode: load via DLL
// ═══════════════════════════════════════════════════════════

#[cfg(not(feature = "host"))]
dynlink::dll_exports! {
    lib_path: "/Libraries/libfont.so",
    lib_struct: FontLib,
    init_call: "font_init",
    symbols: {
        font_load(data: *const u8, len: u32) -> u32,
        font_load_data(data: *const u8, len: u32) -> u32,
        font_unload(id: u32) -> (),
        font_measure_string(font_id: u32, size: u16, text: *const u8, len: u32, out_w: *mut u32, out_h: *mut u32) -> (),
        font_draw_string_buf(buf: *mut u32, buf_w: u32, buf_h: u32, x: i32, y: i32, color: u32, font_id: u32, size: u16, text: *const u8, len: u32) -> (),
        font_line_height(font_id: u32, size: u16) -> u32,
        font_set_subpixel(enabled: u32) -> (),
        font_glyph_outline(font_id: u32, letter: u32, out: *mut i16, room: u32) -> u32,
    }
}

#[cfg(not(feature = "host"))]
/// Load a font from a file path.
pub fn load(path: &str) -> Option<u32> {
    let id = (lib().font_load)(path.as_ptr(), path.len() as u32);
    if id != u32::MAX {
        Some(id)
    } else {
        None
    }
}

#[cfg(not(feature = "host"))]
/// Load a font from raw TTF data in memory.
pub fn load_data(data: &[u8]) -> Option<u32> {
    let id = (lib().font_load_data)(data.as_ptr(), data.len() as u32);
    if id != u32::MAX {
        Some(id)
    } else {
        None
    }
}

#[cfg(not(feature = "host"))]
/// Unload a previously loaded font.
pub fn unload(font_id: u32) {
    (lib().font_unload)(font_id);
}

#[cfg(not(feature = "host"))]
/// Measure the pixel dimensions of text.
pub fn measure(font_id: u32, size: u16, text: &str) -> (u32, u32) {
    let font_id = text_face(font_id);
    let mut w: u32 = 0;
    let mut h: u32 = 0;
    (lib().font_measure_string)(
        font_id,
        size,
        text.as_ptr(),
        text.len() as u32,
        &mut w,
        &mut h,
    );
    (w, h)
}

#[cfg(not(feature = "host"))]
/// Render text into an ARGB pixel buffer.
pub fn draw_string_buf(
    buf: *mut u32,
    buf_w: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    font_id: u32,
    size: u16,
    text: &str,
) {
    let font_id = text_face(font_id);
    (lib().font_draw_string_buf)(
        buf,
        buf_w,
        buf_h,
        x,
        y,
        color,
        font_id,
        size,
        text.as_ptr(),
        text.len() as u32,
    );
}

#[cfg(not(feature = "host"))]
/// Get line height for a font at a given size.
pub fn line_height(font_id: u32, size: u16) -> u32 {
    (lib().font_line_height)(font_id, size)
}

#[cfg(not(feature = "host"))]
/// Override subpixel rendering mode.
pub fn set_subpixel(enabled: bool) {
    (lib().font_set_subpixel)(if enabled { 1 } else { 0 });
}

/// Load every font of the system now instead of when a text first needs it, for
/// a program that gives up its access to them. After `init`. False if the
/// system library is too old to tell which there are.
pub fn load_all() -> bool {
    let count = system_count();
    for id in 0..count {
        line_height(id, 16);
    }
    count != 0
}

/// The fonts of the system have the numbers below this one. 0 with older
/// system libraries.
pub fn system_count() -> u32 {
    #[cfg(not(feature = "host"))]
    {
        let Some(raw) = dynlink::dl_sym(&lib()._handle, "font_system_count") else { return 0 };
        let count: extern "C" fn() -> u32 = unsafe { core::mem::transmute(raw) };
        count()
    }
    #[cfg(feature = "host")]
    unsafe { font_system_count() }
}

// ═══════════════════════════════════════════════════════════
// Host mode: call libfont via extern "C" (linked by the final binary)
// ═══════════════════════════════════════════════════════════

#[cfg(feature = "host")]
extern "C" {
    fn font_init();
    fn font_probe_char(font_id: u32) -> u32;
    fn font_load(path_ptr: *const u8, path_len: u32) -> u32;
    fn font_load_data(data_ptr: *const u8, data_len: u32) -> u32;
    fn font_unload(font_id: u32);
    fn font_measure_string(
        font_id: u32,
        size: u16,
        text: *const u8,
        len: u32,
        out_w: *mut u32,
        out_h: *mut u32,
    );
    fn font_draw_string_buf(
        buf: *mut u32,
        buf_w: u32,
        buf_h: u32,
        x: i32,
        y: i32,
        color: u32,
        font_id: u32,
        size: u16,
        text: *const u8,
        len: u32,
    );
    fn font_line_height(font_id: u32, size: u16) -> u32;
    fn font_ascent(font_id: u32, size: u16) -> u32;
    fn font_cut(font_id: u32, weight: u32, width: u32) -> u32;
    fn font_arabic_shaping(ch: u32) -> u32;
    fn font_join(font_id: u32, other: u32) -> u32;
    fn font_system_count() -> u32;
    fn font_measure_fine(font_id: u32, size: u16, text: *const u8, len: u32, out_w: *mut i32, out_h: *mut u32);
    fn font_set_subpixel(enabled: u32);
    fn font_glyph_outline(font_id: u32, letter: u32, out: *mut i16, room: u32) -> u32;
}

#[cfg(feature = "host")]
pub fn init() -> bool {
    unsafe {
        font_init();
    }
    true
}

#[cfg(feature = "host")]
pub fn load(path: &str) -> Option<u32> {
    let id = unsafe { font_load(path.as_ptr(), path.len() as u32) };
    if id != u32::MAX {
        Some(id)
    } else {
        None
    }
}

#[cfg(feature = "host")]
pub fn load_data(data: &[u8]) -> Option<u32> {
    let id = unsafe { font_load_data(data.as_ptr(), data.len() as u32) };
    if id != u32::MAX {
        Some(id)
    } else {
        None
    }
}

#[cfg(feature = "host")]
pub fn unload(font_id: u32) {
    unsafe {
        font_unload(font_id);
    }
}

#[cfg(feature = "host")]
pub fn measure(font_id: u32, size: u16, text: &str) -> (u32, u32) {
    let font_id = text_face(font_id);
    let mut w: u32 = 0;
    let mut h: u32 = 0;
    unsafe {
        font_measure_string(
            font_id,
            size,
            text.as_ptr(),
            text.len() as u32,
            &mut w,
            &mut h,
        );
    }
    (w, h)
}

#[cfg(feature = "host")]
pub fn draw_string_buf(
    buf: *mut u32,
    buf_w: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    font_id: u32,
    size: u16,
    text: &str,
) {
    let font_id = text_face(font_id);
    unsafe {
        font_draw_string_buf(
            buf,
            buf_w,
            buf_h,
            x,
            y,
            color,
            font_id,
            size,
            text.as_ptr(),
            text.len() as u32,
        );
    }
}

#[cfg(feature = "host")]
pub fn line_height(font_id: u32, size: u16) -> u32 {
    unsafe { font_line_height(font_id, size) }
}

#[cfg(feature = "host")]
pub fn set_subpixel(enabled: bool) {
    unsafe {
        font_set_subpixel(if enabled { 1 } else { 0 });
    }
}

/// Return a character backed by this face. Older system libraries lack this export.
pub fn probe_char(font_id: u32) -> Option<char> {
    #[cfg(not(feature = "host"))]
    let probe = {
        let raw = dynlink::dl_sym(&lib()._handle, "font_probe_char")?;
        let probe: extern "C" fn(u32) -> u32 = unsafe { core::mem::transmute(raw) };
        probe(font_id)
    };
    #[cfg(feature = "host")]
    let probe = unsafe { font_probe_char(font_id) };
    char::from_u32(probe)
}

/// Distance from the draw origin to the baseline. None with older system
/// libraries, which lack this export.
pub fn ascent(font_id: u32, size: u16) -> Option<u32> {
    #[cfg(not(feature = "host"))]
    let ascent = {
        let raw = dynlink::dl_sym(&lib()._handle, "font_ascent")?;
        let ascent: extern "C" fn(u32, u16) -> u32 = unsafe { core::mem::transmute(raw) };
        ascent(font_id, size)
    };
    #[cfg(feature = "host")]
    let ascent = unsafe { font_ascent(font_id, size) };
    Some(ascent)
}

/// Another cut of a variable font, with the width in percent. None if the font
/// has only one, and with older system libraries. `unload` of the font takes
/// its cuts along.
pub fn cut(font_id: u32, weight: u32, width: u32) -> Option<u32> {
    #[cfg(not(feature = "host"))]
    let id = {
        let raw = dynlink::dl_sym(&lib()._handle, "font_cut")?;
        let get: extern "C" fn(u32, u32, u32) -> u32 = unsafe { core::mem::transmute(raw) };
        get(font_id, weight, width)
    };
    #[cfg(feature = "host")]
    let id = unsafe { font_cut(font_id, weight, width) };
    (id != u32::MAX).then_some(id)
}

/// Take characters that a font lacks from `other`, a further file of the same
/// typeface. False if a font is unknown, and with older system libraries.
pub fn join(font_id: u32, other: u32) -> bool {
    #[cfg(not(feature = "host"))]
    {
        let Some(raw) = dynlink::dl_sym(&lib()._handle, "font_join") else { return false };
        let join: extern "C" fn(u32, u32) -> u32 = unsafe { core::mem::transmute(raw) };
        join(font_id, other) != 0
    }
    #[cfg(feature = "host")]
    unsafe { font_join(font_id, other) != 0 }
}

#[cfg(not(feature = "host"))]
fn shaping_export() -> Option<usize> {
    use core::sync::atomic::{AtomicUsize, Ordering};
    static EXPORT: AtomicUsize = AtomicUsize::new(0);
    let mut found = EXPORT.load(Ordering::Relaxed);
    if found == 0 {
        found = dynlink::dl_sym(&lib()._handle, "font_arabic_shaping").map_or(1, |raw| raw as usize);
        EXPORT.store(found, Ordering::Relaxed);
    }
    (found != 1).then_some(found)
}

/// The upper half of the text-call ID selects logical Arabic input.
/// Leave sentinel values and calls to older libraries untouched.
fn text_face(id: u32) -> u32 {
    #[cfg(not(feature = "host"))]
    if shaping_export().is_none() { return id; }
    if id <= u16::MAX as u32 { id | (1 << 16) } else { id }
}

/// Older libraries expect every character in visual order.
pub fn shapes_arabic(ch: char) -> bool {
    if ch.is_ascii() { return false; }
    #[cfg(not(feature = "host"))]
    {
        let Some(found) = shaping_export() else { return false };
        let check: extern "C" fn(u32) -> u32 = unsafe { core::mem::transmute(found) };
        check(ch as u32) != 0
    }
    #[cfg(feature = "host")]
    unsafe { font_arabic_shaping(ch as u32) != 0 }
}

/// The export that came together with sizes in fractions of a pixel.
#[cfg(not(feature = "host"))]
fn fine_export() -> Option<usize> {
    use core::sync::atomic::{AtomicUsize, Ordering};
    // 0: not looked up yet, 1: missing.
    static EXPORT: AtomicUsize = AtomicUsize::new(0);
    let mut found = EXPORT.load(Ordering::Relaxed);
    if found == 0 {
        found = dynlink::dl_sym(&lib()._handle, "font_measure_fine").map_or(1, |raw| raw as usize);
        EXPORT.store(found, Ordering::Relaxed);
    }
    (found != 1).then_some(found)
}

/// A size in hundredths of a pixel for all functions that take a size. Letters
/// of fixed-pitch fonts keep the width of their design with it. Older system
/// libraries and very large sizes get whole pixels.
pub fn exact_size(hundredths: u32) -> u16 {
    let parts = (hundredths as u64 * 64 + 50) / 100;
    #[cfg(not(feature = "host"))]
    let known = fine_export().is_some();
    #[cfg(feature = "host")]
    let known = true;
    if known && parts < 0x8000 {
        return 0x8000 | parts as u16;
    }
    ((hundredths + 50) / 100).min(0x7FFF) as u16
}

/// Width in 1/256 of a pixel and height in pixels. Older system libraries give
/// whole pixels.
pub fn measure_fine(font_id: u32, size: u16, text: &str) -> (i32, u32) {
    let (mut w, mut h) = (0i32, 0u32);
    #[cfg(not(feature = "host"))]
    {
        let Some(found) = fine_export() else {
            let (w, h) = measure(font_id, size, text);
            return (w as i32 * 256, h);
        };
        let measure: extern "C" fn(u32, u16, *const u8, u32, *mut i32, *mut u32) = unsafe { core::mem::transmute(found) };
        measure(text_face(font_id), size, text.as_ptr(), text.len() as u32, &mut w, &mut h);
    }
    #[cfg(feature = "host")]
    unsafe {
        font_measure_fine(text_face(font_id), size, text.as_ptr(), text.len() as u32, &mut w, &mut h);
    }
    (w, h)
}
