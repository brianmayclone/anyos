// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! The filters of PNG rows. Each byte is stored as the difference to a guess
//! from the pixel to the left, the one above and the one left of that.

/// Undo the filter of a row. `step` is the distance to the pixel to the left,
/// `above` the finished row before, empty for the first one.
pub(super) fn undo(filter: u8, step: usize, above: &[u8], row: &mut [u8]) -> bool {
    match step {
        1 => undo_steps::<1>(filter, above, row),
        2 => undo_steps::<2>(filter, above, row),
        3 => undo_steps::<3>(filter, above, row),
        4 => undo_steps::<4>(filter, above, row),
        6 => undo_steps::<6>(filter, above, row),
        8 => undo_steps::<8>(filter, above, row),
        _ => false,
    }
}

fn undo_steps<const STEP: usize>(filter: u8, above: &[u8], row: &mut [u8]) -> bool {
    match filter {
        0 => {}
        // Without a row above, the guess of Paeth is the pixel to the left.
        1 => undo_left::<STEP>(row),
        4 if above.is_empty() => undo_left::<STEP>(row),
        2 => row.iter_mut().zip(above).for_each(|(value, &up)| *value = value.wrapping_add(up)),
        3 => {
            let mut left = [0u8; STEP];
            let mut up = above.as_chunks::<STEP>().0.iter();
            for pixel in row.as_chunks_mut::<STEP>().0 {
                let up = up.next().unwrap_or(&[0; STEP]);
                for i in 0..STEP {
                    pixel[i] = pixel[i].wrapping_add(((left[i] as u16 + up[i] as u16) / 2) as u8);
                }
                left = *pixel;
            }
        }
        #[cfg(target_arch = "x86_64")]
        // SAFETY: SSE2 belongs to x86-64.
        4 if STEP == 3 || STEP == 4 => unsafe { sse::undo_paeth::<STEP>(above, row) },
        4 => undo_paeth::<STEP>(above, row),
        _ => return false,
    }
    true
}

fn undo_left<const STEP: usize>(row: &mut [u8]) {
    let mut left = [0u8; STEP];
    for pixel in row.as_chunks_mut::<STEP>().0 {
        for i in 0..STEP {
            pixel[i] = pixel[i].wrapping_add(left[i]);
        }
        left = *pixel;
    }
}

fn undo_paeth<const STEP: usize>(above: &[u8], row: &mut [u8]) {
    let (mut left, mut corner) = ([0u8; STEP], [0u8; STEP]);
    for (pixel, up) in row.as_chunks_mut::<STEP>().0.iter_mut().zip(above.as_chunks::<STEP>().0) {
        for i in 0..STEP {
            pixel[i] = pixel[i].wrapping_add(paeth(left[i], up[i], corner[i]));
        }
        (left, corner) = (*pixel, *up);
    }
}

/// The one of the three that is next to `left + up - corner`.
#[inline(always)]
fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let (a, b, c) = (left as i16, up as i16, corner as i16);
    let (to_a, to_b, to_c) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
    if to_a <= to_b && to_a <= to_c { left } else if to_b <= to_c { up } else { corner }
}

#[cfg(target_arch = "x86_64")]
mod sse {
    use core::arch::x86_64::*;

    /// All samples of a pixel at once, for 3 or 4 bytes per pixel.
    pub(super) unsafe fn undo_paeth<const STEP: usize>(above: &[u8], row: &mut [u8]) {
        let zero = _mm_setzero_si128();
        let load = |pixel: &[u8; STEP]| {
            let mut bytes = [0u8; 4];
            bytes[..STEP].copy_from_slice(pixel);
            _mm_unpacklo_epi8(_mm_cvtsi32_si128(i32::from_le_bytes(bytes)), zero)
        };
        let amount = |value| _mm_max_epi16(value, _mm_sub_epi16(zero, value));
        let choose = |mask, yes, no| _mm_or_si128(_mm_and_si128(mask, yes), _mm_andnot_si128(mask, no));
        let (mut left, mut corner) = (zero, zero);
        for (pixel, up) in row.as_chunks_mut::<STEP>().0.iter_mut().zip(above.as_chunks::<STEP>().0) {
            let up = load(up);
            let (a, b) = (_mm_sub_epi16(up, corner), _mm_sub_epi16(left, corner));
            let (to_a, to_b, to_c) = (amount(a), amount(b), amount(_mm_add_epi16(a, b)));
            let least = _mm_min_epi16(to_c, _mm_min_epi16(to_a, to_b));
            let guess = choose(_mm_cmpeq_epi16(least, to_a), left, choose(_mm_cmpeq_epi16(least, to_b), up, corner));
            // The upper halves stay zero.
            left = _mm_add_epi8(load(pixel), guess);
            corner = up;
            let bytes = _mm_cvtsi128_si32(_mm_packus_epi16(left, left)).to_le_bytes();
            pixel.copy_from_slice(&bytes[..STEP]);
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn both_paeth_filters_are_equal() {
    let mut seed = 3u32;
    let mut bytes = |count: usize| -> alloc::vec::Vec<u8> {
        (0..count).map(|i| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); if i % 7 < 3 { (seed >> 30) as u8 } else { (seed >> 16) as u8 } }).collect()
    };
    for width in [1, 2, 5, 400] {
        let (above, row) = (bytes(width * 12), bytes(width * 12));
        let (mut a, mut b, mut c, mut d) = (row.clone(), row.clone(), row.clone(), row);
        undo_steps::<3>(4, &above, &mut a);
        undo_paeth::<3>(&above, &mut b);
        undo_steps::<4>(4, &above, &mut c);
        undo_paeth::<4>(&above, &mut d);
        assert!(a == b && c == d);
    }
}
