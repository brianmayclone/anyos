//! Calling again after a broken connection.
extern crate alloc;

#[path = "../../libs/libforger/src/net/retry.rs"]
#[allow(dead_code)]
mod retry;
use retry::{Next, Retry, SILENCE};

const DT: f32 = 1.0 / 60.0;

/// Seconds until the next call.
fn until_call(r: &mut Retry) -> f32 {
    let mut t = 0.0;
    while r.step(DT) != Next::Call {
        t += DT;
        assert!(t < 60.0);
    }
    t
}

#[test]
fn it_calls_again_ever_more_slowly_and_gives_up() {
    let mut r = Retry::new("a", "b");
    let mut waits = Vec::new();
    while r.lost() {
        assert_eq!(r.first(), waits.is_empty());
        waits.push(until_call(&mut r));
        assert!(!r.broken());
    }
    assert!(waits[0] < 1.0);
    assert!(waits.windows(2).all(|w| w[1] >= w[0] - 0.1), "{waits:?}");
    let all: f32 = waits.iter().sum();
    assert!(all > 60.0 && all < 120.0, "{all}");
}

#[test]
fn a_connection_that_held_starts_over() {
    let mut r = Retry::new("a", "b");
    for _ in 0..5 {
        assert!(r.lost());
        until_call(&mut r);
    }
    for _ in 0..60 * 25 {
        assert!(!r.holds(true, DT));
    }
    assert!(r.lost());
    assert!(until_call(&mut r) < 1.0);
}

#[test]
fn a_server_that_breaks_at_once_does_not_get_calls_for_ever() {
    let mut r = Retry::new("a", "b");
    let mut calls = 0;
    while r.lost() {
        until_call(&mut r);
        (0..60).for_each(|_| assert!(!r.holds(true, DT)));
        calls += 1;
        assert!(calls < 20);
    }
}

#[test]
fn silence_counts_as_broken() {
    let mut r = Retry::new("a", "b");
    let steps = (1..).take_while(|_| !r.holds(false, DT)).count();
    assert!((steps as f32 * DT - SILENCE).abs() < 0.1);
}
