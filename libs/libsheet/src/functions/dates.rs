//! Dates and times.
use super::{num, of};
use crate::{calc::{Answer, Arg, Machine}, value::{Error, Value}};
use alloc::vec::Vec;
use libnumfmt::date::{self, Date};

/// Days between the two ways to count.
fn shift(m: &Machine) -> i64 {
    if m.book.from_1904 { 1462 } else { 0 }
}

/// A day as [`date`] counts it.
fn day(m: &Machine, value: &Value) -> Answer<i64> {
    let number = m.number(value)?;
    if number < 0.0 || number > date::LAST + 1.0 { Err(Error::Num.into()) } else { Ok(libm::floor(number) as i64 + shift(m)) }
}

/// And back.
fn give(m: &Machine, day: i64) -> Answer {
    let number = day - shift(m);
    if number < 0 || day as f64 > date::LAST { Err(Error::Num.into()) } else { num(number as f64) }
}

fn whole(m: &Machine, v: &[Value], at: usize, other: f64) -> Answer<f64> {
    Ok(libm::trunc(v.get(at).map_or(Ok(other), |v| m.number(v))?))
}

pub(super) fn date_(m: &mut Machine, v: &[Value]) -> Answer {
    let (mut year, month, days) = (whole(m, v, 0, 0.0)?, whole(m, v, 1, 0.0)?, whole(m, v, 2, 0.0)?);
    if (0.0..1900.0).contains(&year) {
        year += 1900.0;
    }
    if !(1900.0..10000.0).contains(&year) || libm::fabs(month) > 120_000.0 || libm::fabs(days) > 4e6 {
        return Err(Error::Num.into());
    }
    let months = year as i64 * 12 + month as i64 - 1;
    give(m, date::number(months.div_euclid(12) as i32, months.rem_euclid(12) as u32 + 1, 1) + days as i64 - 1)
}

pub(super) fn part(m: &mut Machine, v: &[Value], which: fn(Date) -> i64) -> Answer {
    num(which(date::date(day(m, &v[0])?)) as f64)
}

pub(super) fn clock(m: &mut Machine, v: &[Value], which: fn((u32, u32, u32)) -> u32) -> Answer {
    let number = m.number(&v[0])?;
    if number < 0.0 { Err(Error::Num.into()) } else { num(which(date::time(number)) as f64) }
}

pub(super) fn time(m: &mut Machine, v: &[Value]) -> Answer {
    let seconds = whole(m, v, 0, 0.0)? * 3600.0 + whole(m, v, 1, 0.0)? * 60.0 + whole(m, v, 2, 0.0)?;
    if seconds < 0.0 { Err(Error::Num.into()) } else { num(libm::fmod(seconds, 86_400.0) / 86_400.0) }
}

/// DATEVALUE and TIMEVALUE only read texts.
fn typed(m: &Machine, value: &Value) -> Answer<f64> {
    match value {
        Value::Text(text) => {
            let input = libnumfmt::input::read(text, m.book.locale, libm::floor(m.book.now) as i64).ok_or(Error::Value)?;
            let format = input.format.unwrap_or_default();
            if format.contains(['y', 'h']) || format.contains("mmm") { Ok(input.number) } else { Err(Error::Value.into()) }
        }
        _ => Err(Error::Value.into()),
    }
}

pub(super) fn date_value(m: &mut Machine, v: &[Value]) -> Answer {
    give(m, libm::floor(typed(m, &v[0])?) as i64)
}

pub(super) fn time_value(m: &mut Machine, v: &[Value]) -> Answer {
    let number = typed(m, &v[0])?;
    num(number - libm::floor(number))
}

pub(super) fn edate(m: &mut Machine, v: &[Value]) -> Answer {
    let (start, months) = (day(m, &v[0])?, whole(m, v, 1, 0.0)?.clamp(-1e6, 1e6));
    give(m, date::add_months(start, months as i64))
}

pub(super) fn eomonth(m: &mut Machine, v: &[Value]) -> Answer {
    let (start, months) = (day(m, &v[0])?, whole(m, v, 1, 0.0)?.clamp(-1e6, 1e6));
    let first = start - date::date(start).day as i64 + 1;
    give(m, date::add_months(first, months as i64 + 1) - 1)
}

/// From Monday 1 to Sunday 7, turned so that a week begins on another day.
fn weekday_from(day: i64, first: i64) -> i64 {
    (date::weekday(day) as i64 - first).rem_euclid(7) + 1
}

