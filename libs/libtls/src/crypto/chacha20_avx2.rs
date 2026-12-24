//! ChaCha20 with AVX2: eight blocks at once, one word of each per register.

use core::arch::x86_64::*;

const BYTES: usize = 512;

/// Whole groups of eight blocks. Returns how many bytes are done. The caller
/// has checked the CPU.
#[target_feature(enable = "avx2")]
pub(super) unsafe fn crypt(state: &[u32; 16], data: &mut [u8]) -> usize {
    let by16 = _mm256_broadcastsi128_si256(_mm_set_epi8(13, 12, 15, 14, 9, 8, 11, 10, 5, 4, 7, 6, 1, 0, 3, 2));
    let by8 = _mm256_broadcastsi128_si256(_mm_set_epi8(14, 13, 12, 15, 10, 9, 8, 11, 6, 5, 4, 7, 2, 1, 0, 3));
    let mut first: [__m256i; 16] = core::array::from_fn(|i| _mm256_set1_epi32(state[i] as i32));
    first[12] = _mm256_add_epi32(first[12], _mm256_set_epi32(7, 6, 5, 4, 3, 2, 1, 0));
    let mut done = 0;
    for chunk in data.chunks_exact_mut(BYTES) {
        let mut s = first;
        macro_rules! quarter {
            ($a:literal $b:literal $c:literal $d:literal) => {
                s[$a] = _mm256_add_epi32(s[$a], s[$b]);
                s[$d] = _mm256_shuffle_epi8(_mm256_xor_si256(s[$d], s[$a]), by16);
                s[$c] = _mm256_add_epi32(s[$c], s[$d]);
                let t = _mm256_xor_si256(s[$b], s[$c]);
                s[$b] = _mm256_or_si256(_mm256_slli_epi32(t, 12), _mm256_srli_epi32(t, 20));
                s[$a] = _mm256_add_epi32(s[$a], s[$b]);
                s[$d] = _mm256_shuffle_epi8(_mm256_xor_si256(s[$d], s[$a]), by8);
                s[$c] = _mm256_add_epi32(s[$c], s[$d]);
                let t = _mm256_xor_si256(s[$b], s[$c]);
                s[$b] = _mm256_or_si256(_mm256_slli_epi32(t, 7), _mm256_srli_epi32(t, 25));
            };
        }
        for _ in 0..10 {
            quarter!(0 4 8 12);
            quarter!(1 5 9 13);
            quarter!(2 6 10 14);
            quarter!(3 7 11 15);
            quarter!(0 5 10 15);
            quarter!(1 6 11 12);
            quarter!(2 7 8 13);
            quarter!(3 4 9 14);
        }
        for (row, start) in s.iter_mut().zip(&first) {
            *row = _mm256_add_epi32(*row, *start);
        }
        first[12] = _mm256_add_epi32(first[12], _mm256_set1_epi32(8));
        // Rows of words become blocks: eight words of a block per register.
        for half in 0..2 {
            let r = &s[half * 8..];
            let low = |i: usize| _mm256_unpacklo_epi32(r[i], r[i + 1]);
            let high = |i: usize| _mm256_unpackhi_epi32(r[i], r[i + 1]);
            let four = |i: usize| {
                [
                    _mm256_unpacklo_epi64(low(i), low(i + 2)),
                    _mm256_unpackhi_epi64(low(i), low(i + 2)),
                    _mm256_unpacklo_epi64(high(i), high(i + 2)),
                    _mm256_unpackhi_epi64(high(i), high(i + 2)),
                ]
            };
            let (a, b) = (four(0), four(4));
            for i in 0..4 {
                for (block, stream) in [
                    (i, _mm256_permute2x128_si256(a[i], b[i], 0x20)),
                    (i + 4, _mm256_permute2x128_si256(a[i], b[i], 0x31)),
                ] {
                    let out = chunk.as_mut_ptr().add(block * 64 + half * 32).cast::<__m256i>();
                    _mm256_storeu_si256(out, _mm256_xor_si256(_mm256_loadu_si256(out), stream));
                }
            }
        }
        done += BYTES;
    }
    done
}
