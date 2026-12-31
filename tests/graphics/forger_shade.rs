//! When the shadows are drawn again, without a picture.
#![allow(dead_code)]
#[path = "../../apps/forger/src/render/shade.rs"]
mod shade;
use shade::Shade;

const AT: [f32; 3] = [100.0, 70.0, 100.0];

fn drawn(cost: u32) -> Shade {
    let mut s = Shade::default();
    assert!(!s.fits(0, AT, 40.0, 100, true) && s.matrix().is_none());
    s.drew(1000, cost, AT, 40.0, [1.0; 16]);
    s
}

#[test]
fn a_card_draws_again_after_time_steps_and_changes_nearby() {
    let mut s = drawn(2);
    assert!(s.fits(1050, AT, 40.0, 100, true));
    assert!(!s.fits(1100, AT, 40.0, 100, true));
    assert!(!s.fits(1010, [101.5, 70.0, 100.0], 40.0, 100, true));
    assert!(!s.fits(1010, AT, 38.0, 100, true));
    s.changed(30, 6);
    assert!(s.fits(1010, AT, 40.0, 100, true), "too far away to matter");
    s.changed(6, 6);
    assert!(!s.fits(1010, AT, 40.0, 100, true));
    s.forget();
    assert!(s.matrix().is_none());
}

#[test]
fn the_processor_spends_a_sixth_of_its_time_at_most() {
    let mut s = drawn(40);
    s.changed(6, 6);
    assert!(s.fits(1199, AT, 40.0, 150, false));
    assert!(!s.fits(1200, AT, 40.0, 150, false));
    // Somebody who runs or was moved still sees shadows around.
    assert!(!s.fits(1010, [104.5, 70.0, 100.0], 40.0, 150, false));
    // A very slow one refreshes once a second.
    let s = drawn(900);
    assert!(s.fits(1999, AT, 40.0, 150, false) && !s.fits(2000, AT, 40.0, 150, false));
    // A fast one is as fresh as before.
    assert!(!drawn(3).fits(1150, AT, 40.0, 150, false));
}

#[test]
fn moving_boughs_need_the_land_anew_more_often() {
    assert!([1024, 2048, 4096].windows(2).all(|m| shade::swaying(m[1]) < shade::swaying(m[0])));
    assert!(shade::swaying(1024) < shade::STILL && shade::swaying(4096) <= 16);
}
