// SPDX-License-Identifier: MIT
#[path = "../../kernel/src/drivers/storage/nvme/health.rs"]
mod health;
use health::Health;

#[test]
fn log_matches_only_the_expected_admin_completion() {
    assert_eq!(health::LOG, 0x007f_8002);
    let mut sensor = Health::default();
    assert!(sensor.begin(1, 15));
    sensor.complete(2, 1, 15, true, || panic!());
    sensor.complete(2, 0, 0, true, || panic!());
    assert!(sensor.pending());
    sensor.complete(3, 0, 15, true, || 300);
    assert_eq!(sensor.value(3), Some(269));
    assert!(!sensor.begin(10_000, 0));
    assert_eq!(sensor.value(10_001), Some(269));
    assert!(sensor.begin(10_001, 0));
}

#[test]
fn late_completion_releases_the_page_without_reading_it() {
    let mut sensor = Health::default();
    assert!(sensor.begin(10, 4));
    assert!(!sensor.begin(60_000, 5));
    assert_eq!(sensor.value(60_000), None);
    sensor.complete(60_001, 0, 4, true, || panic!());
    assert!(sensor.begin(60_001, 5));
}

#[test]
fn refused_or_invalid_data_is_absent_and_rate_limited() {
    for k in [0, 1, 223, 424, u16::MAX] {
        let mut sensor = Health::default();
        assert!(sensor.begin(0, 0));
        sensor.complete(1, 0, 0, true, || k);
        assert_eq!(sensor.value(2), None);
        assert!(!sensor.begin(3, 1));
        assert!(sensor.begin(10_000, 1));
        sensor.complete(10_001, 0, 1, false, || panic!());
        assert_eq!(sensor.value(10_001), None);
        assert!(!sensor.begin(10_002, 2));
    }
}

#[test]
fn signed_tenths_and_counter_wrap() {
    let mut sensor = Health::default();
    assert!(sensor.begin(u64::MAX - 2, 0));
    sensor.complete(1, 0, 0, true, || 273);
    assert_eq!(sensor.value(2), Some(-2));
}

#[test]
fn reset_only_after_stop_preserves_other_drives() {
    let mut silent = Health::default();
    let mut live = Health::default();
    assert!(silent.begin(0, 3));
    assert!(live.begin(0, 3));
    live.complete(1, 0, 3, true, || 323);
    assert_eq!(live.value(1), Some(499));
    assert!(!silent.begin(20_000, 4));
    // The driver only discards queue state after RDY becomes zero.
    silent = Health::default();
    silent.complete(20_001, 0, 3, true, || panic!());
    assert_eq!(silent.value(20_001), None);
    assert!(silent.begin(20_002, 0));
    silent.complete(20_003, 0, 0, true, || 298);
    assert_eq!(silent.value(20_003), Some(249));
}

#[test]
fn refresh_after_cache_expiry_collects_only_the_new_command() {
    let mut sensor = Health::default();
    assert!(sensor.begin(0, 0));
    // First scan ends before the device replies. The next scan is too late
    // to use those bytes, even though its completion is now visible.
    assert_eq!(sensor.value(1), None);
    sensor.complete(12_000, 0, 0, true, || panic!());
    assert!(sensor.begin(12_000, 1));
    assert_eq!(sensor.value(12_001), None);
    sensor.complete(12_100, 0, 1, true, || 310);
    assert_eq!(sensor.value(12_100), Some(369));
    assert!(!sensor.begin(12_100, 2));
}

#[test]
fn refresh_and_errors_do_not_renew_a_cached_temperature() {
    let mut sensor = Health::default();
    assert!(sensor.begin(0, 0));
    sensor.complete(1, 0, 0, true, || 300);
    assert!(sensor.begin(10_000, 1));
    assert_eq!(sensor.value(10_001), Some(269));
    sensor.complete(10_002, 0, 1, false, || panic!());
    assert!(!sensor.begin(10_003, 2));
    assert!(sensor.begin(20_000, 2));
    sensor.complete(20_001, 0, 2, true, || 0);
    assert_eq!(sensor.value(29_999), Some(269));
    assert_eq!(sensor.value(30_000), None);
    assert!(sensor.begin(30_000, 3));
    sensor.complete(30_001, 0, 3, true, || 310);
    assert_eq!(sensor.value(30_001), Some(369));
}

#[test]
fn scans_refresh_even_while_a_previous_value_is_visible() {
    let mut sensor = Health::default();
    for id in 0..=3u16 {
        let now = u64::from(id) * 12_000;
        assert!(sensor.begin(now, id));
        if id > 0 {
            assert_eq!(sensor.value(now), Some(269 + 10 * (i32::from(id) - 1)));
        }
        sensor.complete(now + 100, 0, id, true, || 300 + id);
        assert_eq!(sensor.value(now + 100), Some(269 + 10 * i32::from(id)));
    }
}
