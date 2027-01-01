// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Values of attributes, in both directions.

use alloc::{format, string::String};
use libdocument::length::{bounded, Length, CENTIMETRE, INCH, POINT, TWIP};
use libdocument::{Border, Colour, NumberKind, Underline};
use libopc::xml::Tag;

/// `<w:b/>` and `w:val="1"` are on, `w:val="0"` is off.
pub fn on(tag: &Tag) -> bool {
    is_on(tag.attr("w", "val"))
}

pub fn is_on(value: Option<&str>) -> bool {
    !matches!(value, Some("0" | "false" | "off"))
}

pub fn number(text: &str) -> Option<i64> {
    let text = text.trim();
    // Some programs write fractions where whole numbers belong.
    text.split('.').next()?.parse().ok()
}

pub fn attr_number(tag: &Tag, name: &str) -> Option<i64> {
    number(tag.attr("w", name)?)
}

/// Twips, or a number with a unit such as "2.5cm".
pub fn twips(text: &str) -> Option<Length> {
    let text = text.trim();
    let unit = match text.get(text.len().saturating_sub(2)..).unwrap_or("") {
        "mm" => CENTIMETRE / 10,
        "cm" => CENTIMETRE,
        "in" => INCH,
        "pt" => POINT,
        "pc" | "pi" => 12 * POINT,
        _ => return Some(bounded(number(text)?, TWIP)),
    };
    let (whole, part) = text[..text.len() - 2].split_once('.').unwrap_or((&text[..text.len() - 2], ""));
    let part = part.get(..part.len().min(4))?;
    let scale = 10i64.pow(part.len() as u32);
    let digits: i64 = format!("{whole}{part}").parse().ok()?;
    Some(bounded(digits, unit) / scale)
}

pub fn attr_twips(tag: &Tag, name: &str) -> Option<Length> {
    twips(tag.attr("w", name)?)
}

/// Rounded to whole twips.
pub fn to_twips(length: Length) -> i64 {
    libdocument::length::part(length, 1, TWIP)
}

pub fn colour(text: &str) -> Option<Colour> {
    match text {
        "auto" => Some(Colour::Auto),
        _ if text.len() == 6 => u32::from_str_radix(text, 16).ok().map(Colour::Rgb),
        _ => None,
    }
}

pub fn hex(colour: Colour) -> String {
    match colour {
        Colour::Auto => "auto".into(),
        Colour::Rgb(value) => format!("{:06X}", value & 0xFF_FFFF),
    }
}

/// A border element. The width is in eighths of a point, the gap in points.
pub fn border(tag: &Tag) -> Border {
    if matches!(tag.attr("w", "val"), None | Some("nil" | "none")) {
        return Border::default();
    }
    let double = matches!(tag.attr("w", "val"), Some("double"));
    let width = bounded(attr_number(tag, "sz").unwrap_or(4).clamp(2, 255), POINT) / 8;
    Border {
        width: if double { 3 * width } else { width },
        colour: tag.attr("w", "color").and_then(colour).unwrap_or_default(),
        gap: bounded(attr_number(tag, "space").unwrap_or(0).clamp(0, 31), POINT),
    }
}

/// Kinds of borders that come out as a plain line.
pub fn is_plain_border(tag: &Tag) -> bool {
    matches!(tag.attr("w", "val"), None | Some("nil" | "none" | "single" | "thick"))
}

const HIGHLIGHTS: [(&str, u32); 16] = [
    ("yellow", 0xFFFF00), ("green", 0x00FF00), ("cyan", 0x00FFFF), ("magenta", 0xFF00FF), ("blue", 0x0000FF), ("red", 0xFF0000),
    ("darkBlue", 0x000080), ("darkCyan", 0x008080), ("darkGreen", 0x008000), ("darkMagenta", 0x800080), ("darkRed", 0x800000),
    ("darkYellow", 0x808000), ("darkGray", 0x808080), ("lightGray", 0xC0C0C0), ("black", 0x000000), ("white", 0xFFFFFF),
];

pub fn highlight(name: &str) -> Option<Colour> {
    HIGHLIGHTS.iter().find(|(known, _)| *known == name).map(|(_, value)| Colour::Rgb(*value))
}

