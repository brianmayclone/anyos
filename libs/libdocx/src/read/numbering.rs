// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lists: `numbering.xml`.

use super::styles::Source;
use super::{letters, State};
use crate::kept::{capture, Raw};
use crate::origin::Known;
use crate::value::{self, attr_number, on};
use crate::{Error, NAMES};
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use libdocument::{list::After, Align, Level, List, ListShape, NumberKind};
use libopc::xml::{decode, Reader, Tag};

const LEVELS: usize = 9;
const MOST_LISTS: usize = 30_000;

/// `styles` says which list belongs to a style for lists.
pub fn read(bytes: &[u8], sources: &[Source], state: &mut State) -> Result<(), Error> {
    let text = decode(bytes)?;
    let mut reader = Reader::new(&text, NAMES);
    reader.root()?;
    let mut shapes: BTreeMap<i64, usize> = BTreeMap::new();
    // Shapes that only name a style, and the lists of each shape
    let mut linked: BTreeMap<i64, String> = BTreeMap::new();
    let mut lists: Vec<(i64, i64, String)> = Vec::new();
    let mut levels: BTreeMap<usize, Vec<(String, u8)>> = BTreeMap::new();
    let losses = state.doc.losses.clone();
    reader.children(|reader, tag| {
        match tag.key() {
            ("w", "abstractNum") => {
                let Some(id) = attr_number(&tag, "abstractNumId") else { return Ok(()) };
                let xml = capture(reader)?;
                let (shape, styles, link) = shape(&xml, state)?;
                if let Some(link) = link {
                    linked.insert(id, link);
                }
                let number = state.doc.lists.shapes.len();
                shapes.insert(id, number);
                levels.insert(number, styles);
                state.doc.lists.shapes.push(shape.clone());
                state.known_shapes.push((Known { value: shape, xml }, id));
            }
            ("w", "numPicBullet") => {
                let raw = Raw::capture(reader, &state.links)?;
                state.bullets.add(raw);
            }
            ("w", "num") => {
                let Some(id) = attr_number(&tag, "numId") else { return Ok(()) };
                if lists.len() == MOST_LISTS {
                    return Err(Error::Package(libopc::Error::TooLarge));
                }
                let xml = capture(reader)?;
                let shape = shape_of(&xml)?;
                lists.push((id, shape, xml));
            }
            _ => {}
        }
        Ok(())
    })?;
    let by_list: BTreeMap<i64, i64> = lists.iter().map(|(id, shape, _)| (*id, *shape)).collect();
    for (id, mut shape, xml) in lists {
        // At most one step: the style has the real shape.
        if let Some(style) = linked.get(&shape) {
            let list = sources.iter().find(|s| s.is_list(style)).and_then(|s| s.list);
            shape = list.and_then(|list| by_list.get(&list)).copied().unwrap_or(shape);
        }
        let Some(&number) = shapes.get(&shape) else { continue };
        let mut list = List { shape: number, ..Default::default() };
        overrides(&xml, state, &mut list)?;
        state.numbers.insert(id, state.doc.lists.lists.len());
        for (style, level) in levels.get(&number).into_iter().flatten() {
            state.style_levels.insert((state.doc.lists.lists.len(), style.clone()), *level);
        }
        state.doc.lists.lists.push(list.clone());
        state.known_lists.push((Known { value: list, xml }, id));
    }
    state.doc.losses = losses;
    Ok(())
}

/// The levels, the styles they belong to and the style that has the real levels.
type Found = (ListShape, Vec<(String, u8)>, Option<String>);

