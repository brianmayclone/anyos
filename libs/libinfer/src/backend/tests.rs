extern crate std;

use super::*;
use std::{hint::black_box, time::Instant, vec, vec::Vec};

fn kernels() -> Vec<Cpu> {
    let mut list = vec![Cpu::SCALAR, Cpu::detect()];
    #[cfg(target_arch = "x86_64")]
    if core::arch::x86_64::__cpuid(1).ecx & (1 << 19) != 0 && list[1].name != x86::SSE41.name {
        list.push(x86::SSE41);
    }
    list
}

#[test]
fn binary16_signed_special_and_finite_values() {
    for bits in 0..=u16::MAX {
        let v = f16_to_f32(bits);
        let exp = (bits >> 10) & 31;
        let frac = bits & 1023;
        assert_eq!(v.is_sign_negative(), bits >= 0x8000);
        match exp {
            31 if frac != 0 => assert!(v.is_nan()),
            31 => assert!(v.is_infinite()),
            0 => assert_eq!(v.abs(), frac as f32 * 2f32.powi(-24)),
            _ => assert_eq!(v.abs(), (1024 + frac) as f32 * 2f32.powi(exp as i32 - 25)),
        }
    }
}

fn data(cols: usize, rows: usize) -> (Vec<f32>, Vec<f32>, Vec<u8>) {
    let mut state = 0x12f3_4acdu32;
    let mut next = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 24) as u8
    };
    let x = (0..cols).map(|_| next() as i8 as f32 / 96.).collect();
    let w = (0..cols * rows)
        .map(|_| next() as i8 as f32 / 107.)
        .collect();
    // Offset by a single byte to exercise unaligned Q8_0 blocks.
    let mut q = vec![0u8; 1 + (cols / 32) * rows * 34];
    for block in q[1..].chunks_exact_mut(34) {
        let scales: [u16; 5] = [0x2440, 0x97ff, 0x387, 0, 0x1681];
        block[..2].copy_from_slice(&scales[next() as usize % 5].to_le_bytes());
        for v in &mut block[2..] {
            *v = next();
        }
    }
    (x, w, q)
}

fn check(got: &[f32], expected: &[f32]) {
    for (&g, &e) in got.iter().zip(expected) {
        assert!((g - e).abs() <= 0.00015 + 0.00002 * e.abs(), "{g} vs {e}");
    }
}

#[test]
fn batched_products_keep_each_tokens_exact_result() {
    for (cols, rows) in [(0, 7), (32, 1), (96, 7), (1536, 9), (8960, 5)] {
        let (_, f32_weights, q) = data(cols, rows);
        let x: Vec<_> = (0..cols * MAX_BATCH)
            .map(|i| (i % 251) as f32 / 96. - 1.)
            .collect();
        for mut backend in Backend::test_cpus() {
            let mut reference = vec![0.; rows * MAX_BATCH];
            let mut got = vec![f32::NAN; reference.len()];
            for quantized in [false, true] {
                for (i, dst) in reference.chunks_exact_mut(rows).enumerate() {
                    let src = &x[i * cols..(i + 1) * cols];
                    if quantized {
                        backend.gemv_q8(&q[1..], src, dst);
                    } else {
                        backend.gemv(&f32_weights, src, dst);
                    }
                }
                for batch in 1..=MAX_BATCH {
                    let src = &x[..cols * batch];
                    let dst = &mut got[..rows * batch];
                    dst.fill(f32::NAN);
                    if quantized {
                        backend.gemv_q8_batch(&q[1..], src, dst, batch);
                    } else {
                        backend.gemv_batch(&f32_weights, src, dst, batch);
                    }
                    assert_eq!(dst, &reference[..rows * batch]);
                }
            }
        }
    }
}

#[test]
fn projections_match_scalar_for_tails_and_unaligned_blocks() {
    for cols in [
        0, 1, 3, 4, 7, 15, 16, 17, 31, 32, 33, 64, 96, 512, 2048, 4097,
    ] {
        let (x, w, q) = data(cols, 7);
        let mut reference = [0.; 7];
        let mut got = [f32::NAN; 7];
        for cpu in kernels() {
            let mut backend = Backend {
                cpu,
                ..Backend::new()
            };
            if cols != 0 {
                scalar_f32(&w, &x, &mut reference);
            }
            backend.gemv(&w, &x, &mut got);
            check(&got, &reference);
            if cols % 32 == 0 {
                if cols != 0 {
                    scalar_q8(&q[1..], &x, &mut reference);
                }
                backend.gemv_q8(&q[1..], &x, &mut got);
                check(&got, &reference);
            }
        }
    }
}

#[test]
#[should_panic]
fn reject_partial_q8_block() {
    Backend::new().gemv_q8(&[0; 34], &[1.; 31], &mut [0.]);
}

#[test]
#[should_panic]
fn reject_truncated_q8_matrix() {
    Backend::new().gemv_q8(&[0; 67], &[1.; 32], &mut [0.; 2]);
}

