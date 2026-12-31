// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of letters.

use crate::bytes::{changes, i16_at, u16_at, u32_at, Change};
use alloc::{rc::Rc, vec::Vec};
use libdocument::length::twips;
use libdocument::{Border, Colour, Letters, Shift, Underline};

/// What the text has to know beside the formatting
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub style: Option<u16>,
    /// The letter stands for something else
    pub special: bool,
    /// Place of a picture in the data stream
    pub picture: Option<u32>,
    pub object: bool,
    pub inserted: bool,
    pub deleted: bool,
    /// A letter of a font for symbols, and the number of that font
    pub symbol: Option<(u16, u16)>,
    pub moved: bool,
}

pub struct Fonts(pub Vec<Rc<str>>);

impl Fonts {
    pub fn read(bytes: &[u8]) -> Fonts {
        let count = u16_at(bytes, 0).unwrap_or(0);
        let mut at = 4;
        let mut all = Vec::new();
        for _ in 0..count {
            let Some(size) = bytes.get(at).map(|size| usize::from(*size)) else { break };
            let name = bytes.get(at + 40..at + 1 + size).unwrap_or(&[]);
            let units: Vec<u16> = name.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|unit| *unit != 0).collect();
            all.push(Rc::from(crate::bytes::from_units(&units)));
            at += 1 + size;
        }
        Fonts(all)
    }

    pub fn name(&self, number: u16) -> Option<Rc<str>> {
        self.0.get(usize::from(number)).filter(|name| !name.is_empty()).cloned()
    }
}

/// The sixteen fixed colours
pub fn fixed_colour(number: u8) -> Colour {
    const ALL: [u32; 16] = [
        0x000000, 0x0000FF, 0x00FFFF, 0x00FF00, 0xFF00FF, 0xFF0000, 0xFFFF00, 0xFFFFFF, 0x000080, 0x008080, 0x008000, 0x800080, 0x800000,
        0x808000, 0x808080, 0xC0C0C0,
    ];
    match number {
        1..=16 => Colour::Rgb(ALL[usize::from(number) - 1]),
        _ => Colour::Auto,
    }
}

/// Red, green, blue, and a byte that says that there is none
pub fn colour(value: u32) -> Colour {
    let [red, green, blue, auto] = value.to_le_bytes();
    if auto == 0 { Colour::Rgb(u32::from_be_bytes([0, red, green, blue])) } else { Colour::Auto }
}

/// A ground of two colours and a pattern as one colour
fn mixed(front: Colour, back: Colour, pattern: u16) -> Colour {
    const SHARES: [u32; 12] = [50, 100, 200, 250, 300, 400, 500, 600, 700, 750, 800, 900];
    let share = match pattern {
        0 | 0xFFFF => return back,
        1 => 1000,
        2..=13 => SHARES[usize::from(pattern) - 2],
        _ => 500,
    };
    let part = |colour, usual| if let Colour::Rgb(value) = colour { value } else { usual };
    let (front, back) = (part(front, 0), part(back, 0xFFFFFF));
    let one = |shift: u32| (((front >> shift) & 255) * share + ((back >> shift) & 255) * (1000 - share) + 500) / 1000;
    Colour::Rgb(one(16) << 16 | one(8) << 8 | one(0))
}

pub fn ground(value: &[u8]) -> Option<Colour> {
    Some(mixed(colour(u32_at(value, 0)?), colour(u32_at(value, 4)?), u16_at(value, 8)?))
}

pub fn old_ground(value: u16) -> Colour {
    if value == 0xFFFF {
        return Colour::Auto;
    }
    mixed(fixed_colour((value & 31) as u8), fixed_colour((value >> 5 & 31) as u8), value >> 10)
}

/// A line in the form of 4 bytes, which has only fixed colours
pub fn old_border(value: &[u8]) -> Option<Border> {
    let [width, kind, number, gap] = value.get(..4)?.try_into().ok()?;
    if kind == 0 || kind == 0xFF {
        return Some(Border::default());
    }
    Some(line(width, kind, fixed_colour(number), gap & 31))
}

