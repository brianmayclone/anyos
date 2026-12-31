// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The part of CSS that formatted text needs: values, and rules for elements and classes.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::{CENTIMETRE, HALF_POINT, INCH, LARGEST, POINT};
use libdocument::{Border, Colour, Length};

use crate::tokens::Attrs;

/// A dot of the screen: 96 are an inch.
pub const DOT: Length = INCH / 96;

/// Names and values in small letters, but fonts as they are.
pub type Values = Vec<(String, String)>;

pub fn values(text: &str) -> Values {
    let pairs = text.split(';').filter_map(|pair| pair.split_once(':')).take(200);
    let pair = |(name, value): (&str, &str)| {
        let name = name.trim().to_ascii_lowercase();
        let small = value.trim().to_ascii_lowercase();
        let end = small.trim_end_matches("!important").trim_end().len();
        let value = if name == "font-family" { String::from(&value.trim()[..end]) } else { String::from(&small[..end]) };
        (name, value)
    };
    pairs.map(pair).collect()
}

/// Rules with one element, one class or both. Others need the whole page.
#[derive(Default)]
pub struct Rules(BTreeMap<String, Values>);

const MOST_RULES: usize = 5000;
/// For one element or class.
const MOST_VALUES: usize = 100;

impl Rules {
    pub fn add(&mut self, text: &str) {
        let mut text = text.trim().trim_start_matches("<!--");
        while let Some((names, rest)) = text.split_once('{') {
            let names = names.rsplit("*/").next().unwrap_or("").trim();
            if names.starts_with('@') {
                text = behind(rest);
                continue;
            }
            let (inner, rest) = rest.split_once('}').unwrap_or((rest, ""));
            text = rest;
            let found = values(inner);
            for name in names.split(',').map(str::trim) {
                let simple = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
                if simple && self.0.len() < MOST_RULES {
                    let (tag, class) = name.split_once('.').map_or((name, None), |(tag, class)| (tag, Some(class)));
                    let key = [tag.to_ascii_lowercase().as_str(), class.map_or("", |_| "."), class.unwrap_or("")].concat();
                    let entry = self.0.entry(key).or_default();
                    for value in &found {
                        match entry.iter().position(|v| v.0 == value.0) {
                            Some(at) => entry[at].1.clone_from(&value.1),
                            None if entry.len() < MOST_VALUES => entry.push(value.clone()),
                            None => {}
                        }
                    }
                }
            }
        }
    }

    /// Everything that is said about an element, the most important last.
    pub fn of(&self, name: &str, attrs: &Attrs) -> Values {
        let mut all = Values::new();
        if !self.0.is_empty() {
            let mut put = |key: &str| all.extend(self.0.get(key).into_iter().flatten().cloned());
            put(name);
            let classes = attrs.get("class").unwrap_or("");
            for class in classes.split_ascii_whitespace().take(16) {
                put(&[".", class].concat());
                put(&[name, ".", class].concat());
            }
        }
        all.extend(values(attrs.get("style").unwrap_or("")));
        all
    }
}

/// The text after the closing brace of a block that may have blocks inside.
fn behind(text: &str) -> &str {
    let mut open = 1;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'{' => open += 1,
            b'}' => open -= 1,
            _ => {}
        }
        if open == 0 {
            return &text[at + 1..];
        }
    }
    ""
}

