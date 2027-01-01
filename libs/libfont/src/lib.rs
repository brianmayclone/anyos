// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! libfont — TTF font engine.
//!
//! Provides font loading, glyph rasterization (greyscale + subpixel LCD),
//! text measurement, and rendering into ARGB pixel buffers.
//!
//! System fonts are loaded from /System/fonts/ at runtime.
//! WOFF/WOFF2 webfont containers with TrueType outlines are decoded at load
//! time. CFF-only and unsupported outline formats fail closed so callers can
//! use CSS/system fallback fonts instead of registering corrupt font faces.

#![cfg_attr(not(feature = "host"), no_std)]
#![cfg_attr(not(feature = "host"), no_main)]

extern crate alloc;

#[cfg(not(feature = "host"))]
libheap::dll_allocator!(crate::syscall::sbrk, crate::syscall::mmap, crate::syscall::munmap);

#[cfg(not(feature = "host"))]
pub(crate) mod syscall;
#[cfg(feature = "host")]
#[path = "host_syscall.rs"]
pub(crate) mod syscall;

pub(crate) mod ttf;
pub(crate) mod cff;
mod ttf_rasterizer;
mod grid_fit;
mod kerning;
mod ligatures;
pub(crate) mod inflate;
pub(crate) mod png_decode;
mod emoji;
mod cjk;
pub mod arabic;
mod lookalike;
pub(crate) mod font_manager;
pub(crate) mod brotli;
pub(crate) mod woff2;
pub(crate) mod woff;
#[cfg(not(feature = "host"))]
pub(crate) mod fontd_client;

// ── System font paths (loaded at runtime via fontd or disk fallback) ────

const FONT_PATHS: [&[u8]; font_manager::SYSTEM_FONTS] = [
    b"/System/fonts/inter-regular.ttf",
    b"/System/fonts/inter-bold.ttf",
    b"/System/fonts/inter-light.ttf",
    b"/System/fonts/inter-italic.ttf",
    b"/System/fonts/jetbrains-mono.ttf",
    b"/System/fonts/NotoColorEmoji.ttf",
    b"/System/fonts/dejavu-sans.ttf",
    b"/System/fonts/eb-garamond.ttf",
    b"/System/fonts/DroidSansFallbackFull.ttf",
];

/// Get the full disk path for a system font by ID.
pub(crate) fn font_paths_by_id(id: usize) -> &'static [u8] {
    if id < FONT_PATHS.len() { FONT_PATHS[id] } else { b"" }
}

// ── Public API (used directly on host, or via dl_sym on anyOS) ────────

/// Initialize the font manager, load system fonts, auto-detect subpixel.
#[no_mangle]
pub extern "C" fn font_init() {
    font_manager::init();
}

/// Load a custom TTF font from a file path. Returns font_id, or u32::MAX on failure.
#[no_mangle]
pub extern "C" fn font_load(path_ptr: *const u8, path_len: u32) -> u32 {
    let path = unsafe { core::slice::from_raw_parts(path_ptr, path_len as usize) };
    font_manager::load_font(path)
}

/// Load a custom TTF font from raw data in memory. Returns font_id, or u32::MAX on failure.
#[no_mangle]
pub extern "C" fn font_load_data(data_ptr: *const u8, data_len: u32) -> u32 {
    let data = unsafe { core::slice::from_raw_parts(data_ptr, data_len as usize) };
    let owned = alloc::vec::Vec::from(data);
    font_manager::load_font_data(owned)
}

/// Unload a previously loaded font by ID.
#[no_mangle]
pub extern "C" fn font_unload(font_id: u32) {
    font_manager::unload_font(font_id as u16);
}

// Text calls use the low 16 bits for the face. Only clients that know
// font_arabic_shaping opt into logical Arabic words in the upper half.
// Older callers already provide visual text and retain their old metrics.
fn logical_arabic(font_id: u32) -> bool {
    font_id >> 16 == 1
}

/// Measure text dimensions for a given font and size.
#[no_mangle]
pub extern "C" fn font_measure_string(
    font_id: u32,
    size: u16,
    text_ptr: *const u8,
    text_len: u32,
    out_w: *mut u32,
    out_h: *mut u32,
) {
    let text = unsafe {
        let bytes = core::slice::from_raw_parts(text_ptr, text_len as usize);
        core::str::from_utf8_unchecked(bytes)
    };
    let (w, h) = font_manager::measure_ordered(text, font_id as u16, size, logical_arabic(font_id));
    unsafe {
        *out_w = w;
        *out_h = h;
    }
}

/// Render text into a caller-provided ARGB pixel buffer.
#[no_mangle]
pub extern "C" fn font_draw_string_buf(
    buf: *mut u32,
    buf_w: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    font_id: u32,
    size: u16,
    text_ptr: *const u8,
    text_len: u32,
) {
    let text = unsafe {
        let bytes = core::slice::from_raw_parts(text_ptr, text_len as usize);
        core::str::from_utf8_unchecked(bytes)
    };
    font_manager::draw_ordered(buf, buf_w, buf_h, x, y, color, font_id as u16, size, text,
        0, 0, buf_w as i32, buf_h as i32, logical_arabic(font_id));
}