#[test]
#[should_panic]
fn reject_truncated_dense_matrix() {
    Backend::new().gemv(&[0.; 33], &[1.; 17], &mut [0.; 2]);
}

#[test]
#[ignore = "isolated GEMV timing"]
fn projection_timings() {
    let (x, w, q) = data(2048, 1024);
    let mut dst = vec![0.; 1024];
    for cpu in kernels() {
        let mut backend = Backend {
            cpu,
            ..Backend::new()
        };
        for compressed in [false, true] {
            let mut times = [0.; 9];
            for time in &mut times {
                let t = Instant::now();
                for _ in 0..12 {
                    if compressed {
                        backend.gemv_q8(black_box(&q[1..]), black_box(&x), black_box(&mut dst));
                    } else {
                        backend.gemv(black_box(&w), black_box(&x), black_box(&mut dst));
                    }
                    black_box(&dst);
                }
                *time = t.elapsed().as_secs_f64() * 1e6 / 12.;
            }
            times.sort_by(f64::total_cmp);
            std::println!(
                "{} {} median {:.1} us",
                cpu.name,
                if compressed { "Q8_0" } else { "F32" },
                times[4]
            );
        }
    }
}

impl<'a> Backend<'a> {
    pub(crate) fn test_cpus() -> impl Iterator<Item = Self> {
        kernels().into_iter().map(|cpu| Self { cpu, ..Self::new() })
    }
}

#[test]
fn swiglu_matches_scalar_over_full_range_and_partial_vectors() {
    let mut samples: Vec<_> = (-32000..=32000).map(|i| i as f32 / 320.).collect();
    samples.extend([
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        -0.,
        0.,
        1.,
        -1.,
        79.,
        -100.,
        -1e-35,
    ]);
    let up: Vec<_> = (0..samples.len()).map(|i| (i % 19) as f32 - 9.).collect();
    for backend in Backend::test_cpus() {
        let mut actual = samples.clone();
        backend.swiglu(&mut actual, &up);
        for ((&x, &u), &got) in samples.iter().zip(&up).zip(&actual) {
            let reference = x / (1. + libm::expf(-x)) * u;
            assert!(
                (got.is_nan() && reference.is_nan())
                    || reference.to_bits().abs_diff(got.to_bits()) <= 5,
                "SiLU({x}) * {u} expected {reference} got {got}"
            );
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn packed_logits_keep_exact_winner_for_signed_scales_and_unaligned_blocks() {
    let mut backend = Backend::new();
    if !backend.cpu.avx2_fma_f16c {
        return;
    }
    let rows = 4096;
    for cols in [32, 96, 288, 1024] {
        let (mut x, _, q) = data(cols, rows);
        let source = &q[1..];
        let packed = Greedy::prepare(source, cols, rows).unwrap();
        let mut full = vec![0f32; rows];
        let mut ranked = vec![0f32; rows];
        let best =
            |logits: &[f32]| (1..rows).fold(0, |i, j| if logits[j] > logits[i] { j } else { i });
        for step in [0, 1, 2, 3, 7, 9, 16, 31, 64] {
            x.rotate_left(step % cols);
            backend.gemv_q8(source, &x, &mut full);
            packed.project(&mut backend, &x, &mut ranked);
            let winner = best(&full);
            assert_eq!(best(&ranked), winner);
            assert_eq!(full[winner].to_bits(), ranked[winner].to_bits());
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn packed_logits_recheck_near_ties_and_reject_nonfinite_scales() {
    let mut backend = Backend::new();
    if !backend.cpu.avx2_fma_f16c {
        return;
    }
    let rows = 4096;
    let mut q = vec![0u8; rows * 34];
    for block in q.chunks_exact_mut(34) {
        block[..2].copy_from_slice(&0x3c00u16.to_le_bytes()); // scale = 1
        block[2] = 1;
    }
    q[34 * 7 + 3] = 127;
    q[34 * 8 + 3] = 127;
    let mut x = [0f32; 32];
    x[0] = 1.;
    x[1] = 1. / 65536.; // below the integer pass's resolution
    let mut dst = vec![0f32; rows];
    let packed = Greedy::prepare(&q, 32, rows).unwrap();
    packed.project(&mut backend, &x, &mut dst);
    assert_eq!(dst[7], 1. + 127. / 65536.);
    assert_eq!(dst[7], dst[8]);
    assert!(dst[0] < dst[7]);
    x[0] = f32::NAN;
    packed.project(&mut backend, &x, &mut dst);
    assert!(dst.iter().all(|v| v.is_nan()));
    q[..2].copy_from_slice(&0x7c00u16.to_le_bytes());
    assert!(Greedy::prepare(&q, 32, rows).is_none());
    assert!(Greedy::prepare(&q[..q.len() - 1], 32, rows).is_none());
}
