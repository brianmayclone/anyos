//! Digits of numbers. Spreadsheets show at most 15 of them and round these, not
//! the binary number behind: 2.675 becomes 2.68 although it is stored a little lower.
use crate::Locale;
use alloc::{format, string::{String, ToString}, vec::Vec};

/// A positive number as decimal digits: 0.d1d2d3… × 10^point.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Digits {
    /// 0 to 9 each, without zeros at the end; empty for zero
    pub list: Vec<u8>,
    pub point: i32,
}

impl Digits {
    /// With 15 digits. The sign is left out.
    pub fn of(number: f64) -> Digits {
        Self::with(number, 15)
    }
    pub fn with(number: f64, most: usize) -> Digits {
        if number == 0.0 || !number.is_finite() {
            return Digits { list: Vec::new(), point: 0 };
        }
        let text = format!("{:.*e}", most - 1, number.abs());
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let mut found = Digits { list: digits.bytes().filter(u8::is_ascii_digit).map(|d| d - b'0').collect(), point: power.parse::<i32>().unwrap_or(0) + 1 };
        found.trim();
        found
    }
    fn trim(&mut self) {
        while self.list.last() == Some(&0) {
            self.list.pop();
        }
        if self.list.is_empty() {
            self.point = 0;
        }
    }
    pub fn is_zero(&self) -> bool {
        self.list.is_empty()
    }
    /// Rounds to some digits after the point, half goes up.
    pub fn round(&mut self, decimals: i32) {
        let keep = self.point + decimals;
        if keep < 0 {
            self.list.clear();
        } else if (keep as usize) < self.list.len() {
            let up = self.list[keep as usize] >= 5;
            self.list.truncate(keep as usize);
            if up {
                let mut at = self.list.len();
                loop {
                    if at == 0 {
                        self.list.insert(0, 1);
                        self.point += 1;
                        break;
                    }
                    at -= 1;
                    if self.list[at] == 9 {
                        self.list[at] = 0;
                    } else {
                        self.list[at] += 1;
                        break;
                    }
                }
            }
        }
        self.trim();
    }
    /// The digit with the value 10^place.
    pub fn at(&self, place: i32) -> u8 {
        let index = self.point - 1 - place;
        if index < 0 { 0 } else { self.list.get(index as usize).copied().unwrap_or(0) }
    }
    /// How many digits stand after the point.
    pub fn decimals(&self) -> i32 {
        (self.list.len() as i32 - self.point).max(0)
    }
    pub fn plain(&self, decimal: char) -> String {
        let mut text = String::new();
        for place in (0..self.point.max(1)).rev() {
            text.push((b'0' + self.at(place)) as char);
        }
        for place in 1..=self.decimals() {
            if place == 1 {
                text.push(decimal);
            }
            text.push((b'0' + self.at(-place)) as char);
        }
        text
    }
    /// `1.5E+20`
    pub fn exponent(&self, decimal: char) -> String {
        let mut text = String::new();
        for (at, digit) in self.list.iter().enumerate() {
            if at == 1 {
                text.push(decimal);
            }
            text.push((b'0' + digit) as char);
        }
        let power = self.point - 1;
        text + &format!("E{}{:02}", if power < 0 { '-' } else { '+' }, power.abs())
    }
}

/// The shortest text that is exactly this number again, for files and formulas.
/// Very large and small ones get an exponent such as `1E+300`.
pub fn exact(number: f64) -> String {
    let size = number.abs();
    if number == 0.0 {
        return String::from("0");
    }
    if (1e-9..1e21).contains(&size) {
        return number.to_string();
    }
    let text = format!("{number:E}");
    match text.split_once('E') {
        Some((digits, power)) if !power.starts_with('-') => format!("{digits}E+{power}"),
        _ => text,
    }
}

/// The format `General`: as many digits as fit into `width` letters without the sign, at
/// most 15. A cell shows 11, a text made of a number has room for 20.
pub fn general(number: f64, width: usize, locale: &Locale) -> String {
    let mut digits = Digits::of(number);
    if digits.is_zero() {
        return String::from("0");
    }
    let width = width.max(1);
    let sign = if number < 0.0 { "-" } else { "" };
    let whole = digits.point.max(1) as usize;
    // Small numbers need an exponent when too few digits would be left
    let small = digits.point < -3 && digits.plain(locale.decimal).len() > width;
    if whole <= width && digits.point <= 15 && !small {
        let room = width as i32 - whole as i32 - 1;
        digits.round(room.max(0));
        if digits.point.max(1) as usize <= width {
            return if digits.is_zero() { String::from("0") } else { format!("{sign}{}", digits.plain(locale.decimal)) };
        }
    }
    let mut digits = Digits::of(number);
    // Room for `E+10` and the point
    let power = if (digits.point - 1).abs() >= 100 { 5 } else { 4 };
    let keep = (width as i32 - power - 1).clamp(1, 15);
    let decimals = keep - digits.point;
    digits.round(decimals);
    format!("{sign}{}", digits.exponent(locale.decimal))
}

