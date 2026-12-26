// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! From the sample planes of a picture to its colours.
//!
//! One component is grey, two are grey with something that is left out. Three
//! are YCbCr, or RGB if Adobe's marker says so. Four are CMYK or YCCK. Their
//! amounts of ink are stored the other way round: 255 is no ink.

use super::{FrameInfo, MAX_COMP};
use alloc::{vec, vec::Vec};

/// The samples of one component.
pub(super) struct Plane<'a> {
    pub(super) samples: &'a [u8],
    pub(super) width: usize,
}

/// The current row of a component, as wide as the picture.
#[derive(Default)]
struct Row {
    /// The row of the plane that `wide` was made from.
    from: Option<usize>,
    wide: Vec<u8>,
}

pub(super) fn convert(frame: &FrameInfo, planes: &[Plane; MAX_COMP], out: &mut [u32]) {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let count = frame.num_comp as usize;
    let mut rows: [Row; MAX_COMP] = Default::default();
    for (y, out) in out.chunks_exact_mut(width).take(height).enumerate() {
        for ((plane, row), component) in planes.iter().zip(&mut rows).zip(&frame.comp).take(count) {
            let (h, most_h) = (component.h_samples as usize, frame.max_h as usize);
            let from = y * component.v_samples as usize / frame.max_v as usize;
            if h == most_h || row.from == Some(from) {
                continue;
            }
            row.from = Some(from);
            if row.wide.is_empty() {
                row.wide = vec![0; width + 1];
            }
            let samples = &plane.samples[from * plane.width..][..plane.width];
            if h * 2 == most_h {
                for (pair, &sample) in row.wide.chunks_exact_mut(2).zip(samples) {
                    pair.fill(sample);
                }
            } else {
                for (x, wide) in row.wide[..width].iter_mut().enumerate() {
                    *wide = samples[x * h / most_h];
                }
            }
        }
        let row = |c: usize| {
            let (component, plane) = (&frame.comp[c], &planes[c]);
            if component.h_samples == frame.max_h {
                &plane.samples[y * component.v_samples as usize / frame.max_v as usize * plane.width..][..width]
            } else {
                &rows[c].wide[..width]
            }
        };
        match count {
            1 | 2 => {
                for (out, &grey) in out.iter_mut().zip(row(0)) {
                    *out = 0xFF000000 | grey as u32 * 0x010101;
                }
            }
            3 if frame.adobe_transform == 0 => {
                for (((out, &r), &g), &b) in out.iter_mut().zip(row(0)).zip(row(1)).zip(row(2)) {
                    *out = u32::from_be_bytes([255, r, g, b]);
                }
            }
            3 => ycbcr(row(0), row(1), row(2), out),
            _ => {
                if frame.adobe_transform == 2 {
                    ycbcr(row(0), row(1), row(2), out);
                } else {
                    for (((out, &c), &m), &y) in out.iter_mut().zip(row(0)).zip(row(1)).zip(row(2)) {
                        *out = u32::from_be_bytes([255, c, m, y]);
                    }
                }
                for (out, &paper) in out.iter_mut().zip(row(3)) {
                    let [_, r, g, b] = out.to_be_bytes();
                    let ink = |value: u8| ((value as u32 * paper as u32 + 128) / 255) as u8;
                    *out = u32::from_be_bytes([255, ink(r), ink(g), ink(b)]);
                }
            }
        }
    }
}

/// All rows have the same length.
fn ycbcr(y: &[u8], cb: &[u8], cr: &[u8], out: &mut [u32]) {
    #[cfg(target_arch = "x86_64")]
    let done = {
        let count = out.len().min(y.len()).min(cb.len()).min(cr.len()) / 8;
        // SAFETY: SSE2 belongs to x86-64, all rows hold `count` times 8 pixels.
        unsafe { sse::ycbcr(y.as_ptr(), cb.as_ptr(), cr.as_ptr(), out.as_mut_ptr(), count) };
        count * 8
    };
    #[cfg(not(target_arch = "x86_64"))]
    let done = 0;
    for (((out, &y), &cb), &cr) in out.iter_mut().zip(y).zip(cb).zip(cr).skip(done) {
        *out = pixel(y, cb, cr);
    }
}

#[inline]
fn pixel(y: u8, cb: u8, cr: u8) -> u32 {
    let (y, cb, cr) = (y as i32, cb as i32 - 128, cr as i32 - 128);
    let [r, g, b] = [
        y + ((cr * 1436) >> 10),
        y - ((cb * 352) >> 10) - ((cr * 731) >> 10),
        y + ((cb * 1815) >> 10),
    ].map(|value| value.clamp(0, 255) as u8);
    u32::from_be_bytes([255, r, g, b])
}

#[cfg(target_arch = "x86_64")]
mod sse {
    use core::arch::x86_64::*;

    /// `pixel` for `count` times 8 pixels.
    pub(super) unsafe fn ycbcr(y: *const u8, cb: *const u8, cr: *const u8, out: *mut u32, count: usize) {
        let zero = _mm_setzero_si128();
        // The upper half of the products is the shifted result.
        let chroma = |from: *const u8| {
            let wide = _mm_unpacklo_epi8(_mm_loadl_epi64(from.cast()), zero);
            _mm_slli_epi16::<6>(_mm_sub_epi16(wide, _mm_set1_epi16(128)))
        };
        let times = |value, factor| _mm_mulhi_epi16(value, _mm_set1_epi16(factor));
        for at in (0..count).map(|i| i * 8) {
            let y = _mm_unpacklo_epi8(_mm_loadl_epi64(y.add(at).cast()), zero);
            let (cb, cr) = (chroma(cb.add(at)), chroma(cr.add(at)));
            let r = _mm_add_epi16(y, times(cr, 1436));
            let g = _mm_sub_epi16(_mm_sub_epi16(y, times(cb, 352)), times(cr, 731));
            let b = _mm_add_epi16(y, times(cb, 1815));
            let bg = _mm_unpacklo_epi8(_mm_packus_epi16(b, b), _mm_packus_epi16(g, g));
            let ra = _mm_unpacklo_epi8(_mm_packus_epi16(r, r), _mm_set1_epi8(-1));
            _mm_storeu_si128(out.add(at).cast(), _mm_unpacklo_epi16(bg, ra));
            _mm_storeu_si128(out.add(at + 4).cast(), _mm_unpackhi_epi16(bg, ra));
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn rows_have_the_same_colours_as_single_pixels() {
    for y in (0..=255).step_by(5).map(|y| y as u8) {
        for cb in 0..=255u8 {
            let cr: Vec<u8> = (0..=255).chain(0..3).collect();
            let mut out = vec![0; cr.len()];
            ycbcr(&vec![y; cr.len()], &vec![cb; cr.len()], &cr, &mut out);
            assert!(out.iter().zip(&cr).all(|(&out, &cr)| out == pixel(y, cb, cr)));
        }
    }
}
