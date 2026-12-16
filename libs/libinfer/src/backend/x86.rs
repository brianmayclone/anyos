//! x86-64 projections. Dispatch once at model creation. Keep multiple sums
//! in flight and reduce once per row, including across Q8_0 blocks.
use super::{f16_to_f32, Cpu};
use core::arch::x86_64::*;

pub(super) fn detect() -> Cpu {
    let flags = __cpuid(1).ecx;
    // AVX2 in CPUID alone is insufficient. The OS must preserve YMM state
    // across thread switches. XGETBV itself needs OSXSAVE.
    const REQUIRED: u32 = (1 << 12) | (1 << 27) | (1 << 28) | (1 << 29);
    if flags & REQUIRED == REQUIRED
        && unsafe { _xgetbv(0) } & 6 == 6
        && __cpuid(0).eax >= 7
        && __cpuid_count(7, 0).ebx & (1 << 5) != 0
    {
        AVX2
    } else if flags & (1 << 19) != 0 {
        SSE41
    } else {
        Cpu {
            name: "CPU SSE2 + scalar Q8",
            f32: f32_sse,
            ..Cpu::SCALAR
        }
    }
}

pub(super) const SSE41: Cpu = Cpu {
    name: "CPU SSE4.1",
    f32: f32_sse,
    q8: q8_sse,
    avx2_fma_f16c: false,
    swiglu: swiglu_sse,
};
pub(super) const AVX2: Cpu = Cpu {
    name: "CPU AVX2/FMA",
    f32: f32_avx,
    q8: q8_avx,
    avx2_fma_f16c: true,
    swiglu: swiglu_avx,
};

#[inline(always)]
unsafe fn reduce(a: __m128) -> f32 {
    let t = _mm_add_ps(a, _mm_movehl_ps(a, a));
    _mm_cvtss_f32(_mm_add_ss(t, _mm_shuffle_ps::<0x55>(t, t)))
}

unsafe fn f32_sse(weights: &[f32], x: &[f32], dst: &mut [f32]) {
    let end = x.len() / 16 * 16;
    for (out, row) in dst.iter_mut().zip(weights.chunks_exact(x.len())) {
        let mut acc = [_mm_setzero_ps(); 4];
        for i in (0..end).step_by(16) {
            for j in 0..4 {
                let w = _mm_loadu_ps(row.as_ptr().add(i + j * 4));
                let v = _mm_loadu_ps(x.as_ptr().add(i + j * 4));
                acc[j] = _mm_add_ps(acc[j], _mm_mul_ps(w, v));
            }
        }
        let mut sum = reduce(_mm_add_ps(
            _mm_add_ps(acc[0], acc[1]),
            _mm_add_ps(acc[2], acc[3]),
        ));
        for i in end..x.len() {
            sum += row[i] * x[i];
        }
        *out = sum;
    }
}

#[target_feature(enable = "sse4.1")]
unsafe fn q8_sse(weights: &[u8], x: &[f32], dst: &mut [f32]) {
    for (out, row) in dst.iter_mut().zip(weights.chunks_exact(x.len() / 32 * 34)) {
        let mut acc = _mm_setzero_ps();
        for (block, values) in row.chunks_exact(34).zip(x.chunks_exact(32)) {
            let scale = _mm_set1_ps(f16_to_f32(u16::from_le_bytes([block[0], block[1]])));
            // Accumulate the entire block before multiplying by its
            // common scale. This saves three multiplies per 32 weights.
            let products = |k: usize| {
                let b = _mm_loadu_si32(block.as_ptr().add(2 + k * 4));
                let w = _mm_cvtepi32_ps(_mm_cvtepi8_epi32(b));
                _mm_mul_ps(w, _mm_loadu_ps(values.as_ptr().add(k * 4)))
            };
            let mut dot = products(0);
            for k in 1..8 {
                dot = _mm_add_ps(dot, products(k));
            }
            acc = _mm_add_ps(acc, _mm_mul_ps(dot, scale));
        }
        *out = reduce(acc);
    }
}

