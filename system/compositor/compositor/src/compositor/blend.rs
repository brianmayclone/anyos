//! Color blending.
//!
//! Performance-critical: all hot-path divisions replaced with `div255()`
//! bit trick (exact for 0..=65025, which covers all 255*255 products).

use alloc::vec;
use alloc::vec::Vec;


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

/// Scale the alpha of straight pixels, for layers that fade in or out.
#[inline]
pub(crate) fn fade(pixel: u32, opacity: u32) -> u32 {
    (pixel & 0x00ff_ffff) | div255((pixel >> 24) * opacity) << 24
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
