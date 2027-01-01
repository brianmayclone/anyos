// SPDX-License-Identifier: MIT
//! Host tests for version selection. Input is one history, newest first.
#[path = "../../kernel/src/fs/exfat/versions/policy.rs"]
mod policy;
use policy::{Policy, Thinning};

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
const NOW: u64 = 40 * DAY + HOUR / 2;

fn select(now: u64, rules: Policy, saved: &[u64]) -> Vec<u64> {
    let mut history = Thinning::new(now, rules);
    saved.iter().copied().filter(|&t| history.keep(t)).collect()
}

#[test]
fn edits_observe_the_minimum_interval() {
    let p = Policy::default();
    assert_eq!(
        (
            p.interval,
            p.hourly_after,
            p.daily_after,
            p.expire_after,
            p.limit
        ),
        (60, HOUR, DAY, 30 * DAY, 100)
    );
    assert!(p.due(NOW, None));
    assert!(!p.due(NOW, Some(NOW - 59)));
    assert!(p.due(NOW, Some(NOW - 60)));
    assert!(!p.due(0, Some(u64::MAX)));
    let disabled = Policy {
        limit: 0,
        ..Policy::default()
    };
    assert!(!disabled.due(NOW, None));
    assert!(!disabled.due(NOW, Some(0)));
}

#[test]
fn each_age_tier_starts_at_its_threshold() {
    let saved = [
        0,
        1,
        HOUR - 1,
        HOUR,
        HOUR + 1,
        DAY - 1,
        DAY,
        DAY + 1,
        30 * DAY - 1,
        30 * DAY,
    ]
    .map(|age| NOW - age);
    let expected = [0, 1, HOUR - 1, HOUR, DAY - 1, DAY, 30 * DAY - 1].map(|age| NOW - age);
    let kept = select(NOW, Policy::default(), &saved);
    assert_eq!(kept, expected);
    assert_eq!(select(NOW, Policy::default(), &kept), kept);
}

#[test]
fn utc_boundaries_do_not_slide_with_the_cleanup_time() {
    let hour = 40 * DAY - HOUR;
    let day = 39 * DAY;
    let saved = [hour + 10, hour, hour - 1, day + 10, day, day - 1];
    for now in [NOW, NOW + 600] {
        assert_eq!(
            select(now, Policy::default(), &saved),
            [hour + 10, hour - 1, day + 10, day - 1]
        );
    }
}

#[test]
fn duplicates_do_not_consume_the_limit() {
    let saved = [HOUR, HOUR + 1, 2 * HOUR, 3 * HOUR].map(|age| NOW - age);
    let rules = Policy {
        limit: 2,
        ..Policy::default()
    };
    assert_eq!(select(NOW, rules, &saved), [saved[0], saved[2]]);
}

#[test]
fn backward_clock_keeps_future_saves_and_expiry_still_works_later() {
    let saved = [u64::MAX, NOW + 1, NOW];
    assert_eq!(select(0, Policy::default(), &saved), saved);
    assert_eq!(select(u64::MAX, Policy::default(), &saved), [u64::MAX]);
}

#[test]
fn configured_intervals_and_expiry_apply_to_each_history() {
    let rules = Policy {
        interval: 10,
        hourly_after: 20,
        daily_after: 2 * HOUR,
        expire_after: 2 * DAY,
        limit: 3,
    };
    assert!(rules.due(NOW, Some(NOW - 10)));
    let saved = [19, 20, 21, 2 * HOUR, 3 * HOUR].map(|age| NOW - age);
    assert_eq!(select(NOW, rules, &saved), [saved[0], saved[1], saved[3]]);
    assert!(select(NOW, rules, &[NOW - 2 * DAY]).is_empty());
    assert_eq!(
        select(NOW, rules, &[NOW - 2 * DAY + 1]),
        [NOW - 2 * DAY + 1]
    );
}
