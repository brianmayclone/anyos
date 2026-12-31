//! Dates as numbers of days since 1899-12-30, times as parts of a day.
//!
//! Excel counts a 29 February 1900 that never was, so its days before March 1900 have
//! numbers that are one higher. As in LibreOffice, they are not changed here.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    /// 1 to 12
    pub month: u32,
    pub day: u32,
}

/// Last day of the year 9999
pub const LAST: f64 = 2_958_465.0;

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_of_month(year: i32, month: u32) -> u32 {
    match month {
        2 => 28 + is_leap(year) as u32,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1899-12-30. Any day number is allowed, the 0 is the last of the month before.
pub fn number(year: i32, month: u32, day: i64) -> i64 {
    // Years begin in March, so the leap day is the last one
    let shifted = year as i64 - (month <= 2) as i64;
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    let of_year = (153 * ((month as i64 + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 693_899
}

pub fn date(number: i64) -> Date {
    let days = number + 693_899;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let years = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * years + years / 4 - years / 100);
    let shifted = (5 * of_year + 2) / 153;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 } as u32;
    Date { year: (years + era * 400) as i32 + (month <= 2) as i32, month, day: (of_year - (153 * shifted + 2) / 5 + 1) as u32 }
}

/// The number of a date that exists.
pub fn checked(year: i32, month: u32, day: u32) -> Option<i64> {
    ((1..=12).contains(&month) && day >= 1 && day <= days_of_month(year, month) && (0..=9999).contains(&year)).then(|| number(year, month, day as i64))
}

/// Months later. The day stays, or is the last one of a shorter month.
pub fn add_months(from: i64, months: i64) -> i64 {
    let start = date(from);
    let count = start.year as i64 * 12 + start.month as i64 - 1 + months;
    let (year, month) = (count.div_euclid(12) as i32, count.rem_euclid(12) as u32 + 1);
    number(year, month, start.day.min(days_of_month(year, month)) as i64)
}

/// 0 is Sunday.
pub fn weekday(number: i64) -> u32 {
    (number + 6).rem_euclid(7) as u32
}

/// Week of ISO 8601: weeks begin on Monday, the first one has the 4 January.
pub fn iso_week(of: i64) -> u32 {
    let thursday = of - (weekday(of) as i64 + 6) % 7 + 3;
    let first = number(date(thursday).year, 1, 1);
    ((thursday - first) / 7 + 1) as u32
}

/// Two digits of a year: 0 to 29 are 2000 to 2029, the rest is in the last century.
pub fn full_year(year: i32) -> i32 {
    match year {
        0..=29 => year + 2000,
        30..=99 => year + 1900,
        _ => year,
    }
}

/// Hours, minutes, seconds and the day, which one is added to when the time rounds up.
/// `parts` is how many parts of a second are shown, 1 for whole seconds.
pub(crate) fn clock(time: f64, parts: u64) -> (i64, u64) {
    let day = libm::floor(time);
    let units = libm::floor((time - day) * 86_400.0 * parts as f64 + 0.5) as u64;
    let whole = 86_400 * parts;
    if units >= whole { (day as i64 + 1, units - whole) } else { (day as i64, units) }
}

/// Hour, minute and second of a number, rounded to seconds.
pub fn time(number: f64) -> (u32, u32, u32) {
    let seconds = clock(number, 1).1 as u32;
    (seconds / 3600, seconds / 60 % 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days() {
        assert_eq!(number(1899, 12, 30), 0);
        assert_eq!(number(1900, 3, 1), 61);
        assert_eq!(number(2026, 12, 31), 46387);
        assert_eq!(number(9999, 12, 31), LAST as i64);
        for day in -800_000..3_000_000 {
            let d = date(day);
            assert_eq!(number(d.year, d.month, d.day as i64), day);
        }
        assert_eq!(weekday(46387), 4); // a Thursday
        assert_eq!(iso_week(46387), 53);
        assert_eq!(iso_week(number(2027, 1, 4)), 1);
        assert_eq!(date(add_months(number(2024, 1, 31), 1)), Date { year: 2024, month: 2, day: 29 });
        assert_eq!(time(0.999999999), (0, 0, 0));
        assert_eq!(time(0.5), (12, 0, 0));
    }
}