pub fn highlight_name(colour: Colour) -> Option<&'static str> {
    HIGHLIGHTS.iter().find(|(_, value)| Colour::Rgb(*value) == colour).map(|(name, _)| *name)
}

pub fn underline(name: &str) -> Underline {
    match name {
        "none" => Underline::None,
        "double" => Underline::Double,
        "thick" => Underline::Thick,
        "dotted" | "dottedHeavy" => Underline::Dotted,
        "words" => Underline::Words,
        _ if name.contains("ash") => Underline::Dashed,
        _ if name.contains("av") => Underline::Wave,
        _ => Underline::Single,
    }
}

pub fn underline_name(line: Underline) -> &'static str {
    match line {
        Underline::None => "none",
        Underline::Single => "single",
        Underline::Double => "double",
        Underline::Thick => "thick",
        Underline::Dotted => "dotted",
        Underline::Dashed => "dash",
        Underline::Wave => "wave",
        Underline::Words => "words",
    }
}

const NUMBERS: [(&str, NumberKind); 8] = [
    ("decimal", NumberKind::Decimal), ("decimalZero", NumberKind::DecimalZero), ("lowerLetter", NumberKind::LowerLetter),
    ("upperLetter", NumberKind::UpperLetter), ("lowerRoman", NumberKind::LowerRoman), ("upperRoman", NumberKind::UpperRoman),
    ("bullet", NumberKind::Bullet), ("none", NumberKind::None),
];

pub fn number_kind(name: &str) -> NumberKind {
    NUMBERS.iter().find(|(known, _)| *known == name).map_or(NumberKind::Decimal, |(_, kind)| *kind)
}

pub fn number_name(kind: NumberKind) -> &'static str {
    NUMBERS.iter().find(|(_, known)| *known == kind).map_or("decimal", |(name, _)| name)
}

/// A letter of a symbol font as the letter that looks the same everywhere.
pub fn symbol(font: &str, letter: char) -> Option<char> {
    let code = match letter as u32 {
        code @ 0xF020..=0xF0FF => code - 0xF000,
        code => code,
    };
    let known: &[(u32, char)] = match font {
        "Symbol" => &[(0xB7, '•'), (0x2D, '−'), (0xAE, '→'), (0xAC, '←'), (0xB3, '≥'), (0xA3, '≤'), (0xB1, '±'), (0xB4, '×'), (0xB9, '≠'),
            (0xA5, '∞'), (0xD6, '√'), (0xE5, '∑'), (0x61, 'α'), (0x62, 'β'), (0x67, 'γ'), (0x64, 'δ'), (0x6C, 'λ'), (0x6D, 'μ'), (0x70, 'π'),
            (0x57, 'Ω'), (0x44, 'Δ'), (0xDE, '⇒'), (0xDB, '⇔'), (0xB0, '°'), (0xBB, '≈')],
        "Wingdings" => &[(0xA7, '▪'), (0x6E, '■'), (0x6C, '●'), (0xD8, '➢'), (0xFC, '✓'), (0xFB, '✗'), (0xA8, '◻'), (0x6F, '□'), (0xFE, '☑'),
            (0xFD, '☒'), (0x71, '❑'), (0x75, '◆'), (0x76, '❖'), (0xE0, '→'), (0xDF, '←'), (0x4A, '☺'), (0x28, '☎'), (0x2A, '✉')],
        _ => return (letter as u32 == code).then_some(letter),
    };
    known.iter().find(|(known, _)| *known == code).map(|(_, letter)| *letter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_have_units() {
        assert_eq!(twips("1440"), Some(INCH));
        assert_eq!(twips("-720"), Some(-INCH / 2));
        assert_eq!(twips("2.5cm"), Some(900_000));
        assert_eq!(twips("12pt"), Some(12 * POINT));
        assert_eq!(twips("5"), Some(5 * TWIP));
        assert_eq!(twips("x"), None);
        assert_eq!(twips("ß"), None);
        assert_eq!(twips("1.€cm"), None);
        assert_eq!(to_twips(INCH + 300), 1440);
    }
}
