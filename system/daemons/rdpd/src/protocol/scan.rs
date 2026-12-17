//! XMM-only paths. x86_64 anyOS requires SSE2 + FXSR at boot and saves
//! XMM registers with either FXSAVE or XSAVE. Use no AVX/YMM state.
//! SSSE3 is used only when part of the compilation target's ABI.
use super::{Vec, MAX_WIDTH};
#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
use core::arch::x86_64::*;

/// One equality bit per pixel/byte and a zero sentinel word.
#[derive(Default)]
pub(super) struct Matches([u64; MAX_WIDTH / 64 + 1]);

impl Matches {
    /// Each run is a half-open range of matching pairs. For planar RLE
    /// only runs of at least three repeats can use the compact form.
    #[inline]
    pub(super) fn each<const PLANAR: bool>(&self, len: usize, mut visit: impl FnMut(usize, usize)) {
        let mut carry = 0;
        for i in 0..len.div_ceil(64) {
            let w = self.0[i];
            // Enumerate only rising edges. Preserve a repeat that started
            // in the preceding word as continuation, not another run.
            let mut candidates = w & !((w << 1) | carry);
            carry = w >> 63;
            if PLANAR {
                let next = self.0[i + 1];
                candidates &= ((w >> 1) | (next << 63)) & ((w >> 2) | (next << 62));
            }
            while candidates != 0 {
                let bit = candidates.trailing_zeros() as usize;
                candidates &= candidates - 1;
                let start = i * 64 + bit;
                let mut end = start + (w >> bit).trailing_ones() as usize;
                while end % 64 == 0 {
                    let n = self.0[end / 64].trailing_ones() as usize;
                    end += n;
                    if n < 64 {
                        break;
                    }
                }
                visit(start, end);
            }
        }
    }
}

#[inline]
pub(super) fn bytes(row: &[u8]) -> Matches {
    let mut result = Matches::default();
    let mut at = 0;
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    while at + 16 <= row.len() {
        // SAFETY: both unaligned reads are wholly within row. At index zero
        // the first byte is compared to the RDP-defined initial zero.
        let bits = unsafe {
            let p = row.as_ptr().add(at);
            let a = _mm_loadu_si128(p.cast());
            let b = if at == 0 {
                _mm_slli_si128::<1>(a)
            } else {
                _mm_loadu_si128(p.sub(1).cast())
            };
            _mm_movemask_epi8(_mm_cmpeq_epi8(a, b)) as u64
        };
        result.0[at / 64] |= bits << (at % 64);
        at += 16;
    }
    while at < row.len() {
        let prev = if at == 0 { 0 } else { row[at - 1] };
        result.0[at / 64] |= ((row[at] == prev) as u64) << (at % 64);
        at += 1;
    }
    result
}

#[inline]
pub(super) fn pixels(row: &[u32]) -> Matches {
    let mut result = Matches::default();
    let mut at = 0;
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    while at + 16 <= row.len() {
        // SAFETY: four groups of four pixels. The shifted read is either
        // inside the same row, or synthesized by shifting the first group.
        let bits = unsafe {
            let p = row.as_ptr().add(at);
            let eq = |n: usize| {
                let a = _mm_loadu_si128(p.add(n).cast());
                let b = if n == 0 && at == 0 {
                    _mm_slli_si128::<4>(a)
                } else {
                    _mm_loadu_si128(p.add(n).sub(1).cast())
                };
                _mm_cmpeq_epi32(a, b)
            };
            let lo = _mm_packs_epi32(eq(0), eq(4));
            let hi = _mm_packs_epi32(eq(8), eq(12));
            _mm_movemask_epi8(_mm_packs_epi16(lo, hi)) as u64
        };
        result.0[at / 64] |= bits << (at % 64);
        at += 16;
    }
    while at < row.len() {
        if at > 0 && row[at] == row[at - 1] {
            result.0[at / 64] |= 1 << (at % 64);
        }
        at += 1;
    }
    result.0[0] &= !1;
    result
}

