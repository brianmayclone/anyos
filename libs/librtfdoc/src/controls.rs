// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lists of control words: borders in them, their text, and colours.

use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::{twips, HALF_POINT, TWIP};
use libdocument::{Border, Colour, Length};
use librtf::token::{Token, Tokens};
use librtf::Control;

pub fn has(controls: &[Control], word: &str) -> bool {
    controls.iter().any(|c| c.word == word && c.value != Some(0))
}

pub fn value(controls: &[Control], word: &str) -> Option<i32> {
    controls.iter().rev().find(|c| c.word == word).map(|c| c.value.unwrap_or(0))
}

pub fn put(out: &mut Vec<Control>, word: &str, value: i32) {
    out.push(Control::new(word, Some(value)));
}

pub fn flag(out: &mut Vec<Control>, word: &str) {
    out.push(Control::new(word, None));
}

pub fn text(controls: &[Control]) -> Vec<u8> {
    let mut out = String::new();
    for control in controls {
        out.push('\\');
        out += &control.word;
        if let Some(value) = control.value {
            out += &alloc::format!("{value}");
        }
    }
    out.into_bytes()
}

pub fn parse(data: &[u8]) -> Vec<Control> {
    let words = Tokens::new(data, 0, data.len()).filter_map(|token| match token {
        Token::Word(word, value) => Some(Control::new(word, value)),
        _ => None,
    });
    words.take(256).collect()
}

/// To whole twips, as far as RTF goes.
pub fn to_twips(length: Length) -> i32 {
    let half = if length < 0 { -TWIP / 2 } else { TWIP / 2 };
    ((length + half) / TWIP).clamp(-31680, 31680) as i32
}

pub fn colour(colors: &[u32], number: i32) -> Colour {
    match colors.get(number.max(0) as usize) {
        Some(0) | None => Colour::Auto,
        Some(color) => Colour::Rgb(color & 0xFF_FFFF),
    }
}

pub fn from_argb(color: u32) -> Colour {
    if color == 0 { Colour::Auto } else { Colour::Rgb(color & 0xFF_FFFF) }
}

pub fn to_argb(colour: Colour) -> u32 {
    match colour {
        Colour::Auto => 0,
        Colour::Rgb(rgb) => 0xFF00_0000 | rgb & 0xFF_FFFF,
    }
}

/// Words that say which line the following ones describe.
fn is_side(word: &str) -> bool {
    matches!(word, "brdrt" | "brdrl" | "brdrb" | "brdrr" | "brdrbtw" | "brdrbar" | "box")
        || word.strip_prefix("clbrdr").or(word.strip_prefix("trbrdr")).is_some_and(|w| w.len() == 1)
        || matches!(word, "cldglu" | "cldgll")
}

/// The lines by the word of their side. `plain` turns false if one of them is no simple line.
pub fn borders<'a>(controls: &'a [Control], colors: &[u32], plain: &mut bool) -> Vec<(&'a str, Border)> {
    let mut out: Vec<(&str, Border)> = Vec::new();
    for control in controls {
        let word = control.word.as_str();
        if is_side(word) {
            out.push((word, Border::default()));
            continue;
        }
        let Some((_, border)) = out.last_mut() else { continue };
        let number = control.value.unwrap_or(0);
        match word {
            "brdrnone" | "brdrnil" | "brdrtbl" => border.width = 0,
            "brdrw" => border.width = twips(number.clamp(0, 255)),
            "brsp" => border.gap = twips(number.clamp(0, 31680)),
            "brdrcf" => border.colour = colour(colors, number),
            "brdrs" | "brdrhair" => usual_width(border),
            "brdrth" => border.width = 30 * TWIP,
            _ if word.starts_with("brdr") => {
                usual_width(border);
                *plain = false;
            }
            _ => {}
        }
    }
    out
}

fn usual_width(border: &mut Border) {
    if border.width == 0 {
        border.width = HALF_POINT;
    }
}

/// `color` is the number of the colour in the file.
pub fn put_border(out: &mut Vec<Control>, side: &str, border: Border, color: i32) {
    flag(out, side);
    if border.width <= 0 {
        return flag(out, "brdrnone");
    }
    flag(out, "brdrs");
    put(out, "brdrw", to_twips(border.width).clamp(1, 255));
    if border.gap > 0 {
        put(out, "brsp", to_twips(border.gap));
    }
    if color > 0 {
        put(out, "brdrcf", color);
    }
}
