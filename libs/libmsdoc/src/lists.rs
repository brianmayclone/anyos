// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lists.

use crate::bytes::{string, u16_at, u32_at, u8_at};
use crate::file::{part, File};
use crate::letters::{self, Fonts};
use crate::para::{self, Marks};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use libdocument::list::{After, LEVELS};
use libdocument::{Align, Item, Level, List, ListShape, Lists, Look, NumberKind, Para};

/// The lists of the document by the number that a paragraph names
pub struct Uses(Vec<Option<usize>>);

impl Uses {
    /// The place in a list, `Some(None)` for a paragraph that leaves the one of its style.
    pub fn item(&self, own: &Marks, style: &Marks) -> Option<Option<Item>> {
        if own.list.is_none() && own.level.is_none() {
            return None;
        }
        let list = own.list.or(style.list)?;
        let found = self.0.get(usize::from(list).checked_sub(1).unwrap_or(usize::MAX)).copied().flatten();
        Some(found.map(|list| Item { list, level: own.level.or(style.level).unwrap_or(0) }))
    }
}

fn number_kind(code: u8) -> NumberKind {
    match code {
        1 => NumberKind::UpperRoman,
        2 => NumberKind::LowerRoman,
        3 => NumberKind::UpperLetter,
        4 => NumberKind::LowerLetter,
        22 => NumberKind::DecimalZero,
        23 => NumberKind::Bullet,
        255 => NumberKind::None,
        _ => NumberKind::Decimal,
    }
}

pub fn kind_of_pages(code: u8) -> NumberKind {
    match number_kind(code) {
        NumberKind::Bullet | NumberKind::None => NumberKind::Decimal,
        kind => kind,
    }
}

/// Reads the level at `at` and gives where it ends.
fn level(bytes: &[u8], at: usize, fonts: &Fonts) -> Option<(Level, usize)> {
    let head = bytes.get(at..at.checked_add(28)?)?;
    let (letter_size, para_size) = (usize::from(head[24]), usize::from(head[25]));
    let para_list = bytes.get(at + 28..at + 28 + para_size)?;
    let first = at + 28 + para_size;
    let letter_list = bytes.get(first..first + letter_size)?;
    let (units, end) = string(bytes, first + letter_size)?;
    let mut level = Level { left: 0, first: 0, ..Level::new(number_kind(head[4]), "", 0) };
    level.start = (u32_at(head, 0)? as i32).clamp(0, 32767);
    level.legal = head[5] & 4 != 0;
    level.align = match head[5] & 3 {
        1 => Align::Centre,
        2 => Align::Right,
        _ => Align::Left,
    };
    level.after = match head[15] {
        1 => After::Space,
        2 => After::Nothing,
        _ => After::Tab,
    };
    letters::put(&mut level.letters, &mut Default::default(), letter_list, &Look::default(), fonts);
    let mut own = Para::default();
    para::put(&mut own, &mut Marks::default(), para_list, &[]);
    (level.left, level.first) = (own.left.unwrap_or(0), own.first.unwrap_or(0));
    for letter in char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')) {
        match letter as u32 {
            // The place of the number of a level
            number @ 0..=8 => level.text += &format!("%{}", number + 1),
            _ => level.text.push(letter),
        }
    }
    if level.kind == NumberKind::Bullet {
        let font = level.letters.font.as_deref().unwrap_or("");
        let plain: Option<String> = level.text.chars().map(|c| libdocx::office::symbol(font, c)).collect();
        if matches!(font, "Symbol" | "Wingdings") || plain.is_none() {
            level.text = plain.unwrap_or_else(|| "•".into());
            level.letters.font = None;
        }
    }
    Some((level, end))
}

pub fn read(file: &File, fonts: &Fonts, lists: &mut Lists) -> Uses {
    let place = file.place(part::LISTS);
    let count = usize::from(u16_at(file.part(part::LISTS), 0).unwrap_or(0));
    // The levels stand behind the table, which does not count them.
    let mut at = place.start + 2 + 28 * count;
    let mut shapes: BTreeMap<u32, usize> = BTreeMap::new();
    for n in 0..if place.is_empty() { 0 } else { count } {
        let head = place.start + 2 + 28 * n;
        let (Some(id), Some(flags)) = (u32_at(&file.table, head), u8_at(&file.table, head + 26)) else { break };
        let mut levels: Vec<Level> = Vec::new();
        for _ in 0..if flags & 1 != 0 { 1 } else { LEVELS } {
            let Some((level, end)) = level(&file.table, at, fonts) else { break };
            levels.push(level);
            at = end;
        }
        levels.extend((levels.len()..LEVELS).map(|depth| Level::new(NumberKind::None, "", depth)));
        shapes.insert(id, lists.shapes.len());
        lists.shapes.push(ListShape { levels });
    }
    let uses = file.part(part::LIST_USES);
    let count = u32_at(uses, 0).unwrap_or(0).min(0x7FFE) as usize;
    let mut at = 4 + 16 * count;
    let mut found = Vec::new();
    for n in 0..count {
        let (Some(id), Some(changed)) = (u32_at(uses, 4 + 16 * n), u8_at(uses, 4 + 16 * n + 12)) else { break };
        let shape = shapes.get(&id).copied();
        let mut list = List { shape: shape.unwrap_or(0), ..Default::default() };
        let mut own: Option<ListShape> = None;
        at += 4;
        for _ in 0..changed {
            let (Some(start), Some(flags)) = (u32_at(uses, at), u32_at(uses, at + 4)) else { break };
            at += 8;
            let depth = (flags & 15).min(8) as usize;
            if flags & 0x20 != 0 {
                let Some((level, end)) = level(uses, at, fonts) else { break };
                at = end;
                if let Some(shape) = shape {
                    if flags & 0x10 != 0 {
                        list.starts[depth] = Some(level.start);
                    }
                    own.get_or_insert_with(|| lists.shapes[shape].clone()).levels[depth] = level;
                }
            } else if flags & 0x10 != 0 {
                list.starts[depth] = Some((start as i32).clamp(0, 32767));
            }
        }
        if let Some(own) = own {
            list.shape = lists.shapes.len();
            lists.shapes.push(own);
        }
        found.push(shape.map(|_| lists.lists.len()));
        if shape.is_some() {
            lists.lists.push(list);
        }
    }
    Uses(found)
}
