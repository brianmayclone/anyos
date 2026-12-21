//! rustc --edition 2021 --test tests/power/alerts.rs
extern crate self as anyos_std;
pub mod sys {
    #[derive(Clone, Copy)]
    pub struct PowerSources {
        pub slots: u32,
        pub present: Option<u32>,
        pub plugged_in: Option<bool>,
        pub state: Option<u32>,
        pub percent: Option<u32>,
    }
}
#[path = "../../system/compositor/inputmon/src/power_policy.rs"]
mod policy;
use policy::{fill_width, level, Alerts, Level::*};
use sys::PowerSources;

fn battery(percent: u32) -> PowerSources {
    PowerSources {
        slots: 1,
        present: Some(1),
        plugged_in: Some(false),
        state: Some(1),
        percent: Some(percent),
    }
}

#[test]
fn dock_may_be_underpowered() {
    let mut p = battery(14);
    p.plugged_in = Some(true);
    assert_eq!(level(p), Low);
    p.state = Some(2);
    assert_eq!(level(p), Normal);
    p.state = Some(0);
    assert_eq!(level(p), Normal);
    p.state = Some(5);
    assert_eq!(level(p), Critical);
    p.percent = None;
    p.state = Some(4);
    assert_eq!(level(p), Critical);
    p.present = Some(0);
    assert_eq!(level(p), Normal);
}

#[test]
fn no_repeats_on_threshold_jitter_replug_or_missing_samples() {
    let mut alerts = Alerts::default();
    assert_eq!(alerts.update(battery(15)), Some(Low));
    for n in [15, 16, 15, 10, 7] {
        assert_eq!(alerts.update(battery(n)), None);
    }
    assert_eq!(alerts.update(battery(5)), Some(Critical));
    let mut p = battery(5);
    p.plugged_in = Some(true);
    p.state = Some(2);
    assert_eq!(alerts.update(p), None);
    p.present = None;
    p.percent = None;
    assert_eq!(alerts.update(p), None);
    for n in [4, 6, 8, 5, 0] {
        assert_eq!(alerts.update(battery(n)), None);
    }
    assert_eq!(alerts.update(battery(10)), None);
    assert_eq!(alerts.update(battery(4)), Some(Critical));
    assert_eq!(alerts.update(battery(21)), None);
    assert_eq!(alerts.update(battery(12)), Some(Low));
}

#[test]
fn zero_has_no_fill_and_unknown_is_not_empty() {
    assert_eq!(fill_width(0), 0);
    assert_eq!(fill_width(1), 1);
    assert_eq!(fill_width(100), 10);
    let mut p = battery(0);
    assert_eq!(level(p), Critical);
    p.percent = None;
    assert_eq!(level(p), Normal);
}
