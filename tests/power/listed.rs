//! Run with rustc --edition 2021 --test tests/power/listed.rs -o /tmp/listed && /tmp/listed
#[path = "../../kernel/src/arch/x86/power/listed.rs"]
mod listed;
use listed::*;

/// 2.67 GHz with a lowest clock of 1.2 GHz
const PLATFORM: u64 = 9 << 40 | 20 << 8;

fn list(items: &[(u32, u32)]) -> Vec<Speed> {
    items.iter().map(|&(mhz, control)| Speed { mhz, control }).collect()
}

#[test]
fn a_fitting_list_is_used() {
    let all = list(&[(2667, 21), (2666, 20), (2533, 19), (1200, 9)]);
    assert_eq!(controls(PLATFORM, &all), Some([9, 20, 21]));
    assert_eq!(controls(PLATFORM, &all[1..]), Some([9, 20, 20]), "without turbo");
}

#[test]
fn a_list_that_contradicts_the_processor_is_not() {
    for (name, items) in [
        ("empty", &[][..]),
        ("shifted multiplier", &[(2666, 20 << 8), (1200, 9 << 8)]),
        ("with a voltage", &[(2666, 20 | 0x1200), (1200, 9)]),
        ("no base clock", &[(2533, 19), (1200, 9)]),
        ("other clock", &[(2000, 20), (1200, 9)]),
        ("above the turbo step", &[(2933, 22), (2666, 20), (1200, 9)]),
        ("below the lowest", &[(2666, 20), (1066, 8)]),
        ("rising", &[(2666, 20), (1200, 9), (1333, 10)]),
        ("twice", &[(2666, 20), (2666, 20)]),
    ] {
        assert_eq!(controls(PLATFORM, &list(items)), None, "{name}");
    }
    assert_eq!(controls(0, &list(&[(2666, 20), (1200, 9)])), None, "no statement");
}

#[test]
fn only_the_model_with_proof() {
    for signature in [0x20652, 0x20655] {
        assert!(needs_list(signature), "{signature:x}");
    }
    for signature in [0x106A5, 0x106E5, 0x206C2, 0x206A7, 0x306A9, 0x1067A, 0x30678, 0x106CA, 0xF41] {
        assert!(!needs_list(signature), "{signature:x}");
    }
}
