// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of letters, in both directions.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::twips;
use libdocument::{Look, Shift, Underline};
use librtf::Control;

use crate::controls::{flag, from_argb, has, put, to_argb, to_twips, value};
use crate::language;

/// What a text has that a document has no field for.
#[derive(Clone, Copy, Default)]
pub struct Missed {
    pub effects: bool,
    pub changes: bool,
}

pub fn look(source: &librtf::Document, style: &librtf::Style, missed: &mut Missed) -> Look {
    let extra = source.extra(style.extra);
    let font = match source.font(style.font) {
        Some(font) => font.name.as_str(),
        None => default_font(source),
    };
    let lines = || extra.iter().rev().find_map(|c| underline(&c.word));
    missed.changes |= has(extra, "revised") || has(extra, "deleted");
    let effects = ["outl", "shad", "embo", "impr", "chbrdr"];
    missed.effects |= effects.iter().any(|w| has(extra, w)) || value(extra, "charscalex").is_some();
    let spoken = value(extra, "lang").or_else(|| value(&source.settings, "deflang")).unwrap_or(0);
    let raised = |word: &str| value(extra, word).is_some_and(|by| by > 0);
    Look {
        font: Rc::from(font),
        size: if style.half_points == 0 { 24 } else { style.half_points },
        bold: style.bold,
        italic: style.italic,
        strike: style.strike,
        underline: if style.underline { lines().unwrap_or(Underline::Single) } else { Underline::None },
        shift: match style.shift {
            // LibreOffice writes how far the letters stand above or below the line.
            librtf::Shift::None if raised("up") => Shift::Super,
            librtf::Shift::None if raised("dn") => Shift::Sub,
            librtf::Shift::None => Shift::None,
            librtf::Shift::Super => Shift::Super,
            librtf::Shift::Sub => Shift::Sub,
        },
        caps: has(extra, "caps"),
        small_caps: has(extra, "scaps"),
        hidden: has(extra, "v"),
        colour: from_argb(style.color),
        ground: from_argb(style.background),
        spacing: twips(value(extra, "expndtw").or(value(extra, "expnd").map(|n| n.saturating_mul(5))).unwrap_or(0)),
        language: Rc::from(language::name(spoken)),
    }
}

pub fn default_font(source: &librtf::Document) -> &str {
    let font = source.fonts.iter().find(|f| f.number == source.default_font);
    font.map_or("", |f| f.name.as_str())
}

fn underline(word: &str) -> Option<Underline> {
    Some(match word {
        "uldb" => Underline::Double,
        "ulth" => Underline::Thick,
        "uld" | "ulthd" => Underline::Dotted,
        "uldash" | "ulldash" | "uldashd" | "uldashdd" | "ulthdash" => Underline::Dashed,
        "ulwave" | "ulhwave" | "ululdbwave" => Underline::Wave,
        "ulw" => Underline::Words,
        _ => return None,
    })
}

/// The style and the words that go with it.
pub fn style(look: &Look, document: &mut librtf::Document) -> (librtf::Style, Vec<Control>) {
    let mut extra = Vec::new();
    match look.underline {
        Underline::None | Underline::Single => {}
        Underline::Double => flag(&mut extra, "uldb"),
        Underline::Thick => flag(&mut extra, "ulth"),
        Underline::Dotted => flag(&mut extra, "uld"),
        Underline::Dashed => flag(&mut extra, "uldash"),
        Underline::Wave => flag(&mut extra, "ulwave"),
        Underline::Words => flag(&mut extra, "ulw"),
    }
    for (on, word) in [(look.caps, "caps"), (look.small_caps, "scaps"), (look.hidden, "v")] {
        if on {
            flag(&mut extra, word);
        }
    }
    if look.spacing != 0 {
        put(&mut extra, "expndtw", to_twips(look.spacing));
    }
    if let Some(number) = language::number(&look.language) {
        put(&mut extra, "lang", number);
    }
    let style = librtf::Style {
        bold: look.bold,
        italic: look.italic,
        underline: look.underline != Underline::None,
        strike: look.strike,
        shift: match look.shift {
            Shift::None => librtf::Shift::None,
            Shift::Super => librtf::Shift::Super,
            Shift::Sub => librtf::Shift::Sub,
        },
        font: document.font_named(&clean(&look.font)),
        half_points: look.size.clamp(2, 3276),
        color: to_argb(look.colour),
        background: to_argb(look.ground),
        link: 0,
        extra: 0,
    };
    (style, extra)
}

fn clean(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, ';' | '\\' | '{' | '}') && !c.is_control()).collect()
}