/// Rounds like a person does, half away from zero, looking at 15 digits.
pub fn round(number: f64, decimals: i32) -> f64 {
    if number == 0.0 || !number.is_finite() || decimals > 330 {
        return number;
    }
    let mut digits = Digits::of(number);
    if digits.decimals() <= decimals && digits.point + decimals >= 0 && digits.list.len() as i32 - digits.point <= decimals {
        // 0.1 + 0.2 becomes 0.3, but digits after the 15th are not lost
        let plain = value(&digits, number < 0.0);
        return if libm::fabs(plain - number) <= libm::fabs(number) * f64::EPSILON { plain } else { number };
    }
    digits.round(decimals);
    value(&digits, number < 0.0)
}

/// Cuts digits off, or goes away from zero if anything was cut off.
pub fn cut(number: f64, decimals: i32, away: bool) -> f64 {
    if number == 0.0 || !number.is_finite() || decimals > 330 {
        return number;
    }
    let mut digits = Digits::of(number);
    let keep = digits.point.saturating_add(decimals);
    if keep >= digits.list.len() as i32 {
        return number;
    }
    digits.list.truncate(keep.max(0) as usize);
    if away {
        // One more at the last place that is kept
        let place = -decimals;
        let step = Digits { list: alloc::vec![1], point: place + 1 };
        if digits.list.is_empty() {
            return value(&step, number < 0.0);
        }
        digits.list.resize(keep as usize, 0);
        digits.list.push(9);
        digits.round(decimals);
    } else {
        digits.trim();
    }
    value(&digits, number < 0.0)
}

fn value(digits: &Digits, minus: bool) -> f64 {
    let list: String = digits.list.iter().map(|d| (b'0' + d) as char).collect();
    let size: f64 = if list.is_empty() { 0.0 } else { format!("0.{list}e{}", digits.point).parse().unwrap_or(0.0) };
    if minus && size != 0.0 { -size } else { size }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_numbers_come_back() {
        for number in [0.1, 1.0 / 3.0, 1e21, 1.5e-300, -2.5, 123456789012345680.0, f64::MAX, 5e-324, 1e-9] {
            assert_eq!(exact(number).parse::<f64>().unwrap(), number);
        }
        assert_eq!(exact(1e21), "1E+21");
        assert_eq!(exact(1e-10), "1E-10");
    }

    #[test]
    fn general_as_in_cells() {
        let en = Locale::of("en");
        for (number, text) in [
            (0.0, "0"), (1.0 / 3.0, "0.333333333"), (-1.0 / 3.0, "-0.333333333"), (12345678901.0, "12345678901"), (123456789012.0, "1.23457E+11"),
            (0.1 + 0.2, "0.3"), (1234.5678, "1234.5678"), (1e-5, "0.00001"), (0.000012345678, "1.23457E-05"), (1e100, "1E+100"), (99999999999.9, "1E+11"), (1234567.891234, "1234567.891"),
        ] {
            assert_eq!(general(number, 11, en), text, "{number}");
        }
        assert_eq!(general(1.0 / 3.0, 20, en), "0.333333333333333");
        assert_eq!(general(1.5, 20, Locale::of("de")), "1,5");
        assert_eq!(general(123456789012345.0, 20, en), "123456789012345");
        assert_eq!(general(1e15, 20, en), "1E+15");
    }

    #[test]
    fn cutting() {
        for (number, decimals, down, up) in [(3.14159, 2, 3.14, 3.15), (-3.14159, 2, -3.14, -3.15), (1999.0, -2, 1900.0, 2000.0), (5.0, -2, 0.0, 100.0), (2.5, 1, 2.5, 2.5), (0.001, 1, 0.0, 0.1), (9.99, 1, 9.9, 10.0), (4.35, 2, 4.35, 4.35), (76.9, 0, 76.0, 77.0)] {
            assert_eq!((cut(number, decimals, false), cut(number, decimals, true)), (down, up), "{number} {decimals}");
        }
    }

    #[test]
    fn rounding_as_people_do() {
        for (number, decimals, result) in [(2.675, 2, 2.68), (1.005, 2, 1.01), (-2.5, 0, -3.0), (0.5, 0, 1.0), (1234.5, -2, 1200.0), (1250.0, -2, 1300.0), (0.4, 0, 0.0), (99.995, 2, 100.0), (5.0, -1, 10.0), (4.0, -1, 0.0), (5.0, -2, 0.0), (1e300, 2, 1e300)] {
            assert_eq!(round(number, decimals), result, "{number} {decimals}");
        }
    }
}
