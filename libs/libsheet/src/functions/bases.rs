//! Numbers in other bases, and their bits.
use super::{num, text::say};
use crate::{calc::{Answer, Machine}, value::{Error, Value}};
use alloc::{format, string::String};

fn digits(mut number: u64, base: u64) -> String {
    let mut text = String::new();
    loop {
        text.insert(0, char::from_digit((number % base) as u32, base as u32).unwrap_or('0').to_ascii_uppercase());
        number /= base;
        if number == 0 {
            return text;
        }
    }
}

/// BIN, OCT and HEX have ten digits, the upper half of them is negative.
fn read(m: &Machine, value: &Value, base: u32) -> Answer<i64> {
    let text = m.text(value)?;
    if text.len() > 10 {
        return Err(Error::Num.into());
    }
    if text.is_empty() {
        return Ok(0);
    }
    let number = i64::from_str_radix(&text, base).map_err(|_| Error::Num)?;
    if text.starts_with(['+', '-']) {
        return Err(Error::Num.into());
    }
    let all = (base as i64).pow(10);
    Ok(if number >= all / 2 { number - all } else { number })
}

fn write(m: &Machine, number: i64, base: u32, places: Option<&Value>) -> Answer {
    let all = (base as i64).pow(10);
    if number < -all / 2 || number >= all / 2 {
        return Err(Error::Num.into());
    }
    let text = digits(if number < 0 { number + all } else { number } as u64, base as u64);
    let Some(places) = places.filter(|_| number >= 0) else { return say(&text) };
    let places = libm::trunc(m.number(places)?);
    if places < text.len() as f64 || places > 10.0 {
        return Err(Error::Num.into());
    }
    say(&format!("{text:0>width$}", width = places as usize))
}

pub(super) fn convert(m: &mut Machine, v: &[Value], from: u32, to: u32) -> Answer {
    let number = if from == 10 {
        let number = libm::trunc(m.number(&v[0])?);
        if libm::fabs(number) > 1e13 {
            return Err(Error::Num.into());
        }
        number as i64
    } else {
        read(m, &v[0], from)?
    };
    if to == 10 { num(number as f64) } else { write(m, number, to, v.get(1)) }
}

pub(super) fn base(m: &mut Machine, v: &[Value]) -> Answer {
    let (number, base, least) = (libm::trunc(m.number(&v[0])?), libm::trunc(m.number(&v[1])?), libm::trunc(v.get(2).map_or(Ok(0.0), |v| m.number(v))?));
    if !(0.0..9_007_199_254_740_992.0).contains(&number) || !(2.0..=36.0).contains(&base) || !(0.0..256.0).contains(&least) {
        return Err(Error::Num.into());
    }
    say(&format!("{:0>width$}", digits(number as u64, base as u64), width = least as usize))
}

pub(super) fn decimal(m: &mut Machine, v: &[Value]) -> Answer {
    let (text, base) = (m.text(&v[0])?, libm::trunc(m.number(&v[1])?));
    if !(2.0..=36.0).contains(&base) || text.len() > 255 {
        return Err(Error::Num.into());
    }
    let mut number = 0.0;
    for c in text.trim().chars() {
        number = number * base + c.to_digit(base as u32).ok_or(Error::Num)? as f64;
    }
    num(number)
}

const MOST: f64 = 281_474_976_710_656.0;

fn bits(m: &Machine, value: &Value) -> Answer<u64> {
    let number = m.number(value)?;
    if number < 0.0 || number >= MOST || number != libm::trunc(number) { Err(Error::Num.into()) } else { Ok(number as u64) }
}

pub(super) fn two(m: &mut Machine, v: &[Value], how: fn(u64, u64) -> u64) -> Answer {
    num(how(bits(m, &v[0])?, bits(m, &v[1])?) as f64)
}

pub(super) fn shift(m: &mut Machine, v: &[Value], left: bool) -> Answer {
    let (number, by) = (bits(m, &v[0])?, libm::trunc(m.number(&v[1])?));
    if libm::fabs(by) > 53.0 {
        return Err(Error::Num.into());
    }
    let by = if left { by } else { -by };
    let result = if by >= 0.0 { number as f64 * libm::pow(2.0, by) } else { (number >> (-by as u32)) as f64 };
    if result >= MOST { Err(Error::Num.into()) } else { num(result) }
}
