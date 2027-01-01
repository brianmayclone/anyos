//! log2, exp2 and pow of the software rasterizer against those of the host.
#![allow(dead_code)]
#[path = "../../libs/libgl/src/rasterizer/math.rs"]
mod math;

/// Positive numbers across all powers of two, with neighbours of each.
fn bases() -> impl Iterator<Item = f32> {
    (-125..127).flat_map(|e| (0..64).map(move |i| (e as f32).exp2() * (1.0 + i as f32 / 64.0)))
        .chain((-125..127).map(|e| f32::from_bits((e as f32).exp2().to_bits() - 1)))
}

#[test]
fn log2_is_close_to_the_host() {
    for x in bases() {
        let (is, want) = (math::log2(x), x.log2());
        assert!((is - want).abs() <= 2e-6 * want.abs().max(1.0), "log2({x}) = {is}, not {want}");
    }
    assert_eq!(math::log2(1.0), 0.0);
    assert_eq!(math::log2(0.0), f32::NEG_INFINITY);
}

#[test]
fn exp2_is_close_to_the_host_and_joins_at_whole_numbers() {
    for i in -12600..12700 {
        let x = i as f32 / 100.0;
        let (is, want) = (math::exp2(x), x.exp2());
        assert!((is - want).abs() <= 2e-5 * want, "exp2({x}) = {is}, not {want}");
    }
}

#[test]
fn pow_is_close_to_the_host() {
    for base in [0.01f32, 0.25, 0.5, 0.7, 0.95, 0.99, 0.999, 1.0, 1.001, 1.5, 2.0, 7.3] {
        for exp in [-2.0f32, -0.4545, 0.4545, 1.0, 2.2, 5.0, 36.0] {
            let (is, want) = (math::pow(base, exp), base.powf(exp));
            assert!((is - want).abs() <= 1e-4 * want, "pow({base}, {exp}) = {is}, not {want}");
        }
    }
}

#[test]
fn pow_grows_with_its_base() {
    let mut last = 0.0;
    for i in 1..4000 {
        let now = math::pow(i as f32 / 2000.0, 36.0);
        assert!(now >= last, "at {i}: {now} < {last}");
        last = now;
    }
}
