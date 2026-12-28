// SPDX-License-Identifier: MIT
//! Immutable default face. Variable cuts with mutable advance caches are never created.
use crate::ttf::TtfFont;
use alloc::sync::Arc;
use core::{ptr, slice};

#[no_mangle]
pub unsafe extern "C" fn wxe_face_new(data: *const u8, size: usize) -> *const TtfFont {
    let Some(font) = TtfFont::parse(slice::from_raw_parts(data, size).to_vec()) else {
        return ptr::null();
    };
    if !font.has_outlines || font.num_glyphs == 0 { return ptr::null(); }
    Arc::into_raw(Arc::new(font))
}

#[no_mangle]
pub unsafe extern "C" fn wxe_face_keep(face: *const TtfFont) {
    if !face.is_null() { Arc::increment_strong_count(face); }
}

#[no_mangle]
pub unsafe extern "C" fn wxe_face_drop(face: *const TtfFont) {
    if !face.is_null() { Arc::decrement_strong_count(face); }
}

#[no_mangle]
pub unsafe extern "C" fn wxe_advance(face: *const TtfFont, ch: u32) -> u32 {
    let font = &*face;
    font.advance_width(font.char_to_glyph(ch)) as u32
}

type Point = (f32, f32);
fn mix(a: Point, b: Point, t: f32) -> Point {
    (a.0 + (b.0-a.0)*t, a.1 + (b.1-a.1)*t)
}

#[no_mangle]
pub unsafe extern "C" fn wxe_outline(
    face: *const TtfFont, ch: u32, x: f32, baseline: f32, scale: f32,
    path: *mut u8, emit: extern "C" fn(*mut u8, f32, f32, u8) -> i32,
) -> i32 {
    let font = &*face;
    let Some(glyph) = font.glyph_outline(font.char_to_glyph(ch)) else { return 0 };
    let add = |p: Point, kind| emit(path, x + p.0*scale, baseline - p.1*scale, kind);
    let mut begin = 0;
    for end in glyph.contour_ends {
        let Some(points) = glyph.points.get(begin..=end as usize) else { return 2 };
        begin = end as usize + 1;
        if points.len() < 2 { continue; }
        let first = points[0];
        let last = points[points.len()-1];
        let a = (first.x as f32, first.y as f32);
        let b = (last.x as f32, last.y as f32);
        // Consecutive quadratic controls imply an on-curve midpoint.
        let start = if first.on_curve { a } else if last.on_curve { b } else { mix(a,b,0.5) };
        if add(start, 0) != 0 { return 3; }
        let mut current = start;
        let mut control = None;
        for i in (first.on_curve as usize)..=points.len() {
            let close = i == points.len();
            let mut to = start;
            let mut next = None;
            if !close {
                let p = points[i];
                to = (p.x as f32, p.y as f32);
                if !p.on_curve {
                    next = Some(to);
                    if let Some(q) = control { to = mix(q, to, 0.5); }
                    else { control = next; continue; }
                }
            }
            let flag = if close { 0x80 } else { 0 };
            if let Some(q) = control {
                if add(mix(current,q,2.0/3.0),3) != 0 || add(mix(to,q,2.0/3.0),3) != 0
                    || add(to,3 | flag) != 0 { return 3; }
            } else if add(to,1 | flag) != 0 { return 3; }
            current = to;
            control = next;
        }
    }
    0
}
