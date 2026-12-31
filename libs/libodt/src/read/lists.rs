// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! List styles, and which list an item of the text belongs to.

use super::styles::Source;
use super::{props, State};
use crate::origin::Known;
use crate::value::{length, number, number_kind};
use crate::{Error, NAMES};
use alloc::{format, string::String, vec::Vec};
use libdocument::list::{After, LEVELS};
use libdocument::{Align, Level, List, ListShape, NumberKind};
use libopc::xml::{Reader, Tag};

pub fn shape(source: Source, common: bool, state: &mut State) -> Result<(), Error> {
    let value = levels(&source.xml, state)?;
    state.shapes.insert(source.name.clone(), state.doc.lists.shapes.len());
    state.doc.lists.shapes.push(value.clone());
    state.known_shapes.push((source.name, common, Known { value, xml: source.xml }));
    Ok(())
}

/// Numbers of headings, which need no list in the text.
pub fn outline(source: &Source, state: &mut State) -> Result<(), Error> {
    let value = levels(&source.xml, state)?;
    if value.levels.iter().all(|level| level.kind == NumberKind::None && level.text.is_empty()) {
        return Ok(());
    }
    state.doc.lists.shapes.push(value.clone());
    let shape = state.doc.lists.shapes.len() - 1;
    state.known_shapes.push((String::new(), true, Known { value, xml: String::new() }));
    state.doc.lists.lists.push(List { shape, starts: [None; LEVELS] });
    state.outline = Some(state.doc.lists.lists.len() - 1);
    Ok(())
}

fn levels(xml: &str, state: &mut State) -> Result<ListShape, Error> {
    let mut found: Vec<Level> = (0..LEVELS).map(|depth| Level { left: 0, first: 0, ..Level::new(NumberKind::None, "", depth) }).collect();
    let mut reader = Reader::new(xml, NAMES);
    reader.root()?;
    reader.children(|reader, tag| {
        let place = tag.attr("text", "level").and_then(number).filter(|n| (1..=LEVELS as i64).contains(n));
        if let Some(place) = place {
            found[place as usize - 1] = level(reader, &tag, place as usize - 1, state)?;
        }
        Ok::<(), Error>(())
    })?;
    Ok(ListShape { levels: found })
}

