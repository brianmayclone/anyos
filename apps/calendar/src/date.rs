//! Calendar date/time arithmetic. All times are "minutes since 1970-01-01 00:00"
//! in the user's local (floating) time; there is no time zone inside the model.
use anyos_std::i18n::{either, lang};
use anyos_std::timezone::Zone;
use alloc::{format, string::String};

pub const MIN_PER_DAY: i64 = 1440;

/// Days since 1970-01-01 for a proleptic Gregorian civil date.
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Inverse of [`days_from_civil`].
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => if is_leap(y) { 29 } else { 28 },
    }
}

/// 0 = Monday … 6 = Sunday.
pub fn weekday(day: i64) -> u32 {
    // 1970-01-01 was a Thursday (3).
    (day + 3).rem_euclid(7) as u32
}

/// Floor division of minutes into whole days.
pub fn day_of(min: i64) -> i64 {
    min.div_euclid(MIN_PER_DAY)
}

pub fn minute_of_day(min: i64) -> i64 {
    min.rem_euclid(MIN_PER_DAY)
}

pub fn make(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> i64 {
    days_from_civil(y, m, d) * MIN_PER_DAY + hh as i64 * 60 + mm as i64
}

pub fn split(min: i64) -> (i32, u32, u32, u32, u32) {
    let (y, m, d) = civil_from_days(day_of(min));
    let md = minute_of_day(min);
    (y, m, d, (md / 60) as u32, (md % 60) as u32)
}

/// Add `n` months to a day number, clamping the day-of-month.
pub fn add_months(day: i64, n: i32) -> i64 {
    let (y, m, d) = civil_from_days(day);
    let total = y * 12 + (m as i32 - 1) + n;
    let ny = total.div_euclid(12);
    let nm = total.rem_euclid(12) as u32 + 1;
    days_from_civil(ny, nm, d.min(days_in_month(ny, nm)))
}

/// Monday of the week containing `day`.
pub fn week_start(day: i64) -> i64 {
    day - weekday(day) as i64
}

/// ISO-8601 week number.
pub fn iso_week(day: i64) -> u32 {
    let thursday = day - weekday(day) as i64 + 3;
    let (y, _, _) = civil_from_days(thursday);
    let jan1 = days_from_civil(y, 1, 1);
    ((thursday - jan1) / 7 + 1) as u32
}

pub const MONTHS_DE: [&str; 12] = [
    "Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober",
    "November", "Dezember",
];
pub const MONTHS_EN: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];
pub const DAYS_DE: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
pub const DAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn month_name(m: u32) -> &'static str {
    let i = (m as usize).saturating_sub(1).min(11);
    either(MONTHS_EN[i], MONTHS_DE[i])
}

pub fn day_name(wd: u32) -> &'static str {
    let i = (wd as usize).min(6);
    either(DAYS_EN[i], DAYS_DE[i])
}

/// The day of the month as the language writes it in a date
pub fn day_number(d: u32) -> String {
    match lang() {
        "de" | "gsw" => format!("{}.", d),
        _ => format!("{}", d),
    }
}

/// Day and month, such as "5. Dezember" or "5 décembre"
pub fn day_month(d: u32, m: u32) -> String {
    match lang() {
        "es" => format!("{} de {}", d, month_name(m).to_lowercase()),
        "pl" => format!("{} {}", d, anyos_std::i18n::polish_month(m)),
        "fr" | "it" => format!("{} {}", d, month_name(m).to_lowercase()),
        _ => format!("{} {}", day_number(d), month_name(m)),
    }
}

/// The first letters of a month. In French, some months need four.
pub fn month_short(m: u32) -> String {
    match lang() {
        "fr" => month_name(m).to_lowercase().chars().take(if matches!(m, 1 | 2 | 6 | 7) { 4 } else { 3 }).collect(),
        "it" | "es" | "pl" => month_name(m).to_lowercase().chars().take(3).collect(),
        _ => month_name(m).chars().take(3).collect(),
    }
}

