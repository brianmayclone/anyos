//! Breath under water, with and without gear.
#![allow(dead_code)]
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
use diving::{Breath, BOTTLE, LUNGS};

const DT: f32 = 1.0 / 60.0;

/// Seconds until nothing is left to breathe.
fn lasts(b: &mut Breath) -> f32 {
    let mut t = 0.0;
    while !b.step(true, DT) {
        t += DT;
        assert!(t < 1000.0);
    }
    t
}

#[test]
fn a_breath_lasts_and_comes_back_above() {
    let mut b = Breath::default();
    assert!((lasts(&mut b) - LUNGS).abs() < 0.1);
    assert_eq!(b.faint(), 1.0);
    assert!(b.step(true, DT));
    assert!(!b.step(false, DT));
    (0..60 * 4).for_each(|_| {
        b.step(false, DT);
    });
    assert_eq!((b.air, b.faint()), (LUNGS, 0.0));
}

#[test]
fn a_bottle_lasts_longer_but_not_for_ever() {
    let mut b = Breath { worn: true, ..Breath::default() };
    assert!((lasts(&mut b) - LUNGS - BOTTLE).abs() < 0.5);
    // It fills in fresh air, not at once.
    (0..60 * 10).for_each(|_| {
        b.step(false, DT);
    });
    assert!((50.0..70.0).contains(&b.bottle), "{}", b.bottle);
}

#[test]
fn gear_in_the_bag_does_not_help() {
    let mut b = Breath::default();
    lasts(&mut b);
    assert_eq!(b.bottle, BOTTLE);
    // Put on below, it saves.
    b.worn = true;
    assert!(!b.step(true, DT));
}