fn shape(xml: &str, state: &mut State) -> Result<Found, Error> {
    let mut reader = Reader::new(xml, NAMES);
    reader.root()?;
    let mut levels: Vec<Level> = (0..LEVELS).map(|depth| Level::new(NumberKind::None, "", depth)).collect();
    let (mut styles, mut link) = (Vec::new(), None);
    reader.children(|reader, tag| {
        match tag.key() {
            ("w", "lvl") => {
                let at = attr_number(&tag, "ilvl").unwrap_or(0).clamp(0, 8) as usize;
                let (level, style) = level(reader, state)?;
                levels[at] = level;
                styles.extend(style.map(|style| (style, at as u8)));
            }
            ("w", "numStyleLink") => link = tag.attr("w", "val").map(String::from),
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    Ok((ListShape { levels }, styles, link))
}

fn level(reader: &mut Reader, state: &mut State) -> Result<(Level, Option<String>), Error> {
    let mut level = Level { left: 0, first: 0, ..Level::new(NumberKind::Decimal, "", 0) };
    let mut style = None;
    reader.children(|reader, tag| {
        let val = tag.attr("w", "val");
        match tag.key() {
            ("w", "start") => level.start = attr_number(&tag, "val").unwrap_or(0).clamp(0, 32767) as i32,
            ("w", "numFmt") => level.kind = value::number_kind(val.unwrap_or("decimal")),
            ("w", "lvlText") => level.text = val.unwrap_or("").into(),
            ("w", "isLgl") => level.legal = on(&tag),
            ("w", "pStyle") => style = val.map(String::from),
            ("w", "suff") => {
                level.after = match val {
                    Some("space") => After::Space,
                    Some("nothing") => After::Nothing,
                    _ => After::Tab,
                }
            }
            ("w", "lvlJc") => level.align = val.map_or(Align::Left, letters::align),
            ("w", "rPr") => level.letters = letters::letters(reader, state)?.0,
            ("w", "pPr") => {
                let own = letters::para(reader, state, |_, _| Ok(()))?.own;
                level.left = own.left.unwrap_or(0);
                level.first = own.first.unwrap_or(0);
            }
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    if level.kind == NumberKind::Bullet {
        plain_bullet(&mut level);
    }
    Ok((level, style))
}

/// Bullets of symbol fonts become letters that every font has.
fn plain_bullet(level: &mut Level) {
    let font = level.letters.font.as_deref().unwrap_or("");
    let letters: Option<String> = level.text.chars().map(|c| value::symbol(font, c)).collect();
    if matches!(font, "Symbol" | "Wingdings") || letters.is_none() {
        level.text = letters.unwrap_or_else(|| "•".into());
        level.letters.font = None;
    }
}

fn shape_of(xml: &str) -> Result<i64, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let mut shape = -1;
    reader.root()?;
    reader.children(|_, tag| {
        if tag.key() == ("w", "abstractNumId") {
            shape = attr_number(&tag, "val").unwrap_or(-1);
        }
        Ok::<(), Error>(())
    })?;
    Ok(shape)
}

fn overrides(xml: &str, state: &mut State, list: &mut List) -> Result<(), Error> {
    let mut reader = Reader::new(xml, NAMES);
    reader.root()?;
    let mut own: Option<ListShape> = None;
    let shape = list.shape;
    reader.children(|reader, tag| {
        if tag.key() != ("w", "lvlOverride") {
            return Ok(());
        }
        let at = attr_number(&tag, "ilvl").unwrap_or(0).clamp(0, 8) as usize;
        reader.children(|reader, tag: Tag| {
            match tag.key() {
                ("w", "startOverride") => list.starts[at] = attr_number(&tag, "val").map(|n| n.clamp(0, 32767) as i32),
                ("w", "lvl") => {
                    let own = own.get_or_insert_with(|| state.doc.lists.shapes[shape].clone());
                    own.levels[at] = level(reader, state)?.0;
                }
                _ => {}
            }
            Ok::<(), Error>(())
        })
    })?;
    if let Some(own) = own {
        list.shape = state.doc.lists.shapes.len();
        // It has no id of its own: the file keeps it in the list.
        state.known_shapes.push((Known { value: own.clone(), xml: String::new() }, -1));
        state.doc.lists.shapes.push(own);
    }
    Ok(())
}

