//! Color blending, blur, and shadow cache computation.
//!
//! Performance-critical: all hot-path divisions replaced with `div255()`
//! bit trick (exact for 0..=65025, which covers all 255*255 products).

use alloc::vec;
use alloc::vec::Vec;

use super::layer::{shadow_spread, ShadowCache, SHADOW_ALPHA_FOCUSED, SHADOW_ALPHA_UNFOCUSED};

/// Fast exact division by 255 using bit manipulation.
/// Exact for all x in 0..=65025 (255*255), which covers every possible
/// product in alpha blending (channel * alpha where both are 0-255).
#[inline(always)]
pub(crate) fn div255(x: u32) -> u32 {
    (x + 1 + (x >> 8)) >> 8
}

/// Alpha-blend src over dst (both ARGB8888). Division-free.
#[inline]
pub fn alpha_blend(src: u32, dst: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 0 {
        return dst;
    }
    if sa >= 255 {
        return src;
    }
    let inv = 255 - sa;
    let r = div255(((src >> 16) & 0xFF) * sa + ((dst >> 16) & 0xFF) * inv);
    let g = div255(((src >> 8) & 0xFF) * sa + ((dst >> 8) & 0xFF) * inv);
    let b = div255((src & 0xFF) * sa + (dst & 0xFF) * inv);
    let a = sa + div255(((dst >> 24) & 0xFF) * inv);
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Blend straight-alpha pixels with the same truncation as alpha_blend,
/// including a potentially translucent destination. On x86-64, SSE2 is a
/// baseline userspace feature. Keep unaligned rows and tails in bounds.
#[inline]
pub(super) fn blend_row(src: &[u32], dst: &mut [u32]) {
    debug_assert_eq!(src.len(), dst.len());
    let mut i = 0;
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    unsafe {
        use core::arch::x86_64::*;

        // Each half-vector holds two BGRA pixels in 16-bit lanes. Replicate
        // their alpha and set the input A channel to 255 for source-over.
        #[inline(always)]
        unsafe fn pair(s: __m128i, d: __m128i) -> __m128i {
            let a = _mm_shufflehi_epi16::<255>(_mm_shufflelo_epi16::<255>(s));
            let inv = _mm_sub_epi16(_mm_set1_epi16(255), a);
            let rgb = _mm_or_si128(s, _mm_set1_epi64x(255 << 48));
            let sum = _mm_add_epi16(_mm_mullo_epi16(rgb, a), _mm_mullo_epi16(d, inv));
            // Maximum 65025 + 254 + 1 fits unsigned 16-bit lanes.
            let biased = _mm_add_epi16(sum, _mm_set1_epi16(1));
            _mm_srli_epi16::<8>(_mm_add_epi16(biased, _mm_srli_epi16::<8>(sum)))
        }

        let zero = _mm_setzero_si128();
        let ones = _mm_set1_epi8(-1);
        while i + 4 <= src.len().min(dst.len()) {
            let s = _mm_loadu_si128(src.as_ptr().add(i).cast());
            let to = dst.as_mut_ptr().add(i).cast();
            if _mm_movemask_epi8(_mm_cmpeq_epi8(s, ones)) & 0x8888 == 0x8888 {
                _mm_storeu_si128(to, s);
            } else if _mm_movemask_epi8(_mm_cmpeq_epi8(s, zero)) & 0x8888 != 0x8888 {
                let d = _mm_loadu_si128(to);
                let lo = pair(_mm_unpacklo_epi8(s, zero), _mm_unpacklo_epi8(d, zero));
                let hi = pair(_mm_unpackhi_epi8(s, zero), _mm_unpackhi_epi8(d, zero));
                _mm_storeu_si128(to, _mm_packus_epi16(lo, hi));
            }
            i += 4;
        }
    }
    for (s, d) in src[i..].iter().zip(&mut dst[i..]) {
        *d = alpha_blend(*s, *d);
    }
}

/// Blend a pure-black shadow (R=G=B=0) with alpha onto dst. Division-free.
/// Specialized fast path: skips source RGB extraction (always 0).
#[inline(always)]
pub(crate) fn shadow_blend(alpha: u32, dst: u32) -> u32 {
    if alpha == 0 {
        return dst;
    }
    let inv = 255 - alpha;
    let r = div255(((dst >> 16) & 0xFF) * inv);
    let g = div255(((dst >> 8) & 0xFF) * inv);
    let b = div255((dst & 0xFF) * inv);
    let a = alpha + div255(((dst >> 24) & 0xFF) * inv);
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Integer square root (for u32).
#[inline]
pub(crate) fn isqrt_u32(n: u32) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// Signed distance from point (px,py) to a rounded rectangle.
/// Returns negative values inside, positive outside, 0 on the edge.
/// Uses integer arithmetic (no floating point).
#[inline]
pub(crate) fn rounded_rect_sdf(
    px: i32,
    py: i32,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    r: i32,
) -> i32 {
    // Clamp r to half the smallest dimension
    let r = r.min(rw / 2).min(rh / 2).max(0);

    // Distance from point to the inner rect (shrunk by radius)
    let inner_x0 = rx + r;
    let inner_y0 = ry + r;
    let inner_x1 = rx + rw - r;
    let inner_y1 = ry + rh - r;

    // Compute distance to the inner rect
    let dx = if px < inner_x0 {
        inner_x0 - px
    } else if px >= inner_x1 {
        px - inner_x1 + 1
    } else {
        0
    };
    let dy = if py < inner_y0 {
        inner_y0 - py
    } else if py >= inner_y1 {
        py - inner_y1 + 1
    } else {
        0
    };

    if dx == 0 && dy == 0 {
        // Inside the inner rect — compute distance to edge (negative)
        let to_left = px - rx;
        let to_right = rx + rw - 1 - px;
        let to_top = py - ry;
        let to_bottom = ry + rh - 1 - py;
        let min_edge = to_left.min(to_right).min(to_top).min(to_bottom);
        -min_edge
    } else if dx > 0 && dy > 0 {
        // In a corner region — use Euclidean distance to corner
        isqrt_u32((dx * dx + dy * dy) as u32) as i32 - r
    } else {
        // Along an edge — simple distance
        let d = dx.max(dy);
        d - r
    }
}

/// Pre-compute shadow alpha values for a layer of given dimensions.
/// Produces two pre-baked alpha arrays (focused + unfocused) so the per-pixel
/// `div255(cache_a * base_alpha)` is eliminated at render time.
pub(crate) fn compute_shadow_cache(layer_w: u32, layer_h: u32) -> ShadowCache {
    let spread = shadow_spread();
    let lw = layer_w as i32;
    let lh = layer_h as i32;
    let corner_r = super::corners::radius().min(layer_w / 2).min(layer_h / 2) as i32;
    let s = spread as u32;

    let cache_w = (lw + spread * 2) as u32;
    let cache_h = (lh + spread * 2) as u32;
    let pixel_count = (cache_w * cache_h) as usize;
    let mut focused_alphas = vec![0u8; pixel_count];
    let mut unfocused_alphas = vec![0u8; pixel_count];

    // The virtual layer starts at (spread, spread) within the cache bitmap
    let lx = spread;
    let ly = spread;

    let focus_base = SHADOW_ALPHA_FOCUSED;
    let unfocus_base = SHADOW_ALPHA_UNFOCUSED;

    for row in 0..cache_h {
        let py = row as i32;
        for col in 0..cache_w {
            let px = col as i32;

            let dist = rounded_rect_sdf(px, py, lx, ly, lw, lh, corner_r);

            if dist >= spread {
                continue;
            }

            let norm_a = if dist <= 0 {
                255u32
            } else {
                let t = dist as u32;
                let inv = s - t;
                ((255 * inv * inv) / (s * s)).min(255)
            };

            if norm_a > 0 {
                let idx = (row * cache_w + col) as usize;
                focused_alphas[idx] = div255(norm_a * focus_base).min(255) as u8;
                unfocused_alphas[idx] = div255(norm_a * unfocus_base).min(255) as u8;
            }
        }
    }

    ShadowCache {
        focused_alphas,
        unfocused_alphas,
        cache_w,
        cache_h,
        layer_w,
        layer_h,
    }
}

/// Fast two-pass (H+V) box blur on a rectangular region of a pixel buffer.
/// `passes` iterations: 1=box, 2=triangle, 3~=gaussian.
/// `temp` is a reusable scratch buffer (avoids per-call heap allocation).
pub(crate) fn blur_back_buffer_region(
    bb: &mut [u32],
    fb_w: u32,
    fb_h: u32,
    rx: i32,
    ry: i32,
    rw: u32,
    rh: u32,
    radius: u32,
    passes: u32,
    temp: &mut Vec<u32>,
) {
    if rw == 0 || rh == 0 || radius == 0 || passes == 0 {
        return;
    }
    let x0 = rx.max(0) as usize;
    let y0 = ry.max(0) as usize;
    let x1 = ((rx + rw as i32) as usize).min(fb_w as usize);
    let y1 = ((ry + rh as i32) as usize).min(fb_h as usize);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let w = x1 - x0;
    let h = y1 - y0;
    let stride = fb_w as usize;
    let max_dim = w.max(h);
    let r = (radius as usize).min(max_dim);
    let kernel = (2 * r + 1) as u64;
    // At 16 fractional bits a wide kernel can turn a uniform 255
    // into 256 and spill into another channel. At 40 bits the reciprocal
    // error is less than 1/kernel for any 8-bit sum up to 32769 samples.
    let reciprocal = (1u64 << 40).div_ceil(kernel);
    let average = |sum: u32| ((u64::from(sum) * reciprocal) >> 40) as u32;

    if temp.len() < max_dim {
        temp.resize(max_dim, 0);
    }

    for _ in 0..passes {
        // Horizontal pass
        for row in y0..y1 {
            let row_off = row * stride;
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for i in 0..=(2 * r) {
                let sx = (x0 as i32 + i as i32 - r as i32)
                    .max(0)
                    .min(fb_w as i32 - 1) as usize;
                let px = bb[row_off + sx];
                sr += (px >> 16) & 0xFF;
                sg += (px >> 8) & 0xFF;
                sb += px & 0xFF;
            }
            for col in 0..w {
                let cx = x0 + col;
                temp[col] = 0xFF000000
                    | (average(sr) << 16)
                    | (average(sg) << 8)
                    | average(sb);
                let add_x = (cx as i32 + r as i32 + 1).min(fb_w as i32 - 1).max(0) as usize;
                let rem_x = (cx as i32 - r as i32).max(0).min(fb_w as i32 - 1) as usize;
                let add_px = bb[row_off + add_x];
                let rem_px = bb[row_off + rem_x];
                sr = sr + ((add_px >> 16) & 0xFF) - ((rem_px >> 16) & 0xFF);
                sg = sg + ((add_px >> 8) & 0xFF) - ((rem_px >> 8) & 0xFF);
                sb = sb + (add_px & 0xFF) - (rem_px & 0xFF);
            }
            for col in 0..w {
                bb[row_off + x0 + col] = temp[col];
            }
        }
        // Vertical pass
        for col in x0..x1 {
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for i in 0..=(2 * r) {
                let sy = (y0 as i32 + i as i32 - r as i32)
                    .max(0)
                    .min(fb_h as i32 - 1) as usize;
                let px = bb[sy * stride + col];
                sr += (px >> 16) & 0xFF;
                sg += (px >> 8) & 0xFF;
                sb += px & 0xFF;
            }
            for row in 0..h {
                let cy = y0 + row;
                temp[row] = 0xFF000000
                    | (average(sr) << 16)
                    | (average(sg) << 8)
                    | average(sb);
                let add_y = (cy as i32 + r as i32 + 1).min(fb_h as i32 - 1).max(0) as usize;
                let rem_y = (cy as i32 - r as i32).max(0).min(fb_h as i32 - 1) as usize;
                let add_px = bb[add_y * stride + col];
                let rem_px = bb[rem_y * stride + col];
                sr = sr + ((add_px >> 16) & 0xFF) - ((rem_px >> 16) & 0xFF);
                sg = sg + ((add_px >> 8) & 0xFF) - ((rem_px >> 8) & 0xFF);
                sb = sb + (add_px & 0xFF) - (rem_px & 0xFF);
            }
            for row in 0..h {
                bb[(y0 + row) * stride + col] = temp[row];
            }
        }
    }
}

#[test]
fn vector_blending_matches_every_alpha_pair_and_unaligned_tails() {
    // All source and destination alpha combinations, varied RGB, including
    // 0/255 and unaligned starts. Leave sentinels on both sides of the row.
    for offset in 0..4 {
        let n = 65536 + offset;
        let mut src = vec![0x77777777; n + 4];
        let mut dst = vec![0x88888888; n + 4];
        for i in 0..n {
            let a = i as u32 & 255;
            let b = i as u32 >> 8 & 255;
            src[offset + i] = a << 24 | b << 16 | 0xff00 | (255 - a);
            dst[3 - offset + i] = b << 24 | a << 16 | b;
        }
        let mut expected = dst.clone();
        let from = &src[offset..offset + n];
        for (i, &s) in from.iter().enumerate() {
            let d = &mut expected[3 - offset + i];
            *d = alpha_blend(s, *d);
        }
        blend_row(from, &mut dst[3 - offset..3 - offset + n]);
        assert!(dst == expected);
    }
}
