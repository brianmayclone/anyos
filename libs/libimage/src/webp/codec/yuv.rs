// The conversion follows image-webp 0.2.4 (MIT) and libwebp. See LICENSE-MIT and mod.rs.
//! Utilities for doing the YUV -> RGB conversion
//!
//! There is one U and one V sample for four pixels. A pixel takes 9 parts of
//! its own sample, 3 of the next one beside it, 3 of the next one above or
//! below, and 1 of the one across. Outside of the picture the border repeats.

use alloc::vec;

/// The brightness and both colours, with the distance between their rows.
pub(crate) struct Planes<'a> {
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    /// Of the brightness, half of it for the colours.
    pub stride: usize,
}

/// Fill `out` with opaque ARGB pixels, `width` in each row.
pub(crate) fn fill_argb(out: &mut [u32], planes: Planes, width: usize) {
    let height = out.len() / width;
    let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
    let mut sums = vec![0u16; chroma_width];
    let mut u_line = vec![0u8; chroma_width * 2];
    let mut v_line = vec![0u8; chroma_width * 2];
    for (row, pixels) in out.chunks_exact_mut(width).enumerate() {
        let near = row / 2;
        let far = if row % 2 == 0 { near.saturating_sub(1) } else { (near + 1).min(chroma_height - 1) };
        for (plane, line) in [(planes.u, &mut u_line), (planes.v, &mut v_line)] {
            let samples = |row: usize| &plane[row * planes.stride / 2..][..chroma_width];
            widen(samples(near), samples(far), &mut sums, line);
        }
        convert(&planes.y[row * planes.stride..][..width], &u_line[..width], &v_line[..width], pixels);
    }
}

/// Two samples for each one, mixed with the neighbours.
fn widen(near: &[u8], far: &[u8], sums: &mut [u16], line: &mut [u8]) {
    for ((sum, &near), &far) in sums.iter_mut().zip(near).zip(far) {
        *sum = near as u16 * 3 + far as u16;
    }
    let (Some(first), Some(last)) = (sums.first(), sums.last()) else { return };
    let end = line.len() - 1;
    line[0] = ((first * 4 + 8) >> 4) as u8;
    line[end] = ((last * 4 + 8) >> 4) as u8;
    for ((pair, left), right) in line[1..end].as_chunks_mut::<2>().0.iter_mut().zip(&sums[..]).zip(&sums[1..]) {
        *pair = [((left * 3 + right + 8) >> 4) as u8, ((right * 3 + left + 8) >> 4) as u8];
    }
}

fn convert(y: &[u8], u: &[u8], v: &[u8], out: &mut [u32]) {
    // The upper half of a product with 16 bits is a single instruction.
    let part = |value: u8, factor: u16| (((value as u16) << 8) as u32 * factor as u32 >> 16) as u16;
    let sample = |value: i16| (value >> 6).clamp(0, 255) as u32;
    for (((out, &y), &u), &v) in out.iter_mut().zip(y).zip(u).zip(v) {
        let y = part(y, 19077) as i16;
        let r = y - 14234 + part(v, 26149) as i16;
        let g = y + 8708 - (part(u, 6419) + part(v, 13320)) as i16;
        // This sum needs all 16 bits.
        let b = (y as u16 + part(u, 33050)).saturating_sub(17685) >> 6;
        *out = 0xFF00_0000 | sample(r) << 16 | sample(g) << 8 | b.min(255) as u32;
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn colours_do_not_overflow() {
    let product = |value: u8, factor: i32| value as i32 * factor >> 8;
    let sample = |value: i32| (value >> 6).clamp(0, 255) as u32;
    for y in 0..=255u8 {
        for u in (0..=255u8).step_by(5) {
            let v: alloc::vec::Vec<u8> = (0..=255).collect();
            let mut out = [0; 256];
            convert(&[y; 256], &[u; 256], &v, &mut out);
            for (&v, &out) in v.iter().zip(&out) {
                let r = sample(product(y, 19077) + product(v, 26149) - 14234);
                let g = sample(product(y, 19077) - product(u, 6419) - product(v, 13320) + 8708);
                let b = sample(product(y, 19077) + product(u, 33050) - 17685);
                assert_eq!(out, 0xFF00_0000 | r << 16 | g << 8 | b);
            }
        }
    }
}
