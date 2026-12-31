// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Counts the items of lists. The editor and the writer use the same rules, so
//! that a number on the screen is the one in the file.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};

use crate::model::{Item, List, Marker};

const LEVELS: usize = 9;

/// Give it all paragraphs from the first one on.
#[derive(Default)]
pub struct Counter {
    /// Neighbouring items without a list of the file.
    own: [Option<(Marker, i32)>; LEVELS],
    named: BTreeMap<i32, [Option<i32>; LEVELS]>,
}

impl Counter {
    /// The text in front of the next paragraph, empty if it is no item.
    pub fn next(&mut self, item: Option<Item>, lists: &[List]) -> String {
        let Some(item) = item else {
            self.own = Default::default();
            return String::new();
        };
        let at = item.level.min(LEVELS as u8 - 1) as usize;
        let list = lists.iter().find(|l| item.list != 0 && l.number == item.list);
        let Some((list, level)) = list.and_then(|l| Some((l, l.levels.get(at)?))) else {
            let number = match self.own[at] {
                Some((marker, number)) if marker == item.marker => number.saturating_add(1),
                _ => 1,
            };
            self.own[at] = Some((item.marker, number));
            self.own[at + 1..].fill(None);
            return match item.marker {
                Marker::Bullet => ["\u{2022}", "\u{25e6}", "\u{25aa}"][at % 3].to_string(),
                marker => number_text(marker, number) + ".",
            };
        };
        self.own = Default::default();
        let counts = self.named.entry(item.list).or_default();
        counts[at] = Some(counts[at].map_or(level.start, |n| n.saturating_add(1)));
        counts[at + 1..].fill(None);
        if level.marker == Marker::Bullet {
            // Headings often have a level that shows nothing.
            return level.text.chars().next().map_or_else(String::new, |sign| shown_bullet(sign).to_string());
        }
        let mut out = String::new();
        for letter in level.text.chars() {
            match list.levels.get(letter as usize).filter(|_| (letter as usize) < LEVELS) {
                Some(other) => {
                    let number = counts[letter as usize].unwrap_or(other.start);
                    out += &number_text(other.marker, number);
                }
                None => out.push(letter),
            }
        }
        out
    }
}

/// Bullets of the symbol fonts as characters that every font has.
pub fn shown_bullet(letter: char) -> char {
    match letter as u32 {
        0xF0B7 => '\u{2022}',
        0xF0A7 | 0xF06E => '\u{25aa}',
        0x6F => '\u{25e6}',
        0xF0D8 => '\u{203a}',
        0xF0FC => '\u{2713}',
        0xE000..=0xF8FF | 0..=31 => '\u{2022}',
        _ => letter,
    }
}

pub fn number_text(marker: Marker, number: i32) -> String {
    match marker {
        Marker::Bullet => String::from("\u{2022}"),
        Marker::Decimal => number.to_string(),
        Marker::LowerLetter => letters(number),
        Marker::UpperLetter => letters(number).to_uppercase(),
        Marker::LowerRoman => roman(number),
        Marker::UpperRoman => roman(number).to_uppercase(),
    }
}

/// a to z, then aa, bb and so on, as in Word.
fn letters(number: i32) -> String {
    if !(1..=780).contains(&number) {
        return number.to_string();
    }
    let letter = (b'a' + ((number - 1) % 26) as u8) as char;
    core::iter::repeat(letter).take((number as usize - 1) / 26 + 1).collect()
}

fn roman(number: i32) -> String {
    if !(1..=3999).contains(&number) {
        return number.to_string();
    }
    const SIGNS: [(i32, &str); 13] = [
        (1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"),
        (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i"),
    ];
    let mut rest = number;
    let mut out = String::new();
    for (value, sign) in SIGNS {
        while rest >= value {
            out += sign;
            rest -= value;
        }
    }
    out
}
