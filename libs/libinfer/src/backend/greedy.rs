//! Greedy-only Q8_0 output projection. Rank eight vocabulary rows at once,
//! then evaluate every possible winner with the original FP32 kernel.
//! Hidden states, the public GEMV interface and GPU verification stay FP32.

use super::{f16_to_f32, Backend};
use alloc::vec::Vec;
use core::arch::x86_64::*;

const LANES: usize = 8;
const GROUP: usize = LANES * 34;
const MAX_COLS: usize = 1024;
const MAX_PACKED: usize = 64 << 20;

pub(crate) struct Greedy<'a> {
    source: &'a [u8],
    data: Vec<u8>,
    max_scale: f32,
    cols: usize,
}

impl<'a> Greedy<'a> {
    pub(crate) fn prepare(w: &'a [u8], cols: usize, rows: usize) -> Option<Self> {
        if !super::Cpu::detect().avx2_fma_f16c
            || !(32..=MAX_COLS).contains(&cols)
            || cols % 32 != 0
            || rows < 4096
            || rows % LANES != 0
            || w.len() > MAX_PACKED
            || rows.checked_mul(cols / 32 * 34)? != w.len()
        {
            return None;
        }
        let mut data = Vec::new();
        data.try_reserve_exact(w.len()).ok()?;
        data.resize(w.len(), 0u8);
        let blocks = cols / 32;
        let mut max_scale = 0u16;
        // Each group starts with eight binary16 scales followed by
        // sixteen pairs of coefficients interleaved across eight rows.
        for (src, dst) in w
            .chunks_exact(blocks * GROUP)
            .zip(data.chunks_exact_mut(blocks * GROUP))
        {
            for (b, group) in dst.chunks_exact_mut(GROUP).enumerate() {
                for lane in 0..LANES {
                    let start = (lane * blocks + b) * 34;
                    let block = &src[start..start + 34];
                    max_scale = max_scale.max(u16::from_le_bytes([block[0], block[1]]) & 0x7fff);
                    for (i, pair) in block.chunks_exact(2).enumerate() {
                        let j = 2 * (i * LANES + lane);
                        group[j..j + 2].copy_from_slice(pair);
                    }
                }
            }
        }
        let max_scale = f16_to_f32(max_scale);
        max_scale.is_finite().then_some(Self {
            source: w,
            data,
            max_scale,
            cols,
        })
    }

    pub(crate) fn project(&self, backend: &mut Backend<'_>, x: &[f32], dst: &mut [f32]) {
        assert_eq!(x.len(), self.cols);
        assert_eq!(dst.len(), self.source.len() / (self.cols / 32 * 34));
        if !backend.cpu.avx2_fma_f16c {
            return backend.gemv_q8(self.source, x, dst);
        }
        // SAFETY: the CPU backend selected AVX2/FMA/F16C after checking OS
        // support. Both dimensions and the complete row layout were checked.
        let rank = |x: &[f32], dst: &mut [f32]| unsafe { self.rank(x, dst) };
        #[cfg(all(feature = "gpu", target_os = "none"))]
        if backend.gpu.dispatch(
            backend._weights,
            libgpu::compute::Format::Q8_0,
            self.source,
            x,
            dst,
            1,
            |x, dst, verify| {
                if verify {
                    unsafe { (backend.cpu.q8)(self.source, x, dst) }
                } else {
                    rank(x, dst);
                }
            },
        ) {
            return;
        }
        rank(x, dst);
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    unsafe fn rank(&self, x: &[f32], dst: &mut [f32]) {
        let max = x.iter().map(|f| f.abs()).fold(0.0f32, f32::max);
        let exponent = max.to_bits() >> 23;
        if !(63..=191).contains(&exponent) || x.iter().any(|f| !f.is_finite()) {
            return super::x86::q8_avx(self.source, x, dst);
        }
        // Exact power-of-two step. Truncation yields |q| < 2^15 and
        // |q * step - x| < step. Bound the exponent to avoid overflow
        // and underflow even at the extremes of finite binary16 scales.
        let step = f32::from_bits((exponent - 14) << 23);
        let factor = 1. / step;
        let mut q = [0i16; MAX_COLS];
        for (out, &f) in q.iter_mut().zip(x) {
            *out = (f * factor) as i16;
        }
        let stride = self.cols / 32 * 34;
        let mut maxima = _mm256_set1_ps(f32::NEG_INFINITY);
        for (out, row) in dst
            .chunks_exact_mut(LANES)
            .zip(self.data.chunks_exact(LANES * stride))
        {
            let mut acc = _mm256_setzero_ps();
            for (block, values) in row.chunks_exact(GROUP).zip(q.chunks_exact(32)) {
                let scale = _mm256_cvtph_ps(_mm_loadu_si128(block.as_ptr().cast()));
                let mut sums = [_mm256_setzero_si256(); 4];
                // 32 products of i8 and i16 fit in one signed i32.
                for c in 0..16 {
                    let pair = values.as_ptr().add(c * 2).cast::<i32>().read_unaligned();
                    let b = _mm_loadu_si128(block.as_ptr().add(16 + c * 16).cast());
                    let product =
                        _mm256_madd_epi16(_mm256_cvtepi8_epi16(b), _mm256_set1_epi32(pair));
                    sums[c % 4] = _mm256_add_epi32(sums[c % 4], product);
                }
                let sum = _mm256_add_epi32(
                    _mm256_add_epi32(sums[0], sums[1]),
                    _mm256_add_epi32(sums[2], sums[3]),
                );
                acc = _mm256_fmadd_ps(_mm256_cvtepi32_ps(sum), scale, acc);
            }
            let scores = _mm256_mul_ps(acc, _mm256_set1_ps(step));
            _mm256_storeu_ps(out.as_mut_ptr(), scores);
            maxima = _mm256_max_ps(maxima, scores);
        }
        let mut lanes = [0f32; LANES];
        _mm256_storeu_ps(lanes.as_mut_ptr(), maxima);
        let best = lanes.into_iter().fold(f32::NEG_INFINITY, f32::max);
        // U = cols * 128 * max_scale * step bounds the quantization
        // error by the triangle inequality. The FP32 computation has
        // at most 32 FMAs plus 6 rounding steps per term. Its error
        // relative to U is bounded by 32768 * gamma(38) < 0.08
        // (unit roundoff 2^-24). The integer pass has at most 33 such
        // steps. An 8U window covers both sides and cutoff rounding.
        // Recompute in row order so an exact tie keeps the first token.
        let cutoff = best - step * self.max_scale * 128. * self.cols as f32 * 8.;
        for (i, val) in dst.iter_mut().enumerate() {
            if *val >= cutoff {
                super::x86::q8_avx(
                    &self.source[i * stride..(i + 1) * stride],
                    x,
                    core::slice::from_mut(val),
                );
            }
        }
    }
}
