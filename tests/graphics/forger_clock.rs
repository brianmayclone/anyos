//! The time of day in Forger, without a window.

#[path = "../../libs/libforger/src/clock.rs"]
mod clock;
#[path = "../../libs/libforger/src/outside.rs"]
mod outside;

use std::sync::atomic::{AtomicU32, Ordering};
static NOW: AtomicU32 = AtomicU32::new(0);
static TEST: outside::Outside = outside::Outside { uptime: || NOW.load(Ordering::Relaxed), note: |_| {} };

fn at(ms: u32) -> f32 {
    NOW.store(ms, Ordering::Relaxed);
    clock::hour(ms)
}

/// One test, because there is one clock.
#[test]
fn the_day_goes_on_from_the_hour_that_was_set() {
    assert_eq!(outside::uptime(), 0, "nobody handed the time in yet");
    outside::set(&TEST);
    NOW.store(77, Ordering::Relaxed);
    assert_eq!(outside::uptime(), 77);

    assert!((at(0) - 9.0).abs() < 0.01, "a new session begins in the morning");

    at(1_234_567);
    clock::set_day(600, 20.0);
    assert!((at(1_234_567) - 20.0).abs() < 0.01);
    // Six hours are a quarter of the day, and midnight is passed.
    assert!((at(1_234_567 + 150_000) - 2.0).abs() < 0.01);
    assert!((at(1_234_567 + 600_000) - 20.0).abs() < 0.01);

    // Longer days change the pace and not the hour.
    let before = at(2_000_000);
    clock::set_day_length(2400);
    assert!((at(2_000_000) - before).abs() < 0.01, "{before} {}", at(2_000_000));
    assert!((at(2_000_000 + 600_000) - (before + 6.0) % 24.0).abs() < 0.01);
}
