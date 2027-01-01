// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Values of cells, and how they are shown.

use crate::proto::Message;
use alloc::{format, string::{String, ToString}, sync::Arc};

/// A decimal number of up to 34 digits: `digits * 10^exponent`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decimal {
    pub digits: i128,
    pub exponent: i32,
}

impl Decimal {
    /// From the 16 bytes of a cell (IEEE 754, decimal128 with binary digits)
    pub fn from_bytes(bytes: [u8; 16]) -> Decimal {
        let bits = u128::from_le_bytes(bytes);
        let digits = (bits & ((1 << 113) - 1)) as i128;
        let exponent = (bits >> 113 & 0x3FFF) as i32 - 6176;
        Decimal { digits: if bits >> 127 == 1 { -digits } else { digits }, exponent }
    }

    pub fn to_f64(self) -> f64 {
        format!("{}e{}", self.digits, self.exponent).parse().unwrap_or(0.0)
    }

    /// Digits before and after the point, without the sign. `places` rounds, half away
    /// from zero. `None` if the number is too large to be written out.
    fn parts(self, places: Option<usize>) -> Option<(String, String)> {
        let mut digits = self.digits.unsigned_abs();
        let mut exponent = self.exponent;
        while exponent < 0 && digits % 10 == 0 && digits > 0 {
            digits /= 10;
            exponent += 1;
        }
        if digits == 0 {
            exponent = 0;
        }
        if let Some(places) = places {
            let places = places.min(30) as i32;
            if -exponent > places {
                let away = (-exponent - places) as u32;
                let by = 10u128.checked_pow(away);
                digits = by.map_or(0, |by| digits / by + u128::from(digits % by >= by.div_ceil(2)));
                exponent = -places;
            }
        }
        if exponent > 40 || exponent < -60 {
            return None;
        }
        let mut text = digits.to_string();
        text.extend((0..exponent).map(|_| '0'));
        let after = (-exponent).max(0) as usize;
        if text.len() <= after {
            text.insert_str(0, &"0".repeat(after + 1 - text.len()));
        }
        let mut rest = text.split_off(text.len() - after);
        if let Some(places) = places {
            rest.extend((rest.len()..places.min(30)).map(|_| '0'));
        }
        Some((text, rest))
    }
}

/// From an old cell. The shortest digits that mean this number are taken.
impl From<f64> for Decimal {
    fn from(number: f64) -> Decimal {
        let text = format!("{:e}", if number.is_finite() { number } else { 0.0 });
        let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let after = digits.split_once('.').map_or(0, |(_, rest)| rest.len() as i32);
        let digits: String = digits.chars().filter(|c| *c != '.').collect();
        Decimal { digits: digits.parse().unwrap_or(0), exponent: exponent.parse().unwrap_or(0) - after }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Empty,
    Number(Decimal),
    Currency(Decimal),
    /// Cells with the same text share it.
    Text(Arc<str>),
    /// The number of a text with formatting
    Rich(u64),
    /// Seconds since the beginning of 2001
    Date(f64),
    Bool(bool),
    /// In seconds
    Duration(f64),
    /// A formula without a result
    Error,
}

/// Signs of the language of the document
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signs {
    pub point: char,
    pub group: char,
}

impl Default for Signs {
    fn default() -> Self {
        Signs { point: '.', group: ',' }
    }
}

/// How values are shown, as the file states it
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Format<'a>(pub Message<'a>);

impl Format<'_> {
    fn kind(self) -> u64 {
        self.0.number(1).unwrap_or(0)
    }

    /// The number of the list of choices, if the cell is a menu
    pub(crate) fn menu(self) -> Option<u32> {
        self.0.number(39).filter(|_| self.kind() == 266).map(|list| list as u32)
    }

    fn number(self, number: Decimal, signs: Signs) -> Option<String> {
        // 253 and more: as many places as the number has
        let places = self.0.number(2).filter(|places| *places < 100).map(|places| places as usize);
        let (whole, rest) = number.parts(places)?;
        let mut out = String::new();
        for (n, digit) in whole.chars().enumerate() {
            if n > 0 && (whole.len() - n) % 3 == 0 && self.0.flag(5).unwrap_or(false) {
                out.push(signs.group);
            }
            out.push(digit);
        }
        if !rest.is_empty() {
            out.push(signs.point);
            out += &rest;
        }
        let zero = out.chars().all(|c| !matches!(c, '1'..='9'));
        // 2 and 3 put negative numbers into brackets.
        let brackets = matches!(self.0.number(4), Some(2 | 3));
        Some(match number.digits < 0 && !zero {
            true if brackets => format!("({out})"),
            true => format!("-{out}"),
            false => out,
        })
    }
}

