// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/xhci_pause.rs
#[path = "../../drivers/usb/xhci/recover/pause.rs"]
mod pause;
use pause::Lost;

/// Milliseconds until the next attempt
fn wait(lost: &Lost, since: u32) -> u32 {
    (0..).step_by(1000).find(|ms| lost.due(since.wrapping_add(*ms))).unwrap()
}

#[test]
fn a_dead_controller_is_asked_ever_more_rarely_but_always_again() {
    // The clock runs over on the way.
    let (mut lost, mut now) = (Lost::default(), u32::MAX - 20_000);
    let mut pauses = Vec::new();
    for _ in 0..9 {
        lost.again_after(now);
        assert!(!lost.due(now));
        pauses.push(wait(&lost, now) / 1000);
        now = now.wrapping_add(wait(&lost, now));
    }
    assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 64, 64, 64]);
}

#[test]
fn after_a_good_while_it_starts_over() {
    let mut lost = Lost::default();
    (0..4).for_each(|i| lost.again_after(i * 1000));
    lost.again_after(3000 + 5 * 60 * 1000);
    assert_eq!(wait(&lost, 3000 + 5 * 60 * 1000), 1000);
}

#[test]
fn one_that_was_never_lost_is_left_alone() {
    assert!(!Lost::default().due(1 << 31));
}
