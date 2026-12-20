//! Preserve the proportions of the visible artwork. Hit targets, placement,
//! animation and running indicators always refer to the square Dock slot.

/// Fit an image inside a square, rounding the shorter edge to the nearest
/// physical pixel. A thin but visible shape still gets at least one pixel.
pub fn fit(width: u32, height: u32, size: u32) -> (u32, u32) {
    if width == 0 || height == 0 || size == 0 {
        return (0, 0);
    }
    let longest = width.max(height) as u64;
    let scale = |len| ((len as u64 * size as u64 + longest / 2) / longest).max(1) as u32;
    (scale(width), scale(height))
}

/// Measure the same alpha bounds as libimage's trim_and_scale. An ICO
/// frame can have a square canvas containing a very wide or tall logo.
pub fn bounds(pixels: &[u32], width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    if width == 0 || (width as usize).checked_mul(height as usize)? != pixels.len() {
        return None;
    }
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (y, row) in pixels.chunks_exact(width as usize).enumerate() {
        if let Some(first) = row.iter().position(|p| *p >> 24 != 0) {
            left = left.min(first as u32);
            top = top.min(y as u32);
            right = right.max(row.iter().rposition(|p| *p >> 24 != 0)? as u32 + 1);
            bottom = y as u32 + 1;
        }
    }
    if bottom == 0 {
        return None;
    }
    Some((left, top, right - left, bottom - top))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content_size(p: &[u32], w: u32, h: u32) -> Option<(u32,u32)> {
        bounds(p,w,h).map(|(_,_,w,h)| (w,h))
    }

    #[test]
    fn asymmetric_transparent_padding_is_not_part_of_the_aspect_ratio() {
        let mut pixels = [0x00ffffff; 10 * 10];
        for row in 2..6 {
            pixels[row * 10 + 1..row * 10 + 9].fill(0xff336699);
        }
        let (w, h) = content_size(&pixels, 10, 10).unwrap();
        assert_eq!((w, h), (8, 4));
        for size in [20, 42, 64, 144] {
            assert_eq!(fit(w, h, size), (size, size / 2));
            assert_eq!(fit(h, w, size), (size / 2, size));
        }
    }

    #[test]
    fn square_and_thin_artwork_remain_visible() {
        assert_eq!(fit(256, 256, 47), (47, 47));
        assert_eq!(fit(1, 1000, 42), (1, 42));
        assert_eq!(fit(5, 2, 41), (41, 16));
        assert_eq!(content_size(&[0x01abcdef], 1, 1), Some((1, 1)));
        assert_eq!(content_size(&[0x00ffffff], 1, 1), None);
        assert_eq!(content_size(&[0], 1, 2), None);
    }
}
