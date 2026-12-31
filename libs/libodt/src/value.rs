// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Values of attributes, in both directions.

use alloc::{format, string::String};
use libdocument::length::{CENTIMETRE, INCH, LARGEST, POINT};
use libdocument::{Border, Colour, Length, NumberKind};

/// A number with up to nine digits behind the point, times `unit`, rounded.
fn scaled(text: &str, unit: i64) -> Option<i64> {
    let (minus, text) = text.strip_prefix('-').map_or((false, text), |rest| (true, rest));
    let text = text.strip_prefix('+').unwrap_or(text);
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() && part.is_empty() || !digits(whole) || !digits(part) {
        return None;
    }
    // More than this is beyond every length.
    let whole: i64 = if whole.is_empty() { 0 } else { whole.parse::<i64>().unwrap_or(1 << 30).min(1 << 30) };
    let part = &part[..part.len().min(9)];
    let scale = 10i64.pow(part.len() as u32);
    let part: i64 = if part.is_empty() { 0 } else { part.parse().ok()? };
    let value = whole * unit + (part * unit + scale / 2) / scale;
    Some(if minus { -value } else { value })
}

/// A length such as "2.5cm".
pub fn length(text: &str) -> Option<Length> {
    let text = text.trim();
    let at = text.len().saturating_sub(2);
    let unit = match text.get(at..)? {
        "" => return None,
        "cm" => CENTIMETRE,
        "mm" => CENTIMETRE / 10,
        "in" => INCH,
        "pt" => POINT,
        "pc" => 12 * POINT,
        "px" => INCH / 96,
        _ => return text.bytes().all(|b| matches!(b, b'0' | b'.')).then_some(0),
    };
    scaled(&text[..at], unit).map(|value| value.clamp(-LARGEST, LARGEST))
}

/// In thousandths
pub fn percent(text: &str) -> Option<i64> {
    scaled(text.trim().strip_suffix('%')?, 10)
}

/// Exact to the last unit when it is read again.
pub fn to_length(length: Length) -> String {
    let sign = if length < 0 { "-" } else { "" };
    let length = length.unsigned_abs();
    let unit = CENTIMETRE as u64;
    let part = ((length % unit) * 1_000_000 + unit / 2) / unit;
    let (whole, part) = if part == 1_000_000 { (length / unit + 1, 0) } else { (length / unit, part) };
    let mut text = format!("{sign}{whole}.{part:06}");
    text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    text + "cm"
}

/// In points with at most three digits, for borders and letters.
pub fn to_points(length: Length) -> String {
    let thousandths = libdocument::length::part(length, 1000, POINT);
    let sign = if thousandths < 0 { "-" } else { "" };
    let thousandths = thousandths.unsigned_abs();
    let mut text = format!("{sign}{}.{:03}", thousandths / 1000, thousandths % 1000);
    text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    text + "pt"
}

pub fn colour(text: &str) -> Option<Colour> {
    match text.strip_prefix('#') {
        Some(hex) if hex.len() == 6 => u32::from_str_radix(hex, 16).ok().map(Colour::Rgb),
        None if text == "transparent" => Some(Colour::Auto),
        _ => None,
    }
}

pub fn to_colour(colour: Colour) -> String {
    match colour {
        Colour::Auto => "transparent".into(),
        Colour::Rgb(value) => format!("#{:06x}", value & 0xFF_FFFF),
    }
}

/// "0.5pt solid #000000", in any order. The second value says whether nothing is lost.
pub fn border(text: &str) -> (Border, bool) {
    let mut border = Border { width: POINT / 4 * 3, colour: Colour::Auto, gap: 0 };
    let mut plain = true;
    for word in text.split_ascii_whitespace() {
        match word {
            "none" | "hidden" => return (Border::default(), true),
            "solid" => {}
            "thin" => border.width = POINT / 4 * 3,
            "thick" => border.width = 3 * POINT,
            _ => {
                if let Some(colour) = colour(word) {
                    // Programs write black for the colour of the text.
                    border.colour = if colour == Colour::Rgb(0) { Colour::Auto } else { colour };
                } else if let Some(width) = length(word) {
                    border.width = width.max(0);
                } else {
                    plain = false;
                }
            }
        }
    }
    (border, plain)
}

pub fn to_border(border: &Border) -> String {
    if border.width <= 0 {
        return "none".into();
    }
    let colour = if border.colour == Colour::Auto { Colour::Rgb(0) } else { border.colour };
    format!("{} solid {}", to_points(border.width), to_colour(colour))
}

/// `style:num-format`
pub fn number_kind(text: &str) -> NumberKind {
    match text {
        "" => NumberKind::None,
        "a" => NumberKind::LowerLetter,
        "A" => NumberKind::UpperLetter,
        "i" => NumberKind::LowerRoman,
        "I" => NumberKind::UpperRoman,
        "01, 02, 03, ..." => NumberKind::DecimalZero,
        _ => NumberKind::Decimal,
    }
}

pub fn to_number_kind(kind: NumberKind) -> &'static str {
    match kind {
        NumberKind::Decimal => "1",
        NumberKind::DecimalZero => "01, 02, 03, ...",
        NumberKind::LowerLetter => "a",
        NumberKind::UpperLetter => "A",
        NumberKind::LowerRoman => "i",
        NumberKind::UpperRoman => "I",
        NumberKind::Bullet | NumberKind::None => "",
    }
}

pub fn number(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

pub fn is_true(text: Option<&str>) -> bool {
    text == Some("true")
}

/// The name of a style as XML allows it: "Heading 1" is "Heading_20_1".
pub fn style_name(text: &str) -> String {
    let mut name = String::new();
    for c in text.chars() {
        let first = name.is_empty();
        if c.is_alphabetic() || c == '_' && !first || !first && (c.is_ascii_digit() || matches!(c, '-' | '.')) {
            name.push(c);
        } else {
            name += &format!("_{:x}_", c as u32);
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_go_there_and_back() {
        for value in [0, 1, -1, 635, 12700, 359_999, 360_000, -9_144_001, 123_456_789, LARGEST] {
            assert_eq!(length(&to_length(value)), Some(value), "{}", to_length(value));
        }
        assert_eq!(length("1in"), Some(INCH));
        assert_eq!(length("0"), Some(0));
        assert_eq!(length(".5pt"), Some(POINT / 2));
        assert_eq!((length("cm"), length("ä"), length("1e5cm"), length("--1cm")), (None, None, None, None));
        assert_eq!(length("99999999999999999999cm"), Some(LARGEST));
        assert_eq!(percent("108%"), Some(1080));
        assert_eq!(border("0.5pt solid #ff0000"), (Border { width: POINT / 2, colour: Colour::Rgb(0xFF0000), gap: 0 }, true));
        assert!(!border("1pt double #ff0000").1);
        assert_eq!(style_name("Heading 1"), "Heading_20_1");
    }
}