/// The text of a value, and whether its format is fully followed. Texts with
/// formatting are empty here.
pub fn show(value: &Value, format: Option<Format>, signs: Signs) -> (String, bool) {
    let plain = Format::default();
    let format = format.unwrap_or(plain);
    match value {
        Value::Empty | Value::Rich(_) => (String::new(), true),
        Value::Text(text) => (text.to_string(), true),
        Value::Error => (String::from("⚠"), true),
        Value::Bool(yes) => (String::from(if *yes { "TRUE" } else { "FALSE" }), true),
        Value::Date(seconds) => match format.0.text(14).filter(|_| format.kind() == 261) {
            Some(pattern) => date(*seconds, &pattern),
            None => date(*seconds, "yyyy-MM-dd HH:mm"),
        },
        Value::Duration(seconds) => (duration(*seconds), format.kind() == 0),
        Value::Number(number) | Value::Currency(number) => {
            let raw = || format!("{}", number.to_f64());
            match format.kind() {
                258 => {
                    let share = Decimal { exponent: number.exponent.saturating_add(2), ..*number };
                    let text = format.number(share, signs);
                    (text.map_or_else(raw, |text| text + "%"), true)
                }
                257 => {
                    let code = format.0.text(3).unwrap_or_default();
                    let sign = match code.as_str() {
                        "EUR" => "€",
                        "USD" => "$",
                        "GBP" => "£",
                        "JPY" | "CNY" => "¥",
                        other => other,
                    };
                    let text = format.number(*number, signs).unwrap_or_else(raw);
                    (format!("{text}\u{A0}{sign}"), true)
                }
                263 => (String::from(if number.digits != 0 { "☑" } else { "☐" }), true),
                0 | 256 | 260 | 264..=266 => (format.number(*number, signs).unwrap_or_else(raw), true),
                _ => (plain.number(*number, signs).unwrap_or_else(raw), false),
            }
        }
    }
}

fn duration(seconds: f64) -> String {
    let sign = if seconds < 0.0 { "-" } else { "" };
    let mut rest = (if seconds < 0.0 { -seconds } else { seconds }) as u64;
    let mut out = String::from(sign);
    for (size, name) in [(604_800, "w"), (86_400, "d"), (3600, "h"), (60, "m"), (1, "s")] {
        if rest / size > 0 || (size == 1 && out.len() == sign.len()) {
            if out.len() > sign.len() {
                out.push(' ');
            }
            out += &format!("{}{name}", rest / size);
        }
        rest %= size;
    }
    out
}