/// Pack 16 XRGB words into 48 BGR bytes. A generic build keeps using the
/// portable loop for the full input, including architectures without XMM.
#[inline]
pub(super) fn bgr(out: &mut Vec<u8>, row: &[u32]) {
    #[cfg(not(all(target_arch = "x86_64", target_feature = "ssse3")))]
    let at = 0;
    #[cfg(all(target_arch = "x86_64", target_feature = "ssse3"))]
    let mut at = 0;
    #[cfg(all(target_arch = "x86_64", target_feature = "ssse3"))]
    if row.len() >= 16 {
        let n = row.len() & !15;
        let old = out.len();
        out.reserve(n * 3);
        // SAFETY: SSSE3 is enabled by the target. For every complete block
        // read exactly 64 bytes, write 48 into spare capacity, and publish
        // only those fully initialized bytes after all stores.
        unsafe {
            let mask = _mm_setr_epi8(0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14, -1, -1, -1, -1);
            while at < n {
                let p = row.as_ptr().add(at);
                let packed = |off| _mm_shuffle_epi8(_mm_loadu_si128(p.add(off).cast()), mask);
                let (a, b, c, d) = (packed(0), packed(4), packed(8), packed(12));
                let dst = out.as_mut_ptr().add(old + at * 3);
                _mm_storeu_si128(dst.cast(), _mm_or_si128(a, _mm_slli_si128::<12>(b)));
                _mm_storeu_si128(
                    dst.add(16).cast(),
                    _mm_or_si128(_mm_srli_si128::<4>(b), _mm_slli_si128::<8>(c)),
                );
                _mm_storeu_si128(
                    dst.add(32).cast(),
                    _mm_or_si128(_mm_srli_si128::<8>(c), _mm_slli_si128::<4>(d)),
                );
                at += 16;
            }
            out.set_len(old + n * 3);
        }
    }
    for p in &row[at..] {
        out.extend_from_slice(&p.to_le_bytes()[..3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_scan_and_pack_with_unaligned_tails() {
        let mut state = 0xa11ce5u32;
        let mut row = [0u32; MAX_WIDTH + 4];
        for pattern in [0, 1, 2, 3, 4, 8, 15, 16, 31, 32, 47, 63, 64, 127, 255] {
            for i in 0..row.len() {
                if pattern != 0 && i % pattern == 0 {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                }
                row[i] = if pattern == 0 { 0 } else { state };
            }
            for n in 1..=MAX_WIDTH {
                let offset = n % 4;
                let rgb = &row[offset..offset + n];
                let plane: Vec<u8> = rgb.iter().map(|p| *p as u8).collect();
                let mut packed = alloc::vec![0x5a];
                bgr(&mut packed, rgb);
                assert_eq!(packed[0], 0x5a);
                assert_eq!(packed.len(), 1 + 3 * n);
                for (p, triple) in rgb.iter().zip(packed[1..].chunks_exact(3)) {
                    assert_eq!(&p.to_le_bytes()[..3], triple);
                }
                for planar in [false, true] {
                    let mut expected = Vec::new();
                    let mut i = 0;
                    while i < n {
                        let same = |j: usize| {
                            if planar {
                                plane[j] == if j == 0 { 0 } else { plane[j - 1] }
                            } else {
                                j > 0 && rgb[j] == rgb[j - 1]
                            }
                        };
                        if !same(i) {
                            i += 1;
                            continue;
                        }
                        let start = i;
                        while i < n && same(i) {
                            i += 1;
                        }
                        if !planar || i - start >= 3 {
                            expected.push((start, i));
                        }
                    }
                    let mut actual = Vec::new();
                    if planar {
                        bytes(&plane).each::<true>(n, |a, b| actual.push((a, b)));
                    } else {
                        pixels(rgb).each::<false>(n, |a, b| actual.push((a, b)));
                    }
                    assert_eq!(
                        actual, expected,
                        "pattern={pattern}, n={n}, planar={planar}"
                    );
                }
            }
        }
    }
}