fn level(reader: &mut Reader, tag: &Tag, depth: usize, state: &mut State) -> Result<Level, Error> {
    let text = |name: &str| tag.attr("text", name);
    let style = |name: &str| tag.attr("style", name).unwrap_or("");
    let kind = number_kind(style("num-format"));
    let mut level = Level { left: 0, first: 0, ..Level::new(kind, "", depth) };
    match tag.key().1 {
        "list-level-style-bullet" => {
            level.kind = NumberKind::Bullet;
            level.text = text("bullet-char").unwrap_or("•").chars().map(plain_bullet).collect();
        }
        "list-level-style-image" => {
            level.kind = NumberKind::Bullet;
            level.text = "•".into();
            state.lose_named("Pictures as bullets");
        }
        _ => {
            level.start = text("start-value").and_then(number).unwrap_or(1).clamp(0, 1_000_000) as i32;
            level.text = match tag.attr("loext", "num-list-format").or_else(|| tag.attr("style", "num-list-format")) {
                Some(format) => from_format(format),
                None if kind == NumberKind::None => format!("{}{}", style("num-prefix"), style("num-suffix")),
                None => {
                    let shown = text("display-levels").and_then(number).unwrap_or(1).clamp(1, depth as i64 + 1) as usize;
                    let numbers: Vec<_> = (depth + 1 - shown..=depth).map(|n| format!("%{}", n + 1)).collect();
                    format!("{}{}{}", style("num-prefix"), numbers.join("."), style("num-suffix"))
                }
            };
        }
    }
    if let Some(name) = text("style-name") {
        let style = state.named("text", Some(name));
        level.letters = super::styles::set_by(state, style.parent);
        level.letters.put(&style.letters);
    }
    reader.children(|reader, tag| {
        match tag.key() {
            ("style", "text-properties") => {
                let own = props::letters(&tag, state, 24);
                level.letters.put(&own);
            }
            ("style", "list-level-properties") => {
                level.align = match tag.attr("fo", "text-align") {
                    Some("end" | "right") => Align::Right,
                    Some("center") => Align::Centre,
                    _ => Align::Left,
                };
                let size = |name: &str| tag.attr("text", name).and_then(length).unwrap_or(0);
                level.first = -size("min-label-width");
                level.left = size("space-before") - level.first;
                if level.first == 0 {
                    level.after = After::Nothing;
                }
                reader.children(|_, tag| {
                    if tag.key() == ("style", "list-level-label-alignment") {
                        let indent = |name: &str| tag.attr("fo", name).and_then(length).unwrap_or(0);
                        (level.left, level.first) = (indent("margin-left"), indent("text-indent"));
                        level.after = match tag.attr("text", "label-followed-by") {
                            Some("space") => After::Space,
                            Some("nothing") => After::Nothing,
                            _ => After::Tab,
                        };
                    }
                    Ok::<(), Error>(())
                })?;
            }
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    if level.kind == NumberKind::Bullet {
        // The letter is an ordinary one now, a font for symbols would show another.
        level.letters.font = level.letters.font.filter(|font| !matches!(&**font, "Symbol" | "Wingdings" | "OpenSymbol" | "StarSymbol"));
    }
    Ok(level)
}

/// "%1%.%2%" as "%1.%2"
fn from_format(format: &str) -> String {
    let mut out = String::new();
    let mut rest = format;
    while let Some(at) = rest.find('%') {
        out += &rest[..at];
        rest = &rest[at + 1..];
        match rest.split_once('%') {
            Some((digits, after)) if matches!(digits.parse::<u8>(), Ok(1..=9)) => {
                out += &format!("%{digits}");
                rest = after;
            }
            _ => {}
        }
    }
    out + rest
}

/// Letters of symbol fonts as ordinary ones
fn plain_bullet(letter: char) -> char {
    match letter {
        '\u{F0B7}' | '\u{F06C}' | '\u{F09F}' | '\u{E00C}' => '•',
        '\u{F0A7}' | '\u{F06E}' | '\u{E00A}' => '▪',
        '\u{F0FC}' | '\u{E4C4}' => '✓',
        '\u{F0D8}' | '\u{E25C}' => '➢',
        '\u{F0E0}' => '→',
        '\u{F02D}' => '–',
        '\u{F06F}' | '\u{F0A8}' => '◻',
        '\u{E000}'..='\u{F8FF}' => '•',
        _ => letter,
    }
}

/// A list of the text while it is read
#[derive(Clone, Default)]
pub struct Open {
    shape: Option<usize>,
    /// Number in `Lists::lists`, known with the first item
    list: Option<usize>,
    pub level: usize,
    /// The next paragraph is the first one of an item
    fresh: bool,
    start: Option<i32>,
}

impl Open {
    pub fn shape(&self) -> Option<usize> {
        self.shape
    }

    pub fn list(&self) -> Option<usize> {
        self.list
    }

    /// Goes into an item. A header has no number.
    pub fn begin(&mut self, numbered: bool, start: Option<i32>) {
        (self.fresh, self.start) = (numbered, start);
    }

    /// Whether this paragraph gets the number.
    pub fn first(&mut self) -> bool {
        core::mem::take(&mut self.fresh)
    }

    /// Goes on after a list inside of this one.
    pub fn join(&mut self, inner: &Open) {
        self.list = inner.list.or(self.list);
    }
}

impl State<'_> {
    /// Goes into a `text:list`.
    pub fn open_list(&mut self, tag: &Tag, outside: Option<&Open>) -> Open {
        let text = |name: &str| tag.attr("text", name);
        let shape = text("style-name").and_then(|name| self.shapes.get(name)).copied();
        let mut open = Open { shape, list: None, level: 0, ..Default::default() };
        if let Some(outside) = outside {
            open.level = (outside.level + 1).min(LEVELS - 1);
            if shape.is_none() || shape == outside.shape {
                (open.shape, open.list) = (outside.shape, outside.list);
            }
        } else if let Some(before) = text("continue-list").and_then(|id| self.list_ids.get(id)).copied() {
            if open.shape.is_none_or(|shape| shape == self.doc.lists.lists[before].shape) {
                (open.shape, open.list) = (Some(self.doc.lists.lists[before].shape), Some(before));
            } else {
                open.list = None;
            }
        } else if text("continue-numbering") == Some("true") {
            open.list = self.last_of(open.shape);
        }
        open
    }

    fn last_of(&self, shape: Option<usize>) -> Option<usize> {
        self.doc.lists.lists.iter().rposition(|list| Some(list.shape) == shape)
    }

    /// The list for the item that is being read.
    pub fn item(&mut self, open: &mut Open) -> usize {
        let start = open.start.take();
        let shape = *open.shape.get_or_insert_with(|| {
            self.doc.lists.shapes.push(ListShape::bullets());
            let value = ListShape::bullets();
            let name = format!("anyList{}", self.known_shapes.len());
            self.known_shapes.push((name, false, Known { value, xml: String::new() }));
            self.doc.lists.shapes.len() - 1
        });
        if let (Some(list), None) = (open.list, start) {
            return list;
        }
        let mut starts = [None; LEVELS];
        if open.list.is_none() {
            // Every list counts from its start, unless it says that it goes on.
            for (place, start) in starts.iter_mut().enumerate() {
                *start = Some(self.doc.lists.shapes[shape].levels.get(place).map_or(1, |level| level.start));
            }
        }
        if start.is_some() {
            starts[open.level] = start;
        }
        self.doc.lists.lists.push(List { shape, starts });
        let list = self.doc.lists.lists.len() - 1;
        open.list = Some(list);
        list
    }

    /// The list for one item with a style of its own.
    pub fn override_list(&mut self, name: &str, open: &Open) -> Option<Open> {
        let shape = self.shapes.get(name).copied()?;
        Some(Open { shape: Some(shape), list: self.last_of(Some(shape)), level: open.level, ..Default::default() })
    }
}
