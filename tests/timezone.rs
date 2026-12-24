//! Host test of the time zone rules: rustc --test --edition=2021 tests/timezone.rs
//! `TZ_SAMPLES` may name a file with lines "id<TAB>utc<TAB>offset" to compare.
extern crate alloc;

#[path = "../libs/stdlib/src/timezone.rs"]
#[allow(dead_code)]
mod timezone;

mod fs {
    use std::{collections::HashMap, sync::Mutex};
    pub static FILES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    pub fn read_to_string(path: &str) -> Result<String, ()> {
        FILES.lock().unwrap().as_ref().and_then(|f| f.get(path).cloned()).ok_or(())
    }
    pub fn write_bytes(path: &str, data: &[u8]) -> Result<(), ()> {
        let text = String::from_utf8(data.to_vec()).unwrap();
        FILES.lock().unwrap().get_or_insert_with(HashMap::new).insert(path.into(), text);
        Ok(())
    }
}

mod sys {
    use std::sync::atomic::{AtomicU32, Ordering};
    pub static UPTIME: AtomicU32 = AtomicU32::new(0);
    pub fn uptime_ms() -> u32 {
        UPTIME.load(Ordering::Relaxed)
    }
    /// 2026-12-31 23:30:05 UTC
    pub fn time(buf: &mut [u8; 8]) -> u32 {
        *buf = [0xea, 0x07, 12, 31, 23, 30, 5, 0];
        0
    }
}

use timezone::*;

const LIST: &str = include_str!("../sysroot/System/timezones.tsv");

fn zone(id: &str) -> Zone {
    LIST.lines().filter_map(parse_line).find(|z| z.0 == id).expect(id).1
}

fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    DateTime { year, month, day, hour, minute, second: 0 }.seconds()
}

#[test]
fn every_listed_zone_is_understood() {
    for line in LIST.lines() {
        assert!(parse_line(line).is_some(), "{line}");
    }
}

#[test]
fn dates_round_trip() {
    assert_eq!(days_from_civil(1970, 1, 1), 0);
    for days in (-800_000..800_000).step_by(37) {
        let (y, m, d) = civil_from_days(days);
        assert_eq!(days_from_civil(y, m, d), days);
    }
}

#[test]
fn berlin_changes_at_one_utc() {
    let z = zone("Europe/Berlin");
    for (time, hours) in [
        (utc(2026, 3, 29, 0, 59), 1),
        (utc(2026, 3, 29, 1, 0), 2),
        (utc(2026, 10, 25, 0, 59), 2),
        (utc(2026, 10, 25, 1, 0), 1),
        (utc(2026, 12, 31, 23, 30), 1),
    ] {
        assert_eq!(z.offset_at(time), hours * 3600);
    }
}

#[test]
fn local_times_go_back_to_utc() {
    for id in ["UTC", "Europe/Berlin", "America/New_York", "Australia/Sydney", "Europe/Dublin", "Asia/Kolkata"] {
        let z = zone(id);
        for hour in 0..24 * 366 {
            let local = z.to_local(utc(2026, 1, 1, 0, 0) + hour * 3600);
            assert_eq!(z.to_local(z.to_utc(local)), local, "{id}");
        }
    }
    let z = zone("Europe/Berlin");
    assert_eq!(z.to_utc(utc(2026, 3, 29, 2, 30)), utc(2026, 3, 29, 1, 30));
    assert_eq!(z.to_utc(utc(2026, 10, 25, 2, 30)), utc(2026, 10, 25, 0, 30));
}

#[test]
fn broken_rules_are_refused() {
    for rule in ["", "CE-1", "CET", "CET-1CEST", "CET-1CEST,M3.5.0", "CET-99", "CET-1CEST,M13.5.0,M10.5.0", "CET-1 ", "<+0"] {
        assert!(Zone::parse(rule).is_none(), "{rule}");
    }
    assert!(parse_line("\tUTC0").is_none() && parse_line("UTC").is_none());
}

#[test]
fn matches_the_samples() {
    let Ok(path) = std::env::var("TZ_SAMPLES") else { return };
    let mut count = 0;
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let c: Vec<_> = line.split('\t').collect();
        assert_eq!(zone(c[0]).offset_at(c[1].parse().unwrap()), c[2].parse::<i32>().unwrap(), "{line}");
        count += 1;
    }
    println!("{count} samples");
}

#[test]
fn system_zone_follows_language_then_choice() {
    use std::sync::atomic::Ordering::Relaxed;
    assert_eq!(now().hour, 23);
    fs::write_bytes("/System/settings/language.conf", b"de\n").unwrap();
    sys::UPTIME.store(5000, Relaxed);
    let mut t = [0; 8];
    local_time(&mut t);
    assert_eq!(t, [0xeb, 0x07, 1, 1, 0, 30, 5, 0]);
    let line = LIST.lines().find(|l| l.starts_with("Asia/Tokyo")).unwrap();
    assert!(set_system(line) && !set_system("Nowhere\tnonsense"));
    assert_eq!((now().day, now().hour, system_id().as_str()), (1, 8, "Asia/Tokyo"));
    fs::write_bytes(CONF_PATH, b"UTC\tUTC0\n").unwrap();
    assert_eq!(now().hour, 8);
    sys::UPTIME.store(9000, Relaxed);
    assert_eq!(now().hour, 23);
}
