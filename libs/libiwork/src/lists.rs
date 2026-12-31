// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lists. A style of a list says how each level looks. Neighbours with the same style
//! are one list, which counts from 1 or from the number in the text.

use crate::letters::{colour, points};
use crate::proto::Message;
use crate::store::Store;
use crate::styles::chain;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use libdocument::list::LEVELS;
use libdocument::*;

#[derive(Default)]
pub struct ListStyles {
    /// The shape of a style with letters of this size, `None` if it is no list
    shapes: BTreeMap<(u64, u16), Option<usize>>,
}

/// Fields of a style with one value per level, from the nearest style that has them
struct Levels<'a>(Vec<(u64, Message<'a>)>);

impl<'a> Levels<'a> {
    fn find<T>(&self, get: impl Fn(Message<'a>) -> Vec<T>) -> Vec<T> {
        self.0.iter().rev().map(|(_, style)| get(*style)).find(|found| !found.is_empty()).unwrap_or_default()
    }
    fn message(&self, id: u32) -> Option<Message<'a>> {
        self.0.iter().rev().find_map(|(_, style)| style.message(id))
    }
}

fn number_kind(number: u64) -> (NumberKind, bool) {
    match number / 3 {
        0 => (NumberKind::Decimal, true),
        1 => (NumberKind::UpperRoman, true),
        2 => (NumberKind::LowerRoman, true),
        3 => (NumberKind::UpperLetter, true),
        4 => (NumberKind::LowerLetter, true),
        _ => (NumberKind::Decimal, false),
    }
}

impl ListStyles {
    /// `size` in half points: the room for the sign grows with the letters.
    pub fn shape(&mut self, store: &Store, id: u64, size: u16, doc: &mut Document) -> Option<usize> {
        if let Some(shape) = self.shapes.get(&(id, size)) {
            return *shape;
        }
        let levels = Levels(chain(store, id));
        let kinds = levels.find(|style| style.numbers(11));
        let shape = kinds.iter().any(|kind| *kind != 0).then(|| {
            let shape = read(&levels, &kinds, size, doc);
            doc.lists.shapes.push(shape);
            doc.lists.shapes.len() - 1
        });
        self.shapes.insert((id, size), shape);
        shape
    }
}

fn read(levels: &Levels, kinds: &[u64], size: u16, doc: &mut Document) -> ListShape {
    let (gaps, indents) = (levels.find(|style| style.floats(12)), levels.find(|style| style.floats(13)));
    let numbers = levels.find(|style| style.numbers(15));
    let signs: Vec<String> = levels.find(|style| {
        style.fields().filter_map(|(id, value)| match value {
            crate::proto::Value::Bytes(text) if id == 16 => Some(String::from_utf8_lossy(text).into_owned()),
            _ => None,
        }).collect()
    });
    let tiered = levels.find(|style| style.numbers(25));
    let mut letters = Letters { colour: levels.message(21).map(colour), ..Letters::default() };
    // The sign keeps the look of the text only in part: no underlines, for example.
    letters.underline = Some(Underline::None);
    letters.strike = Some(false);
    let mut found = ListShape::default();
    for depth in 0..LEVELS {
        let gap = gaps.get(depth).copied().unwrap_or(1.0) * f64::from(size) / 2.0;
        let indent = indents.get(depth).copied().unwrap_or(depth as f64 * 18.0);
        let (kind, text) = match kinds.get(depth).copied().unwrap_or(0) {
            0 => (NumberKind::None, String::new()),
            1 => {
                doc.lose(Loss::Other(String::from("Pictures as signs of lists")));
                (NumberKind::Bullet, String::from("•"))
            }
            2 => (NumberKind::Bullet, signs.get(depth).cloned().unwrap_or_else(|| String::from("•"))),
            _ => {
                let number = numbers.get(depth).copied().unwrap_or(0);
                let (kind, is_known) = number_kind(number);
                if !is_known {
                    doc.lose(Loss::Other(String::from("Numbers of lists in other scripts")));
                }
                let first = if tiered.get(depth) == Some(&1) { 0 } else { depth };
                let steps: Vec<String> = (first..=depth).map(|n| format!("%{}", n + 1)).collect();
                let steps = steps.join(".");
                (kind, match number % 3 {
                    0 => steps + ".",
                    1 => format!("({steps})"),
                    _ => steps + ")",
                })
            }
        };
        let mut level = Level::new(kind, &text, depth);
        level.left = points(indent + gap);
        level.first = points(-gap);
        level.letters = letters.clone();
        found.levels.push(level);
    }
    found
}

/// Which list a paragraph belongs to
#[derive(Default)]
pub struct Counter {
    now: Option<(u64, usize)>,
}

impl Counter {
    /// The next paragraph has this style of a list. `start` is 0 to go on counting.
    pub fn next(&mut self, style: u64, shape: Option<usize>, level: u8, start: u64, doc: &mut Document) -> Option<Item> {
        let Some(shape) = shape else {
            self.now = None;
            return None;
        };
        let list = match self.now {
            Some((old, list)) if old == style && start == 0 => list,
            _ => {
                let mut starts = [None; LEVELS];
                // Lists of one shape would go on counting for each other.
                starts.fill(Some(1));
                if start > 0 {
                    starts[usize::from(level)] = Some(start.min(1_000_000) as i32);
                }
                doc.lists.lists.push(List { shape, starts });
                doc.lists.lists.len() - 1
            }
        };
        self.now = Some((style, list));
        Some(Item { list, level })
    }
}

/// Lays the indents of the list under those of the paragraph.
pub fn indent(doc: &Document, item: Item, left: Length, first: Length, own: &mut Para) {
    let Some(level) = doc.lists.level(item) else { return };
    // The list alone decides unless the paragraph is moved itself.
    let is_moved = left != 0 || first != 0;
    own.left = is_moved.then_some(level.left + left);
    own.first = is_moved.then_some(level.first + first);
}