pub(super) fn weekday(m: &mut Machine, v: &[Value]) -> Answer {
    let day = day(m, &v[0])?;
    num(match whole(m, v, 1, 1.0)? as i32 {
        1 | 17 => weekday_from(day, 0),
        2 | 11 => weekday_from(day, 1),
        3 => weekday_from(day, 1) - 1,
        kind @ 12..=16 => weekday_from(day, kind as i64 - 10),
        _ => return Err(Error::Num.into()),
    } as f64)
}

pub(super) fn weeknum(m: &mut Machine, v: &[Value]) -> Answer {
    let day = day(m, &v[0])?;
    let first = match whole(m, v, 1, 1.0)? as i32 {
        1 | 17 => 0,
        2 | 11 => 1,
        kind @ 12..=16 => kind as i64 - 10,
        21 => return num(date::iso_week(day) as f64),
        _ => return Err(Error::Num.into()),
    };
    // The first week has the 1 January
    let january = date::number(date::date(day).year, 1, 1);
    num(((day - january + weekday_from(january, first) - 1) / 7 + 1) as f64)
}

pub(super) fn iso_week(m: &mut Machine, v: &[Value]) -> Answer {
    num(date::iso_week(day(m, &v[0])?) as f64)
}

pub(super) fn days(m: &mut Machine, v: &[Value]) -> Answer {
    num((day(m, &v[0])? - day(m, &v[1])?) as f64)
}

fn is_month_end(d: Date) -> bool {
    d.day == date::days_of_month(d.year, d.month)
}

/// Every month has 30 days, `european` treats the 31st alike at both ends.
fn days_360(from: i64, to: i64, european: bool) -> i64 {
    let (mut a, mut b) = (date::date(from), date::date(to));
    if european {
        a.day = a.day.min(30);
        b.day = b.day.min(30);
    } else {
        if is_month_end(a) {
            a.day = 30;
        }
        if b.day == 31 {
            if a.day < 30 {
                // The first of the next month
                b = date::date(to + 1);
            } else {
                b.day = 30;
            }
        }
    }
    (b.year - a.year) as i64 * 360 + (b.month as i64 - a.month as i64) * 30 + b.day as i64 - a.day as i64
}

pub(super) fn days360(m: &mut Machine, v: &[Value]) -> Answer {
    let european = v.get(2).map_or(Ok(false), |v| m.truth(v))?;
    num(days_360(day(m, &v[0])?, day(m, &v[1])?, european) as f64)
}

pub(super) fn yearfrac(m: &mut Machine, v: &[Value]) -> Answer {
    let (one, other) = (day(m, &v[0])?, day(m, &v[1])?);
    let (from, to) = (one.min(other), one.max(other));
    let count = (to - from) as f64;
    num(match whole(m, v, 2, 0.0)? as i32 {
        0 => {
            let (mut a, mut b) = (date::date(from), date::date(to));
            let february = |d: Date| d.month == 2 && is_month_end(d);
            if february(a) && february(b) {
                b.day = 30;
            }
            if february(a) || a.day == 31 {
                a.day = 30;
            }
            if b.day == 31 && a.day == 30 {
                b.day = 30;
            }
            ((b.year - a.year) as f64 * 360.0 + (b.month as f64 - a.month as f64) * 30.0 + b.day as f64 - a.day as f64) / 360.0
        }
        1 => {
            let (a, b) = (date::date(from), date::date(to));
            let within = a.year == b.year || a.year + 1 == b.year && (a.month, a.day) >= (b.month, b.day);
            if within {
                let leap_day = (a.year..=b.year).filter(|y| date::is_leap(*y)).any(|y| (from..=to).contains(&date::number(y, 2, 29)));
                count / if a.year == b.year && date::is_leap(a.year) || a.year != b.year && leap_day { 366.0 } else { 365.0 }
            } else {
                let years = (b.year - a.year + 1) as f64;
                count / ((date::number(b.year + 1, 1, 1) - date::number(a.year, 1, 1)) as f64 / years)
            }
        }
        2 => count / 360.0,
        3 => count / 365.0,
        4 => days_360(from, to, true) as f64 / 360.0,
        _ => return Err(Error::Num.into()),
    })
}