#[target_feature(enable = "avx2,fma,f16c")]
unsafe fn f32_avx(weights: &[f32], x: &[f32], dst: &mut [f32]) {
    let end = x.len() / 32 * 32;
    for (out, row) in dst.iter_mut().zip(weights.chunks_exact(x.len())) {
        let mut acc = [_mm256_setzero_ps(); 4];
        for i in (0..end).step_by(32) {
            for j in 0..4 {
                let w = _mm256_loadu_ps(row.as_ptr().add(i + j * 8));
                let v = _mm256_loadu_ps(x.as_ptr().add(i + j * 8));
                acc[j] = _mm256_fmadd_ps(w, v, acc[j]);
            }
        }
        let t = _mm256_add_ps(_mm256_add_ps(acc[0], acc[1]), _mm256_add_ps(acc[2], acc[3]));
        let mut sum = reduce(_mm_add_ps(
            _mm256_castps256_ps128(t),
            _mm256_extractf128_ps::<1>(t),
        ));
        for i in end..x.len() {
            sum += row[i] * x[i];
        }
        *out = sum;
    }
}

#[target_feature(enable = "avx2,fma,f16c")]
pub(super) unsafe fn q8_avx(weights: &[u8], x: &[f32], dst: &mut [f32]) {
    for (out, row) in dst.iter_mut().zip(weights.chunks_exact(x.len() / 32 * 34)) {
        let mut acc = [_mm256_setzero_ps(); 4];
        for (block, values) in row.chunks_exact(34).zip(x.chunks_exact(32)) {
            let bits = _mm_cvtsi32_si128(u16::from_le_bytes([block[0], block[1]]) as i32);
            let scale = _mm256_broadcastss_ps(_mm_cvtph_ps(bits));
            for j in 0..4 {
                let b = _mm_loadu_si64(block.as_ptr().add(2 + j * 8));
                let w = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(b));
                let v = _mm256_loadu_ps(values.as_ptr().add(j * 8));
                acc[j] = _mm256_fmadd_ps(_mm256_mul_ps(w, v), scale, acc[j]);
            }
        }
        let t = _mm256_add_ps(_mm256_add_ps(acc[0], acc[1]), _mm256_add_ps(acc[2], acc[3]));
        *out = reduce(_mm_add_ps(
            _mm256_castps256_ps128(t),
            _mm256_extractf128_ps::<1>(t),
        ));
    }
}

// Decode each GGML block once for two prompt positions. Both independent
// accumulators retain q8_avx's FP32 operation and reduction order, including
// for negative scales. A final odd token uses the ordinary single-vector path.
#[target_feature(enable = "avx2,fma,f16c")]
pub(super) unsafe fn q8_pairs(
    weights: &[u8],
    x: &[f32],
    dst: &mut [f32],
    cols: usize,
    rows: usize,
) {
    let tokens = x.len() / cols;
    for (r, row) in weights.chunks_exact(cols / 32 * 34).enumerate() {
        for token in (0..tokens - 1).step_by(2) {
            let a = x.as_ptr().add(token * cols);
            let b = a.add(cols);
            let mut first = [_mm256_setzero_ps(); 4];
            let mut second = first;
            for (i, block) in row.chunks_exact(34).enumerate() {
                let bits = _mm_cvtsi32_si128(u16::from_le_bytes([block[0], block[1]]) as i32);
                let scale = _mm256_broadcastss_ps(_mm_cvtph_ps(bits));
                for j in 0..4 {
                    let bytes = _mm_loadu_si64(block.as_ptr().add(2 + j * 8));
                    let w = _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(bytes));
                    let offset = i * 32 + j * 8;
                    let u = _mm256_loadu_ps(a.add(offset));
                    let v = _mm256_loadu_ps(b.add(offset));
                    first[j] = _mm256_fmadd_ps(_mm256_mul_ps(w, u), scale, first[j]);
                    second[j] = _mm256_fmadd_ps(_mm256_mul_ps(w, v), scale, second[j]);
                }
            }
            for (lane, sums) in [first, second].into_iter().enumerate() {
                let t = _mm256_add_ps(
                    _mm256_add_ps(sums[0], sums[1]),
                    _mm256_add_ps(sums[2], sums[3]),
                );
                dst[(token + lane) * rows + r] = reduce(_mm_add_ps(
                    _mm256_castps256_ps128(t),
                    _mm256_extractf128_ps::<1>(t),
                ));
            }
        }
    }
    if tokens % 2 != 0 {
        q8_avx(
            weights,
            &x[(tokens - 1) * cols..],
            &mut dst[(tokens - 1) * rows..],
        );
    }
}

