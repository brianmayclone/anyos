// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lists, in both directions.

use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::twips;
use libdocument::list::After;
use libdocument::{Item, Level, List, ListShape, Lists, NumberKind};
use librtf::Marker;

use crate::controls::to_twips;

fn kind(marker: Marker) -> NumberKind {
    match marker {
        Marker::Bullet => NumberKind::Bullet,
        Marker::Decimal => NumberKind::Decimal,
        Marker::LowerLetter => NumberKind::LowerLetter,
        Marker::UpperLetter => NumberKind::UpperLetter,
        Marker::LowerRoman => NumberKind::LowerRoman,
        Marker::UpperRoman => NumberKind::UpperRoman,
    }
}

pub fn lists(source: &librtf::Document) -> Lists {
    let mut out = Lists::default();
    for list in &source.lists {
        out.add(ListShape { levels: list.levels.iter().enumerate().map(|(depth, l)| level(l, depth)).collect() });
    }
    out
}

fn level(from: &librtf::Level, depth: usize) -> Level {
    // Such a level only gives the paragraph its indents, or nothing at all.
    let silent = from.marker == Marker::Bullet && from.text.is_empty();
    let kind = if silent { NumberKind::None } else { kind(from.marker) };
    let mut text = String::new();
    for letter in from.text.chars() {
        match letter as u32 {
            n @ 0..=8 => text += &alloc::format!("%{}", n + 1),
            _ if kind == NumberKind::Bullet => text.push(librtf::list::shown_bullet(letter)),
            _ => text.push(letter),
        }
    }
    let after = [After::Tab, After::Space, After::Nothing][from.follow.min(2) as usize];
    Level { start: from.start, after, left: twips(from.left), first: twips(from.first), ..Level::new(kind, &text, depth) }
}

/// Neighbouring items that name no list of the file form one of their own.
#[derive(Default)]
pub struct Neighbours {
    current: Option<(usize, [Option<Marker>; 9])>,
}

impl Neighbours {
    pub fn place(&mut self, item: Option<librtf::Item>, source: &librtf::Document, lists: &mut Lists) -> Option<Item> {
        let Some(item) = item else {
            self.current = None;
            return None;
        };
        let level = item.level.min(8);
        if let Some(list) = source.lists.iter().position(|l| item.list != 0 && l.number == item.list) {
            self.current = None;
            return Some(Item { list, level });
        }
        let at = level as usize;
        let fits = |markers: &[Option<Marker>; 9]| markers[at].map_or(true, |m| m == item.marker);
        if !self.current.as_ref().is_some_and(|(_, markers)| fits(markers)) {
            let shape = if item.marker == Marker::Bullet { ListShape::bullets() } else { ListShape::numbers() };
            self.current = Some((lists.add(shape), [None; 9]));
        }
        let (list, markers) = self.current.as_mut()?;
        if markers[at].replace(item.marker).is_none() {
            let shape = lists.lists[*list].shape;
            let text = if item.marker == Marker::Bullet { String::from(["•", "◦", "▪"][at % 3]) } else { alloc::format!("%{}.", at + 1) };
            lists.shapes[shape].levels[at] = Level::new(kind(item.marker), &text, at);
        }
        Some(Item { list: *list, level })
    }
}

/// The number in the file for each list of the document.
pub fn numbers(lists: &Lists, origin: Option<&librtf::Document>) -> Vec<i32> {
    let known = origin.map_or(&[][..], |o| &o.lists);
    let mut next = known.iter().map(|l| l.number).max().unwrap_or(0).max(0);
    let number = |at: usize| {
        known.get(at).map_or_else(
            || {
                next = next.saturating_add(1);
                next
            },
            |l| l.number,
        )
    };
    (0..lists.lists.len()).map(number).collect()
}

