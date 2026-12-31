//! Numbers with a unit in a text field. They are whole hundredths, so that
//! "1,25 cm" stays what it is.

use alloc::format;
use alloc::string::String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub least: i32,
    pub most: i32,
    /// One press of a button.
    pub step: i32,
}

impl Range {
    /// The next multiple of the step above or below.
    pub fn next(&self, value: i32, up: bool) -> i32 {
        let step = self.step.max(1);
        let below = value.div_euclid(step) * step;
        let next = match (up, below == value) {
            (true, _) => below.saturating_add(step),
            (false, true) => below.saturating_sub(step),
            (false, false) => below,
        };
        next.clamp(self.least, self.most)
    }
}

/// `comma` stands between whole and part in this language.
pub fn shown(value: i32, unit: &str, comma: char) -> String {
    let (whole, part) = (value.unsigned_abs() / 100, value.unsigned_abs() % 100);
    let sign = if value < 0 { "\u{2212}" } else { "" };
    let mut out = format!("{sign}{whole}");
    if part > 0 {
        out.push(comma);
        out += if part % 10 == 0 { format!("{}", part / 10) } else { format!("{part:02}") }.as_str();
    }
    if !unit.is_empty() {
        // The degree and percent signs of all supported languages have one too.
        out.push('\u{a0}');
        out += unit;
    }
    out
}

/// Takes point and comma, and any unit or none. Nothing if it is no number.
pub fn typed(text: &str) -> Option<i32> {
    let text = text.trim();
    let (negative, text) = match text.strip_prefix(['-', '\u{2212}']) {
        Some(rest) => (true, rest.trim_start()),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let mut value: i64 = 0;
    let mut places: Option<u32> = None;
    let mut digits = 0;
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match (letter, places) {
            ('0'..='9', None) => value = (value * 10 + (letter as i64 - 48)).min(1 << 40),
            ('0'..='9', Some(n)) => {
                if n < 2 {
                    value = value * 10 + (letter as i64 - 48);
                }
                places = Some(n + 1);
            }
            ('.' | ',', None) => {
                places = Some(0);
                continue;
            }
            (' ' | '\u{a0}' | '\u{202f}', _) if digits > 0 => {
                let more = letters.as_str().trim_start().starts_with(|c: char| c.is_ascii_digit());
                match (more, places) {
                    (false, _) => break,
                    // "1 250" is one number in French and Polish.
                    (true, None) => continue,
                    (true, Some(_)) => return None,
                }
            }
            _ if digits > 0 && letter.is_alphabetic() || matches!(letter, '%' | '°' | '"') => break,
            _ => return None,
        }
        digits += 1;
    }
    if digits == 0 {
        return None;
    }
    for _ in places.unwrap_or(0).min(2)..2 {
        value *= 10;
    }
    let value = value.min(i32::MAX as i64) as i32;
    Some(if negative { -value } else { value })
}
