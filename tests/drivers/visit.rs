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