/// What stands in front of the number of a week
pub fn week_prefix() -> &'static str {
    match lang() {
        "de" | "gsw" => "KW ",
        "fr" | "it" | "es" => "S",
        "pl" => "T",
        _ => "W",
    }
}

pub fn fmt_time(min: i64) -> String {
    let md = minute_of_day(min);
    format!("{:02}:{:02}", md / 60, md % 60)
}

pub fn fmt_date(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{:02}.{:02}.{}", d, m, y)
}

/// Parse an iCalendar date or date-time: `YYYYMMDD`, `YYYYMMDDTHHMMSS[Z]`.
/// Returns (minutes, is_date_only, is_utc).
pub fn parse_ics(s: &str) -> Option<(i64, bool, bool)> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() < 8 || !b[..8].iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let num = |a: usize, n: usize| -> Option<u32> { s.get(a..a + n)?.parse().ok() };
    let y = num(0, 4)? as i32;
    let m = num(4, 2)?;
    let d = num(6, 2)?;
    if !(1..=12).contains(&m) || d == 0 || d > 31 {
        return None;
    }
    if b.len() >= 15 && b[8] == b'T' {
        let hh = num(9, 2)?;
        let mm = num(11, 2)?;
        let utc = b.len() >= 16 && b[15] == b'Z';
        Some((make(y, m, d, hh, mm), false, utc))
    } else {
        Some((make(y, m, d, 0, 0), true, false))
    }
}

pub fn fmt_ics_datetime(min: i64, utc: bool) -> String {
    let (y, m, d, hh, mm) = split(min);
    format!("{:04}{:02}{:02}T{:02}{:02}00{}", y, m, d, hh, mm, if utc { "Z" } else { "" })
}

pub fn fmt_ics_date(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{:04}{:02}{:02}", y, m, d)
}

/// Zone of the system, in the minutes this program works with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tz(pub Zone);

impl Tz {
    pub fn to_local(self, utc: i64) -> i64 {
        self.0.to_local(utc * 60).div_euclid(60)
    }
    pub fn to_utc(self, local: i64) -> i64 {
        self.0.to_utc(local * 60).div_euclid(60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn civil_roundtrip() {
        for d in [-1000i64, 0, 59, 11016, 20000, 25000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }
    #[test]
    fn weekdays() {
        assert_eq!(weekday(0), 3); // Thursday
        assert_eq!(weekday(days_from_civil(2026, 12, 18)), 4); // Friday
    }
    #[test]
    fn iso_weeks() {
        assert_eq!(iso_week(days_from_civil(2026, 1, 1)), 1);
        assert_eq!(iso_week(days_from_civil(2020, 12, 31)), 53);
        assert_eq!(iso_week(days_from_civil(2026, 12, 18)), 51);
    }
    #[test]
    fn months() {
        assert_eq!(add_months(days_from_civil(2026, 1, 31), 1), days_from_civil(2026, 2, 28));
        assert_eq!(add_months(days_from_civil(2026, 12, 15), 1), days_from_civil(2027, 1, 15));
        assert_eq!(add_months(days_from_civil(2026, 1, 15), -2), days_from_civil(2025, 11, 15));
    }
    #[test]
    fn ics_parse() {
        let (m, date, utc) = parse_ics("20261218T093000Z").unwrap();
        assert!(!date && utc);
        assert_eq!(split(m), (2026, 12, 18, 9, 30));
        assert!(parse_ics("20261218").unwrap().1);
    }
    #[test]
    fn central_europe_dst() {
        let tz = Tz(Zone::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap());
        // 2026-07-01 12:00 UTC => 14:00 local
        let u = make(2026, 7, 1, 12, 0);
        assert_eq!(tz.to_local(u), u + 120);
        assert_eq!(tz.to_utc(u + 120), u);
        // 2026-12-18 12:00 UTC => 13:00
        let w = make(2026, 12, 18, 12, 0);
        assert_eq!(tz.to_local(w), w + 60);
        assert_eq!(tz.to_utc(w + 60), w);
    }
}