/// The number at the start, in thousandths, and what follows it.
pub fn number(text: &str) -> Option<(i64, &str)> {
    let (minus, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (mut value, mut places, mut any) = (0i64, None::<u32>, false);
    let mut end = digits.len();
    for (at, byte) in digits.bytes().enumerate() {
        match (byte, places) {
            (b'0'..=b'9', None) => value = (value * 10 + i64::from(byte - b'0')).min(100_000_000),
            (b'0'..=b'9', Some(n)) => {
                if n < 3 {
                    value = value * 10 + i64::from(byte - b'0');
                    places = Some(n + 1);
                }
            }
            (b'.', None) => {
                places = Some(0);
                continue;
            }
            _ => {
                end = at;
                break;
            }
        }
        any = true;
    }
    let value = value * 10i64.pow(3 - places.unwrap_or(0));
    any.then_some((if minus { -value } else { value }, digits[end..].trim()))
}

/// `em` is the size of the letters. Shares of the page have no length here.
pub fn length(text: &str, em: Length) -> Option<Length> {
    let (value, unit) = number(text)?;
    let unit = match unit {
        "px" => DOT,
        "pt" => POINT,
        "pc" => 12 * POINT,
        "in" => INCH,
        "cm" => CENTIMETRE,
        "mm" => CENTIMETRE / 10,
        "em" | "rem" => em,
        "ex" | "ch" => em / 2,
        "" if value == 0 => 0,
        _ => return None,
    };
    Some((value * unit / 1000).clamp(-LARGEST, LARGEST))
}

/// The size of letters in half points.
pub fn size(text: &str, now: u16) -> Option<u16> {
    let em = Length::from(now) * HALF_POINT;
    let found = match text {
        "xx-small" => 14,
        "x-small" => 15,
        "small" => 20,
        "medium" => 24,
        "large" => 27,
        "x-large" => 36,
        "xx-large" => 48,
        "smaller" => i64::from(now) * 5 / 6,
        "larger" => i64::from(now) * 6 / 5,
        _ => match number(text)? {
            (value, "%") => i64::from(now) * value / 100_000,
            _ => (length(text, em)? + HALF_POINT / 2) / HALF_POINT,
        },
    };
    (2..=3276).contains(&found).then_some(found as u16)
}

/// `Auto` for what is transparent. White is the paper itself.
pub fn ground(text: &str) -> Option<Colour> {
    // `background` may say more than the colour.
    let found = colour(text).or_else(|| text.split_ascii_whitespace().find_map(colour))?;
    Some(if found == Colour::Rgb(0xFF_FFFF) { Colour::Auto } else { found })
}

pub fn colour(text: &str) -> Option<Colour> {
    if matches!(text, "transparent" | "windowtext" | "auto" | "none") {
        return Some(Colour::Auto);
    }
    if let Some(hex) = text.strip_prefix('#') {
        let value = u32::from_str_radix(hex, 16).ok()?;
        let wide = |n: u32| (n >> 8 & 15) * 0x11_0000 | (n >> 4 & 15) * 0x1100 | (n & 15) * 0x11;
        return match hex.len() {
            3 => Some(Colour::Rgb(wide(value))),
            4 => Some(Colour::Rgb(wide(value >> 4))),
            6 => Some(Colour::Rgb(value)),
            8 => Some(if value & 0xFF == 0 { Colour::Auto } else { Colour::Rgb(value >> 8) }),
            _ => None,
        };
    }
    if let Some(inner) = text.strip_prefix("rgb").map(|t| t.trim_start_matches('a')).and_then(|t| t.strip_prefix('(')) {
        let mut parts = inner.trim_end_matches(')').split([',', ' ', '/']).filter(|p| !p.is_empty());
        let mut next = || {
            let (value, unit) = number(parts.next()?)?;
            Some((if unit == "%" { value * 255 / 100_000 } else { value / 1000 }).clamp(0, 255) as u32)
        };
        let rgb = next()? << 16 | next()? << 8 | next()?;
        let clear = parts.next().and_then(number).is_some_and(|a| a.0 == 0);
        return Some(if clear { Colour::Auto } else { Colour::Rgb(rgb) });
    }
    NAMED.iter().find(|n| n.0 == text).map(|n| Colour::Rgb(n.1))
}

const NAMED: &[(&str, u32)] = &[
    ("black", 0), ("white", 0xFF_FFFF), ("red", 0xFF_0000), ("green", 0x00_8000), ("blue", 0x00_00FF), ("gray", 0x80_8080), ("grey", 0x80_8080),
    ("silver", 0xC0_C0C0), ("orange", 0xFF_A500), ("yellow", 0xFF_FF00), ("purple", 0x80_0080), ("maroon", 0x80_0000), ("navy", 0x00_0080),
    ("teal", 0x00_8080), ("lime", 0x00_FF00), ("aqua", 0x00_FFFF), ("cyan", 0x00_FFFF), ("fuchsia", 0xFF_00FF), ("magenta", 0xFF_00FF),
    ("olive", 0x80_8000), ("brown", 0xA5_2A2A), ("pink", 0xFF_C0CB), ("gold", 0xFF_D700), ("darkred", 0x8B_0000), ("darkgreen", 0x00_6400),
    ("darkblue", 0x00_008B), ("lightgray", 0xD3_D3D3), ("lightgrey", 0xD3_D3D3), ("darkgray", 0xA9_A9A9), ("darkgrey", 0xA9_A9A9),
    ("lightblue", 0xAD_D8E6), ("lightgreen", 0x90_EE90), ("lightyellow", 0xFF_FFE0), ("violet", 0xEE_82EE), ("indigo", 0x4B_0082),
];

/// `1px solid #ccc`, in any order.
pub fn border(text: &str, em: Length) -> Option<Border> {
    let mut line = Border { width: 3 * DOT, colour: Colour::Auto, gap: 0 };
    let mut drawn = false;
    // Spaces inside of `rgb(1, 2, 3)` separate nothing.
    let mut depth = 0;
    let parts = text.split(|c: char| {
        depth += (c == '(') as i32 - (c == ')') as i32;
        c == ' ' && depth <= 0
    });
    for part in parts.filter(|p| !p.is_empty()) {
        match part {
            "none" | "hidden" => return Some(Border::default()),
            "solid" | "double" | "dotted" | "dashed" | "groove" | "ridge" | "inset" | "outset" => drawn = true,
            "thin" => line.width = DOT,
            "medium" => {}
            "thick" => line.width = 5 * DOT,
            _ => match length(part, em) {
                Some(width) => line.width = width.clamp(0, 12 * POINT),
                None => line.colour = colour(part).unwrap_or(line.colour),
            },
        }
    }
    drawn.then_some(if line.width == 0 { Border::default() } else { line })
}

/// The four sides of `margin` or `padding`: top, right, bottom, left.
pub fn sides(text: &str, em: Length) -> [Option<Length>; 4] {
    let mut parts = text.split_ascii_whitespace().map(|p| length(p, em));
    let top = parts.next().flatten();
    let right = parts.next().unwrap_or(top);
    let bottom = parts.next().unwrap_or(top);
    [top, right, bottom, parts.next().unwrap_or(right)]
}