pub(super) fn datedif(m: &mut Machine, v: &[Value]) -> Answer {
    let (from, to) = (day(m, &v[0])?, day(m, &v[1])?);
    if from > to {
        return Err(Error::Num.into());
    }
    let (a, b) = (date::date(from), date::date(to));
    let months = (b.year - a.year) as i64 * 12 + b.month as i64 - a.month as i64 - (b.day < a.day) as i64;
    num(match m.text(&v[2])?.to_uppercase().as_str() {
        "D" => to - from,
        "M" => months,
        "Y" => months.div_euclid(12),
        "YM" => months.rem_euclid(12),
        "MD" => {
            if b.day >= a.day {
                b.day as i64 - a.day as i64
            } else {
                // From the same day in the month before
                let (year, month) = if b.month == 1 { (b.year - 1, 12) } else { (b.year, b.month - 1) };
                to - date::number(year, month, a.day as i64)
            }
        }
        "YD" => {
            let year = b.year - ((b.month, b.day) < (a.month, a.day)) as i32;
            to - date::number(year, a.month, a.day as i64)
        }
        _ => return Err(Error::Num.into()),
    } as f64)
}

/// Days without work: of the week from Monday, and holidays, sorted.
struct Free {
    week: [bool; 7],
    holidays: Vec<i64>,
}

impl Free {
    fn new(m: &mut Machine, week: Option<&Arg>, holidays: Option<&Arg>) -> Answer<Free> {
        let mut free = Free { week: [false, false, false, false, false, true, true], holidays: Vec::new() };
        match week {
            None | Some(Arg::Missing) => {}
            Some(arg) => match m.value(arg)? {
                Value::Text(text) => {
                    if text.len() != 7 || !text.bytes().all(|b| matches!(b, b'0' | b'1')) {
                        return Err(Error::Value.into());
                    }
                    text.bytes().enumerate().for_each(|(at, b)| free.week[at] = b == b'1');
                }
                value => {
                    let kind = libm::trunc(m.number(&value)?) as i32;
                    free.week = [false; 7];
                    match kind {
                        1..=7 => {
                            free.week[(kind as usize + 4) % 7] = true;
                            free.week[(kind as usize + 5) % 7] = true;
                        }
                        11..=17 => free.week[(kind as usize - 11 + 6) % 7] = true,
                        _ => return Err(Error::Num.into()),
                    }
                }
            },
        }
        if let Some(arg) = holidays.filter(|a| !matches!(a, Arg::Missing)) {
            let offset = shift(m);
            for value in m.array(arg)?.values.iter().filter(|v| !v.is_empty()) {
                free.holidays.push(libm::floor(m.number(value)?) as i64 + offset);
            }
            free.holidays.sort_unstable();
            free.holidays.dedup();
        }
        Ok(free)
    }
    fn is_free(&self, day: i64) -> bool {
        self.week[(date::weekday(day) as usize + 6) % 7] || self.holidays.binary_search(&day).is_ok()
    }
}

fn first_day(m: &mut Machine, arg: &Arg) -> Answer<i64> {
    let value = m.value(arg)?;
    day(m, &value)
}

fn working_days(m: &mut Machine, args: &[Arg], week: Option<&Arg>, holidays: Option<&Arg>) -> Answer<Arg> {
    let (one, other) = (first_day(m, &args[0])?, first_day(m, &args[1])?);
    let free = Free::new(m, week, holidays)?;
    let count = (one.min(other)..=one.max(other)).filter(|d| !free.is_free(*d)).count() as f64;
    of(num(if one > other { -count } else { count }))
}

pub(super) fn networkdays(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    working_days(m, args, None, args.get(2))
}
pub(super) fn networkdays_intl(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    working_days(m, args, args.get(2), args.get(3))
}

fn after_working_days(m: &mut Machine, args: &[Arg], week: Option<&Arg>, holidays: Option<&Arg>) -> Answer<Arg> {
    let mut day = first_day(m, &args[0])?;
    let count = m.value(&args[1]).and_then(|v| m.number(&v))?;
    let mut left = libm::trunc(count).clamp(-4e6, 4e6) as i64;
    let free = Free::new(m, week, holidays)?;
    if free.week == [true; 7] {
        return Err(Error::Value.into());
    }
    let step = left.signum();
    while left != 0 {
        day += step;
        if day < 0 || day as f64 > date::LAST {
            return Err(Error::Num.into());
        }
        if !free.is_free(day) {
            left -= step;
        }
    }
    of(give(m, day))
}

pub(super) fn workday(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    after_working_days(m, args, None, args.get(2))
}
pub(super) fn workday_intl(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    after_working_days(m, args, args.get(2), args.get(3))
}