/// Year, month and day of a number of days since 1970
fn day(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let (era, of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let part = (5 * of_year + 2) / 153;
    let month = if part < 10 { part + 3 } else { part - 9 };
    (year + era * 400 + i64::from(month <= 2), month as u32, (of_year - (153 * part + 2) / 5 + 1) as u32)
}

/// Follows a pattern as in "dd.MM.y". Names of days and months are English.
fn date(seconds: f64, pattern: &str) -> (String, bool) {
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
    ];
    const DAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    // Beyond the year 100000 there is only nonsense.
    let seconds = seconds.clamp(-1e12, 3e12) as i64 + 978_307_200;
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, of_month) = day(days);
    let (hour, minute, second) = (time / 3600, time / 60 % 60, time % 60);
    let (mut out, mut known) = (String::new(), true);
    let mut quoted = false;
    let mut signs = pattern.chars().peekable();
    while let Some(sign) = signs.next() {
        if sign == '\'' {
            if signs.next_if_eq(&'\'').is_some() {
                out.push('\'');
            } else {
                quoted = !quoted;
            }
            continue;
        }
        if quoted || !sign.is_ascii_alphabetic() {
            out.push(sign);
            continue;
        }
        let mut count = 1;
        while signs.next_if_eq(&sign).is_some() {
            count += 1;
        }
        let mut number = |number: i64| out += &format!("{number:0width$}", width = count.min(9));
        let month_name = MONTHS[month as usize - 1];
        let day_name = DAYS[days.rem_euclid(7) as usize];
        match sign {
            'y' | 'u' if count == 2 => number(year.rem_euclid(100)),
            'y' | 'u' => number(year),
            'M' | 'L' if count < 3 => number(i64::from(month)),
            'M' | 'L' => out += if count == 3 { &month_name[..3] } else { month_name },
            'd' => number(i64::from(of_month)),
            'E' | 'c' => out += if count < 4 { &day_name[..3] } else { day_name },
            'H' => number(hour),
            'k' => number(if hour == 0 { 24 } else { hour }),
            'h' => number((hour + 11) % 12 + 1),
            'K' => number(hour % 12),
            'm' => number(minute),
            's' => number(second),
            'S' => number(0),
            'a' => out += if hour < 12 { "AM" } else { "PM" },
            'G' => out += "AD",
            _ => known = false,
        }
        known &= !(matches!(sign, 'M' | 'L' | 'E' | 'c') && count > 2);
    }
    (out, known)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fields with small numbers, 5 and 4 as flags
    fn format(fields: &[(u8, u16)]) -> alloc::vec::Vec<u8> {
        fields.iter().flat_map(|(id, n)| [id << 3, (n & 127) as u8 | 128, (n >> 7) as u8]).collect()
    }

    fn shown(value: f64, fields: &[(u8, u16)]) -> String {
        let bytes = format(fields);
        show(&Value::Number(value.into()), Some(Format(Message(&bytes))), Signs { point: ',', group: '.' }).0
    }

    #[test]
    fn numbers() {
        assert_eq!(shown(1234567.891, &[(1, 256), (2, 2), (5, 1)]), "1.234.567,89");
        assert_eq!(shown(-1234.5, &[(1, 256), (2, 253)]), "-1234,5");
        assert_eq!(shown(-1234.5, &[(1, 256), (2, 0), (4, 2)]), "(1235)");
        assert_eq!(shown(0.125, &[(1, 258), (2, 1)]), "12,5%");
        assert_eq!(shown(0.004, &[(1, 256), (2, 2)]), "0,00");
        assert_eq!(shown(-0.004, &[(1, 256), (2, 2)]), "0,00");
        assert_eq!(shown(1.5, &[(1, 256), (2, 3)]), "1,500");
        assert_eq!(shown(1e300, &[(1, 256), (2, 2)]).len(), 301);
        assert_eq!(shown(1e-7, &[(1, 256), (2, 253)]), "0,0000001");
        assert_eq!(shown(0.0, &[]), "0");
        assert_eq!(shown(-1e-300, &[(1, 256), (2, 2)]), "0,00");
    }

    #[test]
    fn decimals() {
        // 0x3040 is an exponent of zero.
        let mut bytes = [0; 16];
        (bytes[0], bytes[14], bytes[15]) = (30, 0x40, 0x30);
        assert_eq!(Decimal::from_bytes(bytes), Decimal { digits: 30, exponent: 0 });
        (bytes[14], bytes[15]) = (0x3E, 0xB0);
        assert_eq!(Decimal::from_bytes(bytes), Decimal { digits: -30, exponent: -1 });
        assert_eq!(Decimal::from_bytes(bytes).to_f64(), -3.0);
        for all in [[0xFF; 16], [0x7F; 16]] {
            let number = Decimal::from_bytes(all);
            show(&Value::Number(number), None, Signs::default());
        }
    }

    #[test]
    fn dates() {
        assert_eq!(date(0.0, "dd.MM.y"), (String::from("01.01.2001"), true));
        assert_eq!(date(820_454_399.0, "d. MMMM y, HH:mm:ss 'Uhr'"), (String::from("31. December 2026, 23:59:59 Uhr"), false));
        assert_eq!(date(-86_400.0 * 366.0 * 101.0, "yyyy-MM-dd EEE").0.len(), 14);
        assert_eq!(date(0.0, "M/d/yy h:mm a").0, "1/1/01 12:00 AM");
        assert_eq!(duration(93_784.0), "1d 2h 3m 4s");
        assert_eq!(duration(0.0), "0s");
        for wild in [f64::MAX, f64::MIN] {
            date(wild, "yyyyyyyyyyyyyyyy-MM-dd");
            duration(wild);
        }
    }
}
