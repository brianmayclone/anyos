//! The time of day in Forger, without a window.

extern crate self as anyos_std;

#[path = "../../apps/forger/src/clock.rs"]
mod clock;

pub mod sys {
    use std::sync::atomic::{AtomicU32, Ordering};
    pub static NOW: AtomicU32 = AtomicU32::new(0);
    pub fn uptime_ms() -> u32 {
        NOW.load(Ordering::Relaxed)
    }
}

fn at(ms: u32) -> f32 {
    sys::NOW.store(ms, std::sync::atomic::Ordering::Relaxed);
    clock::hour(ms)
}

/// One test, because there is one clock.
#[test]
fn the_day_goes_on_from_the_hour_that_was_set() {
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