pub fn border(value: &[u8]) -> Option<Border> {
    let [width, kind, gap, _] = value.get(4..8)?.try_into().ok()?;
    if kind == 0 || kind == 0xFF {
        return Some(Border::default());
    }
    Some(line(width, kind, colour(u32_at(value, 0)?), gap & 31))
}

fn line(width: u8, _kind: u8, colour: Colour, gap: u8) -> Border {
    let point = libdocument::length::POINT;
    Border { width: (i64::from(width) * point / 8).max(point / 4), colour, gap: i64::from(gap) * point }
}

fn language(number: u16) -> Option<Rc<str>> {
    Some(Rc::from(match number {
        0x0407 => "de-DE",
        0x0C07 => "de-AT",
        0x0807 => "de-CH",
        0x0409 => "en-US",
        0x0809 => "en-GB",
        0x040C => "fr-FR",
        0x0410 => "it-IT",
        0x040A | 0x0C0A => "es-ES",
        0x0413 => "nl-NL",
        0x0415 => "pl-PL",
        0x0405 => "cs-CZ",
        0x0406 => "da-DK",
        0x041D => "sv-SE",
        0x0414 => "nb-NO",
        0x040B => "fi-FI",
        0x0416 => "pt-BR",
        0x0816 => "pt-PT",
        0x0419 => "ru-RU",
        0x041F => "tr-TR",
        0x040E => "hu-HU",
        0x0400 => "",
        _ => return None,
    }))
}

/// Takes over the changes. `below` is the look of the style, which some refer to.
pub fn put(own: &mut Letters, marks: &mut Marks, list: &[u8], below: &libdocument::Look, fonts: &Fonts) {
    let toggle = |change: &Change, below: bool| Some(match change.byte() {
        0x80 => below,
        0x81 => !below,
        value => value != 0,
    });
    for change in changes(list) {
        match change.code {
            0x0835 => own.bold = toggle(&change, below.bold),
            0x0836 => own.italic = toggle(&change, below.italic),
            0x0837 => own.strike = toggle(&change, below.strike),
            0x2A53 if change.on() => own.strike = Some(true),
            0x083A => own.small_caps = toggle(&change, below.small_caps),
            0x083B => own.caps = toggle(&change, below.caps),
            0x083C => own.hidden = toggle(&change, below.hidden),
            0x2A3E => own.underline = Some(match change.byte() {
                0 | 5 => Underline::None,
                1 => Underline::Single,
                2 => Underline::Words,
                3 => Underline::Double,
                4 | 20 => Underline::Dotted,
                6 => Underline::Thick,
                11 | 27 | 43 => Underline::Wave,
                _ => Underline::Dashed,
            }),
            0x2A42 => own.colour = Some(fixed_colour(change.byte())),
            0x6870 => own.colour = Some(colour(change.long())),
            0x2A48 => own.shift = Some(match change.byte() {
                1 => Shift::Super,
                2 => Shift::Sub,
                _ => Shift::None,
            }),
            0x4A43 => own.size = Some(change.word().clamp(2, 3276)),
            0x4A4F => own.font = fonts.name(change.word()),
            0x4A30 => marks.style = Some(change.word()),
            0x8840 => own.spacing = Some(twips(change.short().into())),
            0x486D | 0x4873 => own.language = language(change.word()).or(own.language.take()),
            0x2A0C => own.ground = Some(fixed_colour(change.byte())),
            0x4866 => own.ground = Some(old_ground(change.word())),
            0xCA71 => own.ground = ground(change.value).or(own.ground),
            0x0855 => marks.special = change.on(),
            0x6A03 => (marks.special, marks.picture) = (true, Some(change.long())),
            0x0856 | 0x080A => marks.object |= change.on(),
            0x0800 => marks.deleted = change.on(),
            0x0801 => marks.inserted = change.on(),
            0x4845 => marks.moved = i16_at(change.value, 0).unwrap_or(0) != 0,
            0x6A09 => marks.symbol = Some((change.word(), u16_at(change.value, 2).unwrap_or(0))),
            // Back to the style
            0x2A33 => *own = Letters::default(),
            _ => {}
        }
    }
}