// SwiGLU computes SiLU(gate) * up. Both implementations split ln(2)
// into two parts so k * LN2_HI is exact over the supported range.
// Range reduction keeps the degree-seven Taylor polynomial on
// [-ln(2)/2, ln(2)/2] (truncation error below 8e-9). Large magnitudes,
// NaNs, infinities and trailing lanes use libm.
const LN2_HI: f32 = 0.693145751953125;
const LN2_LO: f32 = 1.42860682e-6;
const EXP_COEFFICIENTS: [f32; 7] = [1. / 720., 1. / 120., 1. / 24., 1. / 6., 0.5, 1., 1.];

#[target_feature(enable = "avx2,fma")]
unsafe fn swiglu_avx(gate: &mut [f32], up: &[f32]) {
    let v = _mm256_set1_ps;
    let n = gate.len() / 8 * 8;
    for i in (0..n).step_by(8) {
        let gp = gate.as_mut_ptr().add(i);
        let x = _mm256_loadu_ps(gp);
        let mag = _mm256_andnot_ps(v(-0.), x);
        if _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_LE_OQ>(mag, v(80.))) != 255 {
            super::swiglu_scalar(&mut gate[i..i + 8], &up[i..i + 8]);
            continue;
        }
        let y = _mm256_sub_ps(v(0.), x);
        let k = _mm256_round_ps::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(
            _mm256_mul_ps(y, v(core::f32::consts::LOG2_E)),
        );
        let r = _mm256_fnmadd_ps(k, v(LN2_HI), y);
        let r = _mm256_fnmadd_ps(k, v(LN2_LO), r);
        let mut p = v(1. / 5040.);
        for coeff in EXP_COEFFICIENTS {
            p = _mm256_fmadd_ps(p, r, v(coeff));
        }
        let exponent = _mm256_add_epi32(_mm256_cvttps_epi32(k), _mm256_set1_epi32(127));
        let pow2 = _mm256_castsi256_ps(_mm256_slli_epi32::<23>(exponent));
        let denominator = _mm256_fmadd_ps(pow2, p, v(1.));
        let out = _mm256_mul_ps(
            _mm256_div_ps(x, denominator),
            _mm256_loadu_ps(up.as_ptr().add(i)),
        );
        _mm256_storeu_ps(gp, out);
    }
    super::swiglu_scalar(&mut gate[n..], &up[n..]);
}

#[target_feature(enable = "sse4.1")]
unsafe fn swiglu_sse(gate: &mut [f32], up: &[f32]) {
    let v = _mm_set1_ps;
    let n = gate.len() / 4 * 4;
    for i in (0..n).step_by(4) {
        let gp = gate.as_mut_ptr().add(i);
        let x = _mm_loadu_ps(gp);
        let mag = _mm_andnot_ps(v(-0.), x);
        if _mm_movemask_ps(_mm_cmple_ps(mag, v(80.))) != 15 {
            super::swiglu_scalar(&mut gate[i..i + 4], &up[i..i + 4]);
            continue;
        }
        let y = _mm_sub_ps(v(0.), x);
        let k = _mm_round_ps::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(_mm_mul_ps(
            y,
            v(core::f32::consts::LOG2_E),
        ));
        let r = _mm_sub_ps(y, _mm_mul_ps(k, v(LN2_HI)));
        let r = _mm_sub_ps(r, _mm_mul_ps(k, v(LN2_LO)));
        let mut p = v(1. / 5040.);
        for coeff in EXP_COEFFICIENTS {
            p = _mm_add_ps(_mm_mul_ps(p, r), v(coeff));
        }
        let exponent = _mm_add_epi32(_mm_cvttps_epi32(k), _mm_set1_epi32(127));
        let pow2 = _mm_castsi128_ps(_mm_slli_epi32::<23>(exponent));
        let denominator = _mm_add_ps(_mm_mul_ps(pow2, p), v(1.));
        let out = _mm_mul_ps(_mm_div_ps(x, denominator), _mm_loadu_ps(up.as_ptr().add(i)));
        _mm_storeu_ps(gp, out);
    }
    super::swiglu_scalar(&mut gate[n..], &up[n..]);
}
