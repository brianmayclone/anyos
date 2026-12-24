//! Host test: rustc --test --edition=2021 tests/hardware_clock.rs
#[path = "../system/daemons/ntpd/src/hardware.rs"]
mod hardware;
#[path = "../kernel/src/drivers/rtc/civil.rs"]
#[allow(dead_code)]
mod civil;
use hardware::*;

const BERLIN: Option<[i32; 2]> = Some([3600, 7200]);

fn verdict(ahead: i8, wrong: bool) -> Verdict {
    Verdict { ahead, wrong }
}

#[test]
fn a_clock_in_utc_stays() {
    assert_eq!(judge(1, BERLIN, 0), verdict(0, false));
    assert_eq!(judge(40, BERLIN, 0), verdict(0, true));
    // Windows was removed and the clock set to UTC.
    assert_eq!(judge(0, BERLIN, 4), verdict(0, false));
}

#[test]
fn local_time_is_recognized_and_kept() {
    assert_eq!(judge(3600, BERLIN, 0), verdict(4, false));
    assert_eq!(judge(7201, BERLIN, 0), verdict(8, false));
    assert_eq!(judge(3660, BERLIN, 4), verdict(4, true));
    assert_eq!(judge(-12_600, Some([-12_600, -9000]), 0), verdict(-14, false));
    assert_eq!(judge(20_700, Some([20_700, 20_700]), 0), verdict(23, false));
}

#[test]
fn the_other_system_changes_to_summer_time() {
    // It is summer, the clock still shows winter time: hands off.
    assert_eq!(judge(3600, BERLIN, 4), verdict(4, false));
    // Windows has set it since.
    assert_eq!(judge(7200, BERLIN, 4), verdict(8, false));
    assert_eq!(judge(3600, BERLIN, 8), verdict(4, false));
}

#[test]
fn a_wrong_clock_is_not_local_time() {
    assert_eq!(judge(5 * 3600, BERLIN, 0), verdict(0, true));
    assert_eq!(judge(1500, BERLIN, 0), verdict(0, true));
    // An empty battery does not end the arrangement with the other system.
    assert_eq!(judge(-800_000_000, BERLIN, 4), verdict(4, true));
}

#[test]
fn without_a_chosen_zone_full_hours_are_left_alone() {
    assert_eq!(judge(3600, None, 0), verdict(4, false));
    assert_eq!(judge(-18_001, None, 0), verdict(-20, false));
    assert_eq!(judge(1500, None, 0), verdict(0, true));
    assert_eq!(judge(20 * 3600, None, 0), verdict(0, true));
}

#[test]
fn the_remembered_verdict() {
    assert_eq!((parse("4\n"), parse("-14"), parse(""), parse("99"), parse("x")), (4, -14, 0, 0, 0));
}

#[test]
fn seconds_and_dates() {
    for (date, unix) in [
        ((1970, 1, 1, 0, 0, 0), 0),
        ((2000, 2, 29, 12, 0, 0), 951_825_600),
        ((2026, 12, 24, 6, 8, 32), 1_798_092_512),
        ((2099, 12, 31, 23, 59, 59), 4_102_444_799),
    ] {
        assert_eq!(civil::to_unix(date), unix);
        assert_eq!(civil::from_unix(unix), date);
    }
    // Local time just after midnight at new year is still the old year in UTC.
    let local = civil::to_unix((2027, 1, 1, 0, 30, 0));
    assert_eq!(civil::from_unix(local - 3600), (2026, 12, 31, 23, 30, 0));
    // Every day of a century, forth and back.
    for day in 10_957..47_482 {
        assert_eq!(civil::to_unix(civil::from_unix(day * 86_400 + 1)), day * 86_400 + 1);
    }
}
