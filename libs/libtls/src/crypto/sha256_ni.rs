//! SHA-256 with the SHA instructions of the processor.

use core::arch::x86_64::*;
use core::sync::atomic::{AtomicU8, Ordering};

static FOUND: AtomicU8 = AtomicU8::new(0);

// Newer compilers call CPUID safe.
#[allow(unused_unsafe)]
pub(super) fn available() -> bool {
    match FOUND.load(Ordering::Relaxed) {
        0 => {
            let (sse, needed) = (unsafe { __cpuid(1) }.ecx, 1 << 9 | 1 << 19);
            let found = sse & needed == needed
                && unsafe { __cpuid(0) }.eax >= 7
                && unsafe { __cpuid_count(7, 0) }.ebx & 1 << 29 != 0;
            FOUND.store(1 + found as u8, Ordering::Relaxed);
            found
        }
        found => found == 2,
    }
}

/// The length of `blocks` is a multiple of 64. The caller has checked the CPU.
#[target_feature(enable = "sha,ssse3,sse4.1")]
pub(super) unsafe fn compress(state: &mut [u32; 8], blocks: &[u8], k: &[u32; 64]) {
    let order = _mm_set_epi64x(0x0c0d0e0f_08090a0b, 0x04050607_00010203);
    // The instructions want the words as ABEF and CDGH.
    let dcba = _mm_loadu_si128(state.as_ptr().cast());
    let hgfe = _mm_loadu_si128(state.as_ptr().add(4).cast());
    let cdab = _mm_shuffle_epi32(dcba, 0xB1);
    let efgh = _mm_shuffle_epi32(hgfe, 0x1B);
    let mut abef = _mm_alignr_epi8(cdab, efgh, 8);
    let mut cdgh = _mm_blend_epi16(efgh, cdab, 0xF0);
    for block in blocks.chunks_exact(64) {
        let (old_abef, old_cdgh) = (abef, cdgh);
        let mut w: [__m128i; 4] = core::array::from_fn(|i| {
            _mm_shuffle_epi8(_mm_loadu_si128(block.as_ptr().add(i * 16).cast()), order)
        });
        for i in 0..16 {
            if i >= 4 {
                let (a, b, c, d) = (w[i % 4], w[(i + 1) % 4], w[(i + 2) % 4], w[(i + 3) % 4]);
                let sum = _mm_add_epi32(_mm_sha256msg1_epu32(a, b), _mm_alignr_epi8(d, c, 4));
                w[i % 4] = _mm_sha256msg2_epu32(sum, d);
            }
            let sum = _mm_add_epi32(w[i % 4], _mm_loadu_si128(k.as_ptr().add(i * 4).cast()));
            cdgh = _mm_sha256rnds2_epu32(cdgh, abef, sum);
            abef = _mm_sha256rnds2_epu32(abef, cdgh, _mm_shuffle_epi32(sum, 0x0E));
        }
        abef = _mm_add_epi32(abef, old_abef);
        cdgh = _mm_add_epi32(cdgh, old_cdgh);
    }
    let feba = _mm_shuffle_epi32(abef, 0x1B);
    let dchg = _mm_shuffle_epi32(cdgh, 0xB1);
    _mm_storeu_si128(state.as_mut_ptr().cast(), _mm_blend_epi16(feba, dchg, 0xF0));
    _mm_storeu_si128(state.as_mut_ptr().add(4).cast(), _mm_alignr_epi8(dchg, feba, 8));
}
