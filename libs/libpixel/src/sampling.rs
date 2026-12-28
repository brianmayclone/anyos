//! Pixel coverage for straight ARGB images. Coordinates are relative to the trimmed image.
//! Use exact area weights on reduction and centre-aligned linear weights on
//! enlargement. Interpolate premultiplied colours, then return straight ARGB.
#[derive(Clone, Copy)]
pub struct Span {
    first: u32,
    last: u32,
    left: u32,
    right: u32,
    unit: u32,
}

impl Span {
    #[inline]
    pub fn new(pos: u32, src: u32, dst: u32) -> Self {
        if src >= dst {
            let start = pos as u64 * src as u64;
            let end = start + src as u64;
            let first = (start / dst as u64) as u32;
            let last = ((end - 1) / dst as u64) as u32;
            Self {
                first,
                last,
                left: dst - (start % dst as u64) as u32,
                right: ((end - 1) % dst as u64) as u32 + 1,
                unit: dst,
            }
        } else {
            Self::linear(pos, src, dst)
        }
    }

    /// Texture sampling at output pixel centres with edge clamping.
    #[inline]
    pub fn linear(pos: u32, src: u32, dst: u32) -> Self {
        let denom = 2 * dst as u64;
        let centre = ((2 * pos as u64 + 1) * src as u64)
            .saturating_sub(dst as u64)
            .min((src as u64 - 1) * denom);
        let first = (centre / denom) as u32;
        let right = (((centre % denom) * 256 + denom / 2) / denom) as u32;
        Self { first, last: first + u32::from(right != 0), left: 256 - right, right, unit: 256 }
    }

    #[inline]
    fn weight(self, i: u32) -> u32 {
        if i == self.first {
            self.left
        } else if i == self.last {
            self.right
        } else {
            self.unit
        }
    }
}

/// Bilinear sample of a verified opaque image. Both spans must come from
/// Span::linear. Each axis sums to 256, so two passes fit in 24 bits
/// per channel. Keep red and blue in separate lanes until final rounding.
#[inline]
pub fn sample_opaque_linear(pixels: &[u32], stride: u32, x: Span, y: Span) -> u32 {
    let horizontal = |row: u32| {
        let start = row as usize * stride as usize;
        let a = pixels[start + x.first as usize] as u64;
        let b = pixels[start + x.last as usize] as u64;
        let rb = |p: u64| ((p & 0xff0000) << 16) | (p & 255);
        let l = x.left as u64;
        let r = x.right as u64;
        (rb(a) * l + rb(b) * r, (a & 0xff00) * l + (b & 0xff00) * r)
    };
    let (top_rb, top_g) = horizontal(y.first);
    let (bottom_rb, bottom_g) = horizontal(y.last);
    let t = y.left as u64;
    let b = y.right as u64;
    let rb = (top_rb * t + bottom_rb * b + 0x8000_0000_8000) >> 16;
    let g = (top_g * t + bottom_g * b + 0x800000) >> 16;
    0xff000000 | ((rb >> 16) as u32 & 0xff0000) | (g as u32 & 0xff00) | (rb as u32 & 255)
}

#[inline]
pub fn sample(pixels: &[u32], stride: u32, x: Span, y: Span) -> u32 {
    if x.first == x.last && y.first == y.last {
        return pixels[(y.first * stride + x.first) as usize];
    }
    let (mut weight, mut alpha, mut red, mut green, mut blue) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for row in y.first..=y.last {
        let wy = y.weight(row) as u64;
        for col in x.first..=x.last {
            let p = pixels[(row * stride + col) as usize];
            let w = wy * x.weight(col) as u64;
            let a = w * (p >> 24) as u64;
            weight += w;
            alpha += a;
            red += a * ((p >> 16) & 255) as u64;
            green += a * ((p >> 8) & 255) as u64;
            blue += a * (p & 255) as u64;
        }
    }
    let a = (alpha + weight / 2) / weight;
    if a == 0 {
        return 0;
    }
    let channel = |v| ((v + alpha / 2) / alpha) as u32;
    (a as u32) << 24 | channel(red) << 16 | channel(green) << 8 | channel(blue)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opaque_linear_matches_alpha_sampler() {
        let pixels = [0xff000000, 0xffffffff, 0xffff0080, 0xff01fe00, 0xff8011aa, 0xff00ffff];
        for width in [2, 3, 5, 256, 513] {
            for j in 0..37 {
                let y = Span::linear(j, 2, 37);
                for i in 0..width {
                    let x = Span::linear(i, 3, width);
                    assert_eq!(sample_opaque_linear(&pixels, 3, x, y), sample(&pixels, 3, x, y));
                }
            }
        }
    }

    #[test]
    fn edges_ignore_rgb_of_transparent_pixels() {
        let src = [0x00ff0000, 0xff0099ff];
        let at = |i, n| sample(&src, 2, Span::new(i, 2, n), Span::new(0, 1, 1));
        assert_eq!(at(0, 1), 0x800099ff);
        assert_eq!(at(1, 3), 0x800099ff);
        assert_eq!(at(2, 3), src[1]);
        assert_eq!(at(0, 2), src[0]);
    }

    #[test]
    fn downsampling_includes_every_source_pixel() {
        let mut src = [0xff000000; 16];
        for i in [0, 2, 8, 10] {
            src[i] = 0xffffffff;
        }
        let axis = Span::new(0, 4, 1);
        assert_eq!(sample(&src, 4, axis, axis), 0xff404040);
        for n in 1..=128 {
            for i in 0..n {
                let s = Span::new(i, 4, n);
                assert!(s.last < 4);
                assert_eq!(sample(&[0x808899aa; 16], 4, s, s), 0x808899aa);
            }
        }
    }
}