/// Render text into a caller-provided ARGB pixel buffer with clip rect.
#[no_mangle]
pub extern "C" fn font_draw_string_buf_clipped(
    buf: *mut u32,
    buf_w: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    font_id: u32,
    size: u16,
    text_ptr: *const u8,
    text_len: u32,
    clip_x: i32,
    clip_y: i32,
    clip_r: i32,
    clip_b: i32,
) {
    let text = unsafe {
        let bytes = core::slice::from_raw_parts(text_ptr, text_len as usize);
        core::str::from_utf8_unchecked(bytes)
    };
    font_manager::draw_ordered(buf, buf_w, buf_h, x, y, color, font_id as u16, size, text,
        clip_x, clip_y, clip_r, clip_b, logical_arabic(font_id));
}

/// Get line height for a font at a given size.
#[no_mangle]
pub extern "C" fn font_line_height(font_id: u32, size: u16) -> u32 {
    font_manager::line_height(font_id as u16, size)
}

/// Like `font_measure_string`, with the width in 1/256 of a pixel. Words that
/// follow each other must not be rounded one by one.
#[no_mangle]
pub extern "C" fn font_measure_fine(font_id: u32, size: u16, text_ptr: *const u8, text_len: u32, out_w: *mut i32, out_h: *mut u32) {
    let text = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(text_ptr, text_len as usize)) };
    let (w, h) = font_manager::pen_ordered(text, font_id as u16, size, logical_arabic(font_id));
    unsafe {
        *out_w = w;
        *out_h = h;
    }
}

/// Distance from the draw origin to the baseline.
#[no_mangle]
pub extern "C" fn font_ascent(font_id: u32, size: u16) -> u32 {
    font_manager::ascent(font_id as u16, size)
}

/// Override subpixel rendering: 1 = enable, 0 = disable.
#[no_mangle]
pub extern "C" fn font_set_subpixel(enabled: u32) {
    font_manager::set_subpixel(enabled != 0);
}

// ── Panic handler (anyOS only) ────────────────────────────────────────

#[cfg(not(feature = "host"))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    syscall::exit(1);
}

/// Doubled optical centre in device pixels relative to the line origin.
#[no_mangle]
pub extern "C" fn font_caption_center(font_id: u32, size: u16) -> i32 {
    font_manager::caption_center(font_id as u16, size)
}

/// A mapped test character, or UINT32_MAX when no suitable outline was found.
#[no_mangle]
pub extern "C" fn font_probe_char(font_id: u32) -> u32 {
    u16::try_from(font_id).ok().and_then(font_manager::probe_char)
        .map(|ch| ch as u32).unwrap_or(u32::MAX)
}

/// The outline of a letter, for printing. `out` gets the units per em, the
/// advance, and then `x, y, flags` of each point: bit 0 is a point on the curve,
/// bit 1 the last one of its contour. Returns how many numbers there are, which
/// may be more than `room`, or 0 if this font has no such letter.
#[no_mangle]
pub extern "C" fn font_glyph_outline(font_id: u32, letter: u32, out: *mut i16, room: u32) -> u32 {
    let Some(all) = u16::try_from(font_id).ok().and_then(|id| font_manager::outline(id, letter)) else { return 0 };
    if !out.is_null() && all.len() <= room as usize {
        // The caller owns `room` numbers there.
        unsafe { core::ptr::copy_nonoverlapping(all.as_ptr(), out, all.len()) };
    }
    all.len() as u32
}

/// Another cut of a variable font, as a font of its own, or UINT32_MAX if the
/// font has only one. The width is in percent of the usual one. Unloading the
/// font unloads its cuts too.
#[no_mangle]
pub extern "C" fn font_cut(font_id: u32, weight: u32, width: u32) -> u32 {
    let (Ok(id), Ok(weight), Ok(width)) = (u16::try_from(font_id), u16::try_from(weight), u16::try_from(width)) else { return u32::MAX };
    font_manager::cut(id, weight, width).map_or(u32::MAX, u32::from)
}

/// The fonts of the system have the numbers below this one.
#[no_mangle]
pub extern "C" fn font_system_count() -> u32 {
    font_manager::SYSTEM_FONTS as u32
}

/// Characters that a font lacks come from `other`, a further file of the same
/// typeface, before any system font. Returns 0 if one of them is unknown.
#[no_mangle]
pub extern "C" fn font_join(font_id: u32, other: u32) -> u32 {
    let (Ok(id), Ok(other)) = (u16::try_from(font_id), u16::try_from(other)) else { return 0 };
    font_manager::join(id, other) as u32
}

/// Whether this character belongs to an Arabic word shaped in logical order.
#[no_mangle]
pub extern "C" fn font_arabic_shaping(ch: u32) -> u32 {
    char::from_u32(ch).is_some_and(arabic::arabic_letter) as u32
}
