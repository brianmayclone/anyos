// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Styles.

use crate::bytes::{from_units, i16_at, string, u16_at};
use crate::letters::{self, Fonts};
use crate::para::{self, Marks};
use alloc::{format, string::String, vec, vec::Vec};
use libdocument::{Letters, Para, Style, StyleId, StyleKind, Styles};

/// The styles by their number in the file
pub struct Sheet {
    ids: Vec<Option<StyleId>>,
    /// Which list a style belongs to, with that of its parents
    marks: Vec<Marks>,
}

struct Source<'a> {
    kind: u16,
    parent: usize,
    next: usize,
    hidden: bool,
    number: u16,
    name: String,
    /// Changes of the paragraph and of its letters
    para: &'a [u8],
    letters: &'a [u8],
}

fn source(style: &[u8], base: usize) -> Option<Source<'_>> {
    let (first, second, third) = (u16_at(style, 0)?, u16_at(style, 2)?, u16_at(style, 4)?);
    let hidden = u16_at(style, 8).is_some_and(|flags| flags & 2 != 0);
    let (name, end) = string(style, base)?;
    let kind = second & 15;
    let mut at = end + 2;
    let mut lists: Vec<&[u8]> = Vec::new();
    for _ in 0..(third & 15).min(3) {
        at += at & 1;
        let size = usize::from(u16_at(style, at)?);
        lists.push(style.get(at + 2..at + 2 + size)?);
        at += 2 + size;
    }
    let (para, letters) = match (kind, &lists[..]) {
        // The changes of a paragraph begin with the number of the style.
        (1, [para, letters, ..]) => (para.get(2..).unwrap_or(&[]), *letters),
        (2, [letters, ..]) => (&[][..], *letters),
        (3, [_, para, letters, ..]) => (para.get(2..).unwrap_or(&[]), *letters),
        (4, [para, ..]) => (para.get(2..).unwrap_or(&[]), &[][..]),
        _ => (&[][..], &[][..]),
    };
    // Other names of the style follow after a comma.
    let name = from_units(&name);
    let name = name.split(',').next().unwrap_or("").into();
    Some(Source { kind, parent: (second >> 4).into(), next: (third >> 4).into(), hidden, number: first & 0xFFF, name, para, letters })
}

impl Sheet {
    pub fn read(bytes: &[u8], fonts: &Fonts, styles: &mut Styles) -> Sheet {
        // What Word takes if nothing is said: Times New Roman with 10 points.
        styles.letters = Letters { size: Some(20), font: Some("Times New Roman".into()), ..Default::default() };
        styles.para = Para { widows: Some(false), ..Default::default() };
        let head = usize::from(u16_at(bytes, 0).unwrap_or(0));
        let count = usize::from(u16_at(bytes, 2).unwrap_or(0)).min(4095);
        let base = usize::from(u16_at(bytes, 4).unwrap_or(10)).max(8);
        if let Some(font) = u16_at(bytes, 14).and_then(|number| fonts.name(number)) {
            styles.letters.font = Some(font);
        }
        let mut at = 2 + head;
        let mut sources = Vec::new();
        for _ in 0..count {
            let Some(size) = i16_at(bytes, at).map(|size| size.max(0) as usize) else { break };
            sources.push(bytes.get(at + 2..at + 2 + size).filter(|_| size > 0).and_then(|style| source(style, base)));
            at += 2 + size;
        }
        let mut sheet = Sheet { ids: vec![None; sources.len()], marks: vec![Marks::default(); sources.len()] };
        for number in 0..sources.len() {
            // Parents first. Every step has to find one that is not read yet.
            let mut line = Vec::new();
            let mut next = number;
            while let Some(Some(source)) = sources.get(next).filter(|_| sheet.ids[next].is_none() && !line.contains(&next)) {
                line.push(next);
                next = source.parent;
            }
            while let Some(number) = line.pop() {
                if let Some(source) = &sources[number] {
                    sheet.add(number, source, fonts, styles);
                }
            }
        }
        for (number, source) in sources.iter().enumerate() {
            let (Some(source), Some(id)) = (source, sheet.ids[number]) else { continue };
            styles.list[id.0 as usize].next = sheet.id(source.next).filter(|_| source.kind == 1);
        }
        styles.usual = sheet.id(0);
        sheet
    }

    fn add(&mut self, number: usize, source: &Source, fonts: &Fonts, styles: &mut Styles) {
        let kind = match source.kind {
            2 => StyleKind::Letters,
            3 => StyleKind::Table,
            4 => StyleKind::List,
            _ => StyleKind::Paragraph,
        };
        let parent = self.id(source.parent).filter(|id| styles.list[id.0 as usize].kind == kind);
        let (mut letters, mut para) = (Letters::default(), Para::default());
        let mut marks = Marks::default();
        letters::put(&mut letters, &mut Default::default(), source.letters, &styles.look(parent), fonts);
        para::put(&mut para, &mut marks, source.para, &styles.shape(parent).tabs);
        if let Some(above) = self.marks.get(source.parent).filter(|_| parent.is_some()) {
            marks.list = marks.list.or(above.list);
            marks.level = marks.level.or(above.level);
        }
        // A heading of Word has its level by its number.
        if (1..=9).contains(&source.number) && para.outline.is_none() {
            para.outline = Some(source.number as u8 - 1);
        }
        self.marks[number] = marks;
        let key = format!("{}{number}", source.name.chars().filter(char::is_ascii_alphanumeric).collect::<String>());
        let name = if source.name.is_empty() { key.clone() } else { source.name.clone() };
        self.ids[number] = Some(styles.add(Style { key, name, kind, parent, next: None, letters, para, shown: !source.hidden }));
    }

    pub fn id(&self, number: usize) -> Option<StyleId> {
        self.ids.get(number).copied().flatten()
    }

    pub fn marks(&self, number: usize) -> Marks {
        self.marks.get(number).cloned().unwrap_or_default()
    }

    /// Gives the styles their places in lists, which are read after them.
    pub fn set_items(&self, styles: &mut Styles, item: impl Fn(&Marks) -> Option<libdocument::Item>) {
        for (id, marks) in self.ids.iter().zip(&self.marks) {
            if let (Some(id), Some(item)) = (id, item(marks)) {
                styles.list[id.0 as usize].para.item = Some(Some(item));
            }
        }
    }
}
