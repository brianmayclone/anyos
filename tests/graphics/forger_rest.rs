//! Sleeping, and the name of the chosen thing, in Forger. Run: sh tests/graphics/forger_host.sh
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/held.rs"]
mod held;
#[path = "../../libs/libforger/src/rest.rs"]
mod rest;

#[test]
fn the_night_passes_once_behind_shut_eyes() {
    let mut r = rest::Rest::default();
    assert!(!r.sleeps() && r.lids(5) == 0.0 && !r.morning(5));
    r.begin(1000);
    let mut mornings = Vec::new();
    for now in (1000..7000).step_by(16) {
        if r.morning(now) {
            mornings.push(r.lids(now));
        }
    }
    assert_eq!(mornings, [1.0]);
    assert!(!r.sleeps() && r.lids(7000) == 0.0);
}

#[test]
fn a_name_is_shown_when_the_choice_changes() {
    let mut h = held::Held::default();
    h.watch(0, Some(block::STONE), 0);
    assert_eq!(h.seen(0), 0.0, "nothing was chosen yet");
    h.watch(1, Some(block::TORCH), 100);
    assert_eq!(h.seen(1000), 1.0);
    let late = h.seen(2300);
    assert!(late > 0.0 && late < 1.0, "{late}");
    assert_eq!(h.seen(9000), 0.0);
    // Used up is not chosen.
    h.watch(1, None, 9100);
    assert_eq!(h.seen(9100), 0.0);
}

#[test]
fn the_night_passes_when_enough_sleep() {
    let mut v = rest::Vigil::default();
    let all = [0, 1, 2];
    let bed = |n: i32| [n, 60, 0];
    assert_eq!(v.night(3), rest::Night::default());
    assert!(v.lie(0, bed(1)) && !v.lie(1, bed(1)), "one bed for one person");
    assert!(v.lie(1, bed(2)));
    for _ in 0..500 {
        assert!(!v.step(&all, true, |_| true, 0.1));
    }
    assert_eq!(v.night(3), rest::Night { abed: 2, needed: 3, shut: false });
    // The third leaves the game: now all who are left sleep.
    assert!(!v.step(&[0, 1], true, |_| true, 0.1));
    assert!(v.night(2).shut);
    v.up(0);
    assert_eq!(v.night(2).abed, 2, "too late to get up");
    assert_eq!((0..100).filter(|_| v.step(&[0, 1], true, |_| true, 0.1)).count(), 1);
    assert_eq!(v.night(2), rest::Night::default());
    // Half is enough where the owner says so, by day nobody sleeps, and a
    // broken bed is none.
    v.share = 50;
    v.lie(0, bed(1));
    v.step(&all, true, |_| true, 0.1);
    assert_eq!(v.night(3), rest::Night { abed: 1, needed: 2, shut: false });
    v.step(&all, true, |_| false, 0.1);
    assert_eq!(v.bed(0), None);
    v.lie(0, bed(1));
    v.step(&all, false, |_| true, 0.1);
    assert_eq!(v.bed(0), None);
}
