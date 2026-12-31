// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lists of HTML, which nest as elements, as lists of the document with levels.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::list::LEVELS;
use libdocument::{Document, Item, Length, Level, ListShape, NumberKind};

/// The place inside of a `<ul>` or `<ol>`.
#[derive(Clone, Copy, Debug)]
pub struct Within {
    element: usize,
    pub level: u8,
    pub mark: Mark,
    start: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark(pub NumberKind, pub &'static str);

impl Mark {
    pub const DISC: Mark = Mark(NumberKind::Bullet, "•");
    pub const NUMBER: Mark = Mark(NumberKind::Decimal, "");

    /// By the name in CSS or in the `type` attribute.
    pub fn named(name: &str) -> Option<Mark> {
        Some(match name {
            "1" | "decimal" => Mark::NUMBER,
            "decimal-leading-zero" => Mark(NumberKind::DecimalZero, ""),
            "a" | "lower-alpha" | "lower-latin" => Mark(NumberKind::LowerLetter, ""),
            "A" | "upper-alpha" | "upper-latin" => Mark(NumberKind::UpperLetter, ""),
            "i" | "lower-roman" => Mark(NumberKind::LowerRoman, ""),
            "I" | "upper-roman" => Mark(NumberKind::UpperRoman, ""),
            "disc" => Mark::DISC,
            "circle" => Mark(NumberKind::Bullet, "◦"),
            "square" => Mark(NumberKind::Bullet, "▪"),
            "none" => Mark(NumberKind::None, ""),
            _ => return None,
        })
    }

    /// What Word writes before an item: "1.", "b)", "·".
    pub fn seen(text: &str) -> Mark {
        let text = text.trim().trim_start_matches('(');
        let first = text.chars().next().unwrap_or('•');
        let kind = match first {
            '0'..='9' => NumberKind::Decimal,
            _ if text.chars().count() < 2 => return Mark::DISC,
            'i' | 'v' | 'x' => NumberKind::LowerRoman,
            'I' | 'V' | 'X' => NumberKind::UpperRoman,
            'a'..='z' => NumberKind::LowerLetter,
            'A'..='Z' => NumberKind::UpperLetter,
            _ => return Mark::DISC,
        };
        Mark(kind, "")
    }
}

struct Made {
    /// In the document.
    list: usize,
    levels: [Option<(Mark, Option<i32>)>; LEVELS],
}

#[derive(Default)]
pub struct Found {
    made: Vec<Made>,
    /// The list of each element, in `made`.
    elements: Vec<Option<usize>>,
    word: BTreeMap<String, usize>,
}

impl Found {
    pub fn open(&mut self, outer: Option<Within>, mark: Mark, start: Option<i32>) -> Within {
        let list = outer.and_then(|o| self.elements[o.element]);
        self.elements.push(list);
        let level = outer.map_or(0, |o| (o.level + 1).min(LEVELS as u8 - 1));
        Within { element: self.elements.len() - 1, level, mark, start }
    }

    /// `mso-list:l0 level2 lfo1` names list and level.
    pub fn of_word(&mut self, value: &str, mark: Mark) -> Option<Within> {
        let (mut level, mut name) = (0u8, String::new());
        for part in value.split_ascii_whitespace() {
            match part.strip_prefix("level").and_then(|n| n.parse::<u8>().ok()) {
                Some(number) => level = number.clamp(1, LEVELS as u8) - 1,
                None => name.push_str(part),
            }
        }
        if name.is_empty() || matches!(name.as_str(), "none" | "skip") {
            return None;
        }
        let elements = &mut self.elements;
        let element = *self.word.entry(name).or_insert_with(|| {
            elements.push(None);
            elements.len() - 1
        });
        Some(Within { element, level, mark, start: None })
    }

    /// The item, and the indent of its text.
    pub fn item(&mut self, document: &mut Document, within: Within) -> (Item, Length) {
        let at = within.level as usize;
        let wanted = (within.mark, within.start);
        let fits = |made: &Made| made.levels[at].is_none_or(|(mark, start)| mark == within.mark && (within.start.is_none() || start == within.start));
        let number = self.elements[within.element].filter(|n| fits(&self.made[*n])).unwrap_or_else(|| {
            // Another list, so that the numbers of the outer one go on.
            let shape = if within.mark.0 == NumberKind::Bullet { ListShape::bullets() } else { ListShape::numbers() };
            self.made.push(Made { list: document.lists.add(shape), levels: [None; LEVELS] });
            self.made.len() - 1
        });
        self.elements[within.element] = Some(number);
        let made = &mut self.made[number];
        let item = Item { list: made.list, level: within.level };
        let shape = document.lists.lists[made.list].shape;
        let level = &mut document.lists.shapes[shape].levels[at];
        if made.levels[at].is_none() {
            made.levels[at] = Some(wanted);
            let Mark(kind, sign) = within.mark;
            let text = match kind {
                NumberKind::Bullet => String::from(sign),
                NumberKind::None => String::new(),
                _ => alloc::format!("%{}.", at + 1),
            };
            *level = Level { start: within.start.unwrap_or(1), ..Level::new(kind, &text, at) };
        }
        (item, level.left)
    }
}
