// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lists: what stands before their items, and how they count.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::format::{Align, Item, Letters};
use crate::length::{Length, TWIP};

pub const LEVELS: usize = 9;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumberKind {
    #[default]
    Decimal,
    /// 01, 02
    DecimalZero,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    /// The text of the level is all there is.
    Bullet,
    None,
}

/// What comes after the number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum After {
    #[default]
    Tab,
    Space,
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub kind: NumberKind,
    pub start: i32,
    /// `%1` to `%9` stand for the numbers of the levels.
    pub text: String,
    pub after: After,
    pub align: Align,
    /// Indents of the paragraph, below its own ones.
    pub left: Length,
    pub first: Length,
    /// Formatting of the number.
    pub letters: Letters,
    /// Only the number of this level is used, even if the text names others in Roman.
    pub legal: bool,
}

impl Level {
    pub fn new(kind: NumberKind, text: &str, depth: usize) -> Self {
        Self {
            kind,
            start: 1,
            text: String::from(text),
            after: After::Tab,
            align: Align::Left,
            left: (depth as Length + 1) * 720 * TWIP,
            first: -360 * TWIP,
            letters: Letters::default(),
            legal: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListShape {
    pub levels: Vec<Level>,
}

impl ListShape {
    pub fn bullets() -> Self {
        let signs = ["•", "◦", "▪"];
        Self { levels: (0..LEVELS).map(|n| Level::new(NumberKind::Bullet, signs[n % 3], n)).collect() }
    }

    pub fn numbers() -> Self {
        let kinds = [NumberKind::Decimal, NumberKind::LowerLetter, NumberKind::LowerRoman];
        let level = |n: usize| Level::new(kinds[n % 3], &alloc::format!("%{}.", n + 1), n);
        Self { levels: (0..LEVELS).map(level).collect() }
    }
}

/// A list of the text. Lists of the same shape go on counting for each other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub shape: usize,
    /// Where the levels begin to count again with this list.
    pub starts: [Option<i32>; LEVELS],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub shapes: Vec<ListShape>,
    pub lists: Vec<List>,
}

impl Lists {
    pub fn level(&self, item: Item) -> Option<&Level> {
        self.shapes.get(self.lists.get(item.list)?.shape)?.levels.get(item.level as usize)
    }

    /// A new list that counts from the start.
    pub fn add(&mut self, shape: ListShape) -> usize {
        self.shapes.push(shape);
        self.lists.push(List { shape: self.shapes.len() - 1, starts: [None; LEVELS] });
        self.lists.len() - 1
    }
}

pub fn number(kind: NumberKind, number: i32) -> String {
    match kind {
        NumberKind::None | NumberKind::Bullet => String::new(),
        NumberKind::DecimalZero if (0..10).contains(&number) => alloc::format!("0{number}"),
        NumberKind::LowerLetter | NumberKind::UpperLetter if (1..=780).contains(&number) => {
            let first = if kind == NumberKind::LowerLetter { b'a' } else { b'A' };
            let letter = (first + ((number - 1) % 26) as u8) as char;
            core::iter::repeat_n(letter, (number as usize - 1) / 26 + 1).collect()
        }
        NumberKind::LowerRoman if (1..4000).contains(&number) => roman(number).to_ascii_lowercase(),
        NumberKind::UpperRoman if (1..4000).contains(&number) => roman(number),
        _ => number.to_string(),
    }
}

fn roman(mut number: i32) -> String {
    const PARTS: [(i32, &str); 13] = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"),
        (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut out = String::new();
    for (value, letters) in PARTS {
        while number >= value {
            out.push_str(letters);
            number -= value;
        }
    }
    out
}

/// Counts through a document from its start.
#[derive(Clone, Debug, Default)]
pub struct Numbers {
    /// The last number of each level by shape. `None` has not begun.
    counts: BTreeMap<usize, [Option<i32>; LEVELS]>,
    /// Lists whose own starts are used up.
    begun: BTreeMap<(usize, usize), ()>,
}

impl Numbers {
    /// The text before the next item.
    pub fn next(&mut self, lists: &Lists, item: Item) -> Option<String> {
        let list = lists.lists.get(item.list)?;
        let shape = lists.shapes.get(list.shape)?;
        let at = item.level as usize;
        let level = shape.levels.get(at)?;
        let counts = self.counts.entry(list.shape).or_default();
        let own = list.starts[at].filter(|_| self.begun.insert((item.list, at), ()).is_none());
        let start = |n: usize| list.starts[n].unwrap_or(shape.levels.get(n).map_or(1, |l| l.start));
        counts[at] = Some(match (own, counts[at]) {
            (Some(own), _) => own,
            (None, Some(last)) => last.saturating_add(1),
            (None, None) => start(at),
        });
        for n in 0..at {
            counts[n].get_or_insert(start(n));
        }
        counts[at + 1..].fill(None);
        let mut text = String::new();
        let mut letters = level.text.chars().peekable();
        while let Some(letter) = letters.next() {
            let named = (letter == '%').then(|| letters.peek()?.to_digit(10)).flatten().filter(|n| (1..=9).contains(n));
            let Some(named) = named else {
                text.push(letter);
                continue;
            };
            letters.next();
            let named = named as usize - 1;
            if let (Some(count), Some(other)) = (counts[named], shape.levels.get(named)) {
                let kind = if level.legal && named != at { NumberKind::Decimal } else { other.kind };
                text.push_str(&number(kind, count));
            }
        }
        Some(text)
    }
}