/// Puts the lists into the file.
pub fn put(lists: &Lists, numbers: &[i32], out: &mut librtf::Document) {
    out.lists.clear();
    let (mut tables, mut overrides) = (Vec::new(), Vec::new());
    for (number, shape) in lists.shapes.iter().enumerate() {
        tables.extend_from_slice(b"\n{\\list\\listhybrid");
        shape.levels.iter().take(9).for_each(|level| put_level(level, &mut tables));
        tables.extend_from_slice(alloc::format!("\\listid{}}}", id(number)).as_bytes());
    }
    for (list, number) in lists.lists.iter().zip(numbers) {
        put_override(list, *number, &mut overrides);
        let levels = lists.shapes.get(list.shape).map_or(&[][..], |s| &s.levels);
        let levels = levels.iter().take(9).enumerate().map(|(at, level)| librtf::Level {
            marker: marker(level.kind),
            start: list.starts[at].unwrap_or(level.start),
            text: pieces(level).into_iter().map(|p| p.unwrap_or_else(|n| n as char)).collect(),
            left: to_twips(level.left),
            first: to_twips(level.first),
            follow: level.after as u8,
        });
        out.lists.push(librtf::List { number: *number, levels: levels.collect() });
    }
    (out.raw_lists, out.raw_overrides) = (tables, overrides);
}

fn id(shape: usize) -> i32 {
    1_700_000_001 + shape.min(100_000_000) as i32
}

fn put_override(list: &List, number: i32, out: &mut Vec<u8>) {
    let count = list.starts.iter().rposition(Option::is_some).map_or(0, |n| n + 1);
    out.extend_from_slice(alloc::format!("{{\\listoverride\\listid{}\\listoverridecount{count}", id(list.shape)).as_bytes());
    for start in &list.starts[..count] {
        match start {
            Some(start) => out.extend_from_slice(alloc::format!("{{\\lfolevel\\listoverridestartat\\levelstartat{start}}}").as_bytes()),
            None => out.extend_from_slice(b"{\\lfolevel}"),
        }
    }
    out.extend_from_slice(alloc::format!("\\ls{number}}}\n").as_bytes());
}

fn marker(kind: NumberKind) -> Marker {
    match kind {
        NumberKind::Bullet | NumberKind::None => Marker::Bullet,
        NumberKind::Decimal | NumberKind::DecimalZero => Marker::Decimal,
        NumberKind::LowerLetter => Marker::LowerLetter,
        NumberKind::UpperLetter => Marker::UpperLetter,
        NumberKind::LowerRoman => Marker::LowerRoman,
        NumberKind::UpperRoman => Marker::UpperRoman,
    }
}

/// The text of a level: letters, or numbers of levels from 0.
fn pieces(level: &Level) -> Vec<Result<char, u8>> {
    let mut out = Vec::new();
    let mut letters = level.text.chars().peekable();
    while let Some(letter) = letters.next() {
        let named = letters.peek().and_then(|c| c.to_digit(10)).filter(|n| letter == '%' && (1..=9).contains(n));
        match named {
            Some(named) => {
                letters.next();
                out.push(Err(named as u8 - 1));
            }
            None => out.push(Ok(letter)),
        }
    }
    out.truncate(32);
    out
}

fn put_level(level: &Level, out: &mut Vec<u8>) {
    let code = match level.kind {
        NumberKind::Decimal => 0,
        NumberKind::UpperRoman => 1,
        NumberKind::LowerRoman => 2,
        NumberKind::UpperLetter => 3,
        NumberKind::LowerLetter => 4,
        NumberKind::DecimalZero => 22,
        NumberKind::Bullet => 23,
        NumberKind::None => 255,
    };
    let follow = level.after as i32;
    let align = match level.align {
        libdocument::Align::Centre => 1,
        libdocument::Align::Right => 2,
        _ => 0,
    };
    let head = alloc::format!("{{\\listlevel\\levelnfc{code}\\levelnfcn{code}\\leveljc{align}\\leveljcn{align}\\levelfollow{follow}\\levelstartat{}", level.start);
    out.extend_from_slice(head.as_bytes());
    if level.legal {
        out.extend_from_slice(b"\\levellegal1");
    }
    let pieces = pieces(level);
    out.extend_from_slice(alloc::format!("{{\\leveltext\\'{:02x}", pieces.len()).as_bytes());
    let mut places = String::new();
    for (at, piece) in pieces.iter().enumerate() {
        match piece {
            Err(named) => {
                out.extend_from_slice(alloc::format!("\\'{named:02x}").as_bytes());
                places += &alloc::format!("\\'{:02x}", at + 1);
            }
            Ok(letter) => out.extend_from_slice(&librtf::escaped(letter.encode_utf8(&mut [0; 4]))),
        }
    }
    out.extend_from_slice(alloc::format!(";}}{{\\levelnumbers{places};}}").as_bytes());
    out.extend_from_slice(alloc::format!("\\fi{}\\li{}}}", to_twips(level.first), to_twips(level.left)).as_bytes());
}
