//! When a visit of Remote Driver Assistance goes on after a restart.
//! rustc --edition 2021 --test tests/drivers/visit.rs -o /tmp/visit && /tmp/visit
extern crate alloc;
#[path = "../../drivers/module/visit.rs"]
mod visit;
use visit::*;

const NOW: u64 = 1_800_000_000;
const HOUR: u64 = 3600;

#[test]
fn survives_the_file_and_nothing_damaged_does() {
    let visit = Visit::new(NOW, b"keys\nend\n".to_vec()).unwrap();
    let whole = visit.write();
    assert_eq!(Visit::read(&whole), Some(visit));
    for end in 0..whole.len() {
        assert_eq!(Visit::read(&whole[..end]), None, "{end}");
    }
    assert_eq!(Visit::read(&[&whole[..], b"\n"].concat()), None);
    let mut more = Visit::new(NOW, Vec::new()).unwrap();
    more.restarts = RESTARTS + 1;
    assert_eq!(Visit::read(&more.write()), None, "nobody gets more restarts");
    assert!(Visit::new(NOW, vec![0; MOST_DATA]).is_some());
    assert!(Visit::new(NOW, vec![0; MOST_DATA + 1]).is_none());
}

#[test]
fn a_computer_that_crashes_again_and_again_ends_at_the_sign_in() {
    let mut visit = Visit::new(NOW, Vec::new()).unwrap();
    for start in 1..=RESTARTS {
        assert!(visit.started(NOW + 60 * start as u64), "{start}");
        visit = Visit::read(&visit.write()).unwrap();
    }
    assert!(!visit.started(NOW + HOUR));
}

#[test]
fn only_restarts_without_a_connection_count() {
    let mut visit = Visit::new(NOW, Vec::new()).unwrap();
    assert!(!visit.connected(), "nothing to write");
    for start in 1..=10 * RESTARTS as u64 {
        visit.planned();
        assert!(visit.started(NOW + 60 * start), "{start}");
        assert!(visit.connected());
        visit = Visit::read(&visit.write()).unwrap();
    }
    assert!(!visit.started(NOW + 8 * HOUR), "the time is over all the same");
    assert!((0..RESTARTS).all(|_| visit.started(NOW)) && !visit.started(NOW));
}

#[test]
fn ends_after_eight_hours_by_either_clock() {
    let mut visit = Visit::new(NOW, Vec::new()).unwrap();
    assert!(!visit.over(NOW + 8 * HOUR - 1));
    assert!(visit.over(NOW + 8 * HOUR));
    assert!(!visit.clone().started(NOW + 9 * HOUR));
    // Another time zone is no reason, an empty battery of the clock is one.
    assert!(!visit.over(NOW - 14 * HOUR));
    assert!(visit.over(NOW - 16 * HOUR) && visit.over(0));
    // The clock stands still or is set back again and again.
    visit.ran = 8 * HOUR;
    assert!(visit.over(NOW) && visit.over(NOW - HOUR));
    assert!(Visit::new(0, Vec::new()).unwrap().over(u64::MAX));
}

#[test]
fn a_graphics_driver_is_tested_by_one_start_only() {
    let again = |v: &Visit| Visit::read(&v.write()).unwrap();
    let mut visit = Visit::new(NOW, Vec::new()).unwrap();
    assert!(!visit.test("nvidia") && !visit.test("amdgpu") && !visit.test(""));
    assert_eq!(visit.tests(), (None, None));
    assert!(visit.test("i915"));
    let mut visit = again(&visit);
    assert!(visit.started(NOW));
    assert_eq!(visit.tests(), (Some("i915"), None));
    // The computer stops. The next start is without it and says so once.
    let mut visit = again(&visit);
    assert_eq!(visit.tests(), (None, Some("i915")));
    assert_eq!(again(&visit).tests(), (None, None));
    // This time the developer is reached.
    assert!(visit.test("i915"));
    assert_eq!(visit.tests().0, Some("i915"));
    assert!(visit.connected());
    assert_eq!(again(&visit).tests(), (None, None));
}

#[test]
fn a_driver_that_always_crashes_does_not_go_on_for_hours() {
    let mut visit = Visit::new(NOW, Vec::new()).unwrap();
    let mut starts = 0;
    // Each time the developer is reached, and then the computer stops.
    while visit.started(NOW) {
        visit.connected();
        visit = Visit::read(&visit.write()).unwrap();
        starts += 1;
        assert!(starts < 100);
    }
    assert_eq!(starts, CRASHES - 1);
    // It stays over.
    assert!(!visit.started(NOW));
}

#[test]
fn restarts_that_were_asked_for_are_no_crashes() {
    let mut visit = Visit::new(NOW, Vec::new()).unwrap();
    for _ in 0..50 {
        visit.planned();
        visit = Visit::read(&visit.write()).unwrap();
        assert!(visit.started(NOW));
        visit.connected();
    }
    // Only the next one is.
    for _ in 1..CRASHES {
        assert!(visit.started(NOW));
        visit.connected();
    }
    assert!(!visit.started(NOW));
}
