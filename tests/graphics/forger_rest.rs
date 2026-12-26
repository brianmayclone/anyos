//! Sleeping, and the name of the chosen thing, in Forger. Run: sh tests/graphics/forger_host.sh
#![allow(dead_code)]
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/held.rs"]
mod held;
#[path = "../../apps/forger/src/rest.rs"]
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
