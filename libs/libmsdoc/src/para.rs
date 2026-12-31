// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of paragraphs.

use crate::bytes::{changes, i16_at, u16_at, Change};
use crate::letters::{border, ground, old_border, old_ground};
use alloc::vec::Vec;
use libdocument::length::twips;
use libdocument::{Align, Border, Borders, LineHeight, Para, Tab, TabKind};

/// What the text has to know beside the formatting
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    /// The use of a list, from 1, and the level in it
    pub list: Option<u16>,
    pub level: Option<u8>,
    pub in_table: bool,
    /// The end of a row, not a paragraph
    pub row_end: bool,
    pub depth: Option<u32>,
    pub inner_cell_end: bool,
    pub inner_row_end: bool,
}

/// `tabs` are the stops of the style, which the changes add to and take from.
pub fn put(own: &mut Para, marks: &mut Marks, list: &[u8], tabs: &[Tab]) {
    let mut lines: [Option<Border>; 4] = own.borders.map(|b| [Some(b.top), Some(b.left), Some(b.bottom), Some(b.right)]).unwrap_or_default();
    // The newer form of a value stands beside the old one and counts more.
    let mut newer = false;
    for change in changes(list) {
        let length = || Some(twips(change.short().into()));
        match change.code {
            0x2403 if !newer => own.align = Some(align(change.byte())),
            0x2461 => (own.align, newer) = (Some(align(change.byte())), true),
            0x840F | 0x845E => own.left = length(),
            0x840E | 0x845D => own.right = length(),
            0x8411 | 0x8460 => own.first = length(),
            0xA413 => own.before = Some(twips(change.word().into())),
            0xA414 => own.after = Some(twips(change.word().into())),
            0x245B if change.on() => own.before = Some(twips(280)),
            0x245C if change.on() => own.after = Some(twips(280)),
            0x246D => own.close = Some(change.on()),
            0x6412 => own.line = line(&change),
            0x2405 => own.keep_lines = Some(change.on()),
            0x2406 => own.keep_next = Some(change.on()),
            0x2407 => own.page_before = Some(change.on()),
            0x2431 => own.widows = Some(change.on()),
            0x2640 => own.outline = Some(change.byte().min(9)),
            0x260A => marks.level = Some(change.byte().min(8)),
            0x460B => marks.list = Some(change.word()),
            0x2416 => marks.in_table = change.on(),
            0x2417 => marks.row_end = change.on(),
            0x6649 => marks.depth = Some(change.long()),
            0x664A => marks.depth = Some(marks.depth.unwrap_or(0).saturating_add_signed(change.long() as i32)),
            0x244B => marks.inner_cell_end = change.on(),
            0x244C => marks.inner_row_end = change.on(),
            0x6424..=0x6427 => lines[usize::from(change.code - 0x6424)] = old_border(change.value),
            0xC64E..=0xC651 => lines[usize::from(change.code - 0xC64E)] = border(change.value),
            0x442D => own.ground = Some(old_ground(change.word())),
            0xC64D => own.ground = ground(change.value).or(own.ground),
            0xC60D | 0xC615 => {
                let mut all = own.tabs.take().unwrap_or_else(|| tabs.to_vec());
                change_tabs(&mut all, change.value, change.code == 0xC615);
                own.tabs = Some(all);
            }
            _ => {}
        }
    }
    if lines.iter().any(Option::is_some) {
        let [top, left, bottom, right] = lines.map(Option::unwrap_or_default);
        own.borders = Some(Borders { top, left, bottom, right });
    }
}

fn align(value: u8) -> Align {
    match value {
        1 => Align::Centre,
        2 => Align::Right,
        3..=5 | 7..=9 => Align::Justify,
        _ => Align::Left,
    }
}

fn line(change: &Change) -> Option<LineHeight> {
    let (height, multiple) = (i16_at(change.value, 0)?, i16_at(change.value, 2)?);
    Some(match (height, multiple) {
        (0, _) => LineHeight::Factor(240),
        (_, 1) => LineHeight::Factor(i32::from(height).max(1)),
        (..0, _) => LineHeight::Exactly(twips(-i32::from(height))),
        _ => LineHeight::AtLeast(twips(height.into())),
    })
}

fn change_tabs(all: &mut Vec<Tab>, value: &[u8], near: bool) {
    let count = |at: usize| value.get(at).map_or(0, |n| usize::from(*n));
    let cleared = count(0);
    for n in 0..cleared {
        let Some(at) = i16_at(value, 1 + 2 * n) else { return };
        // The newer form says also how near a stop has to be.
        let reach = if near { u16_at(value, 1 + 2 * (cleared + n)).unwrap_or(0).into() } else { 0 };
        all.retain(|tab| (tab.at - twips(at.into())).abs() > twips(reach));
    }
    let first = 1 + cleared * if near { 4 } else { 2 };
    let added = count(first);
    for n in 0..added {
        let (Some(at), Some(kind)) = (i16_at(value, first + 1 + 2 * n), value.get(first + 1 + 2 * added + n)) else { return };
        let at = twips(at.into());
        all.retain(|tab| tab.at != at);
        let place = all.partition_point(|tab| tab.at < at);
        let leader = match kind >> 3 & 7 {
            1 => Some('.'),
            2 => Some('-'),
            3 | 4 => Some('_'),
            5 => Some('·'),
            _ => None,
        };
        let kind = match kind & 7 {
            1 => TabKind::Centre,
            2 => TabKind::Right,
            3 => TabKind::Decimal,
            // A line, not a stop
            4 => continue,
            _ => TabKind::Left,
        };
        all.insert(place, Tab { at, kind, leader });
    }
}
