// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The styles of a file. It repeats everything a style takes from its parents, so
//! only what differs from them becomes a value of the style itself.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::{usual, Item, Letters, Look, Para, Shape, Style, StyleId, StyleKind, Styles};
use librtf::{SheetKind, SheetStyle};

use crate::controls::{put, value};
use crate::{letters, shape};

#[derive(Default)]
pub struct Names {
    pub paragraphs: BTreeMap<i32, StyleId>,
    pub letters: BTreeMap<i32, StyleId>,
}

pub fn read(source: &librtf::Document) -> (Styles, Names) {
    let mut styles = usual::styles();
    let base = letters::look(source, &librtf::Style::default(), &mut Default::default());
    styles.letters = Letters { size: Some(base.size), ..Default::default() };
    if !base.font.is_empty() {
        styles.letters.font = Some(base.font.clone());
    }
    if !base.language.is_empty() {
        styles.letters.language = Some(base.language.clone());
    }
    if let Some(normal) = styles.usual.and_then(|id| styles.list.get_mut(id.0 as usize)) {
        let plain = shape::shape(source, &Default::default(), &mut Default::default());
        normal.para = plain.beyond(&Shape::default());
    }
    let mut names = Names::default();
    let own = styles.list.len();
    for style in &source.sheet {
        let id = place(&mut styles, style, own, &names);
        let map = if style.kind == SheetKind::Paragraph { &mut names.paragraphs } else { &mut names.letters };
        map.entry(style.number).or_insert(id);
    }
    let mut full: BTreeMap<(bool, i32), &SheetStyle> = BTreeMap::new();
    for style in &source.sheet {
        full.entry((style.kind == SheetKind::Paragraph, style.number)).or_insert(style);
    }
    for style in &source.sheet {
        let paragraph = style.kind == SheetKind::Paragraph;
        let map = if paragraph { &names.paragraphs } else { &names.letters };
        let id = map[&style.number];
        let based = style.based.and_then(|n| Some((*map.get(&n)?, *full.get(&(paragraph, n))?)));
        let based = based.filter(|(parent, _)| !styles.circular(id, *parent));
        let look = |s: &SheetStyle| letters::look(source, &s.style, &mut Default::default());
        let form = |s: &SheetStyle| listed(source, s);
        let below = based.map_or_else(|| (base.clone(), Shape::default()), |(_, parent)| (look(parent), form(parent)));
        let next = style.next.and_then(|n| names.paragraphs.get(&n)).copied();
        let entry = &mut styles.list[id.0 as usize];
        entry.parent = based.map(|b| b.0);
        entry.next = next.filter(|n| *n != id);
        entry.letters = look(style).beyond(&below.0);
        entry.para = if paragraph { form(style).beyond(&below.1) } else { Para::default() };
    }
    if let Some(normal) = names.paragraphs.get(&0) {
        styles.usual = Some(*normal);
    }
    (styles, names)
}

fn listed(source: &librtf::Document, style: &SheetStyle) -> Shape {
    let mut out = shape::shape(source, &style.format, &mut Default::default());
    out.item = style.format.item.and_then(|item| {
        let list = source.lists.iter().position(|l| item.list != 0 && l.number == item.list)?;
        Some(Item { list, level: item.level })
    });
    out
}

/// Styles that every document has keep their key, all others are new.
fn place(styles: &mut Styles, style: &SheetStyle, own: usize, taken: &Names) -> StyleId {
    let kind = if style.kind == SheetKind::Paragraph { StyleKind::Paragraph } else { StyleKind::Letters };
    let name = if style.number == 0 && style.name.is_empty() { "Normal" } else { style.name.as_str() };
    let known = styles.list[..own].iter().position(|s| s.kind == kind && s.name.eq_ignore_ascii_case(name));
    let known = known.map(|n| StyleId(n as u32)).filter(|id| !taken.paragraphs.values().any(|t| t == id));
    if let Some(id) = known {
        return id;
    }
    let mut key: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    if key.is_empty() || styles.by_key(&key, kind).is_some() {
        key += &alloc::format!("_{}", styles.list.len());
    }
    styles.add(Style { key, name: String::from(name), kind, shown: true, ..Default::default() })
}

/// The number of a style in a file. The usual one is always 0.
pub fn number(styles: &Styles, id: StyleId) -> i32 {
    match styles.usual {
        Some(usual) if usual == id => 0,
        Some(usual) if usual.0 < id.0 => id.0 as i32,
        _ => id.0 as i32 + 1,
    }
}

impl crate::writer::Writer<'_> {
    pub(crate) fn sheet(&mut self) {
        let styles = &self.document.styles;
        for (at, style) in styles.list.iter().enumerate() {
            let id = StyleId(at as u32);
            let kind = match style.kind {
                StyleKind::Paragraph => SheetKind::Paragraph,
                StyleKind::Letters => SheetKind::Letters,
                _ => continue,
            };
            let mut look = if kind == SheetKind::Paragraph { styles.look(Some(id)) } else { letters_alone(styles) };
            if kind == SheetKind::Letters {
                styles.over(&mut look, Some(id));
            }
            let shape = if kind == SheetKind::Paragraph { styles.shape(Some(id)) } else { Shape::default() };
            let (format, looks) = (self.para_format(&shape, None), self.letter_style(&look, None));
            self.out.sheet.push(SheetStyle {
                number: number(styles, id),
                kind,
                name: style.name.clone(),
                based: style.parent.map(|p| number(styles, p)),
                next: style.next.map(|n| number(styles, n)),
                format,
                style: looks,
            });
        }
        // The usual style has to come first.
        self.out.sheet.sort_by_key(|s| s.number);
    }
}

fn letters_alone(styles: &Styles) -> Look {
    let mut look = Look::default();
    look.put(&styles.letters);
    look
}

pub fn of_paragraph(names: &Names, extra: &[librtf::Control]) -> Option<StyleId> {
    names.paragraphs.get(&value(extra, "s")?).copied()
}

pub fn of_letters(names: &Names, extra: &[librtf::Control]) -> Option<StyleId> {
    names.letters.get(&value(extra, "cs")?).copied()
}

pub fn name(extra: &mut Vec<librtf::Control>, word: &str, styles: &Styles, id: Option<StyleId>) {
    if let Some(id) = id.filter(|id| styles.get(*id).is_some()) {
        put(extra, word, number(styles, id));
    }
}
