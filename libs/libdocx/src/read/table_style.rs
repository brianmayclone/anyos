// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Styles of tables. The document knows no rules such as "every second row", so
//! their result is put into the cells.

use super::{letters, State};
use crate::Error;
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use libdocument::{Block, Border, Colour, Length, Letters, Para, Paragraph, StyleId, Styles, Table};
use libopc::xml::{Reader, Tag};

#[derive(Clone, Debug, Default)]
pub struct Rule {
    pub letters: Letters,
    pub ground: Option<Colour>,
    /// Top, left, bottom, right, between rows, between columns
    pub borders: [Option<Border>; 6],
}

#[derive(Clone, Debug, Default)]
pub struct TableLook {
    pub letters: Letters,
    pub para: Para,
    pub all: Rule,
    pub padding: [Option<Length>; 4],
    /// Rows and columns of a band
    pub bands: [Option<usize>; 2],
    /// By the name of the file, such as "firstRow"
    pub rules: BTreeMap<String, Rule>,
}

/// Reads `w:tblPr`, `w:tcPr` or `w:tblStylePr` of a style.
pub fn read(reader: &mut Reader, tag: &Tag, state: &mut State, look: &mut TableLook) -> Result<(), Error> {
    if tag.key().1 != "tblStylePr" {
        return properties(reader, state, look, None);
    }
    let name = String::from(tag.attr("w", "type").unwrap_or(""));
    let mut rule = Rule::default();
    reader.children(|reader, tag| match tag.key() {
        ("w", "rPr") => {
            rule.letters = letters::letters(reader, state)?.0;
            Ok(())
        }
        ("w", "tblPr" | "tcPr") => properties(reader, state, look, Some(&mut rule)),
        _ => Ok(()),
    })?;
    if name == "wholeTable" {
        look.letters.put(&rule.letters);
        merge(&mut look.all, &rule);
    } else {
        look.rules.insert(name, rule);
    }
    Ok(())
}

fn properties(reader: &mut Reader, state: &mut State, look: &mut TableLook, mut rule: Option<&mut Rule>) -> Result<(), Error> {
    reader.children(|reader, tag| {
        let band = |tag: &Tag| crate::value::attr_number(tag, "val").map(|n| n.clamp(1, 1000) as usize);
        match tag.key() {
            ("w", "tblBorders" | "tcBorders") => {
                let found = letters::borders(reader, state)?;
                let place = rule.as_deref_mut().unwrap_or(&mut look.all);
                over(&mut place.borders, &found);
            }
            ("w", "shd") => rule.as_deref_mut().unwrap_or(&mut look.all).ground = letters::ground(&tag),
            ("w", "tblCellMar") if rule.is_none() => look.padding = super::table::padding(reader)?,
            ("w", "tblStyleRowBandSize") => look.bands[0] = band(&tag),
            ("w", "tblStyleColBandSize") => look.bands[1] = band(&tag),
            _ => {}
        }
        Ok(())
    })
}

fn over(below: &mut [Option<Border>; 6], own: &[Option<Border>; 6]) {
    for (below, own) in below.iter_mut().zip(own) {
        *below = own.or(*below);
    }
}

fn merge(below: &mut Rule, own: &Rule) {
    below.letters.put(&own.letters);
    below.ground = own.ground.or(below.ground);
    over(&mut below.borders, &own.borders);
}

/// Gives every style what it has from its parents.
pub fn inherit(looks: BTreeMap<u32, TableLook>, styles: &Styles) -> BTreeMap<u32, TableLook> {
    let whole = |id: u32| {
        let (mut line, mut next) = (Vec::new(), Some(StyleId(id)));
        while let (Some(at), true) = (next, line.len() < 24) {
            line.extend(looks.get(&at.0));
            next = styles.get(at).and_then(|s| s.parent);
        }
        let mut full = TableLook::default();
        for look in line.into_iter().rev() {
            full.letters.put(&look.letters);
            full.para.put(&look.para);
            merge(&mut full.all, &look.all);
            for (below, own) in full.padding.iter_mut().zip(look.padding) {
                *below = own.or(*below);
            }
            for (below, own) in full.bands.iter_mut().zip(look.bands) {
                *below = own.or(*below);
            }
            for (name, rule) in &look.rules {
                merge(full.rules.entry(name.clone()).or_default(), rule);
            }
        }
        full
    };
    looks.keys().map(|id| (*id, whole(*id))).collect()
}

/// Which rules a table uses: `w:tblLook`
#[derive(Clone, Copy, Debug)]
pub struct Uses {
    pub first_row: bool,
    pub last_row: bool,
    pub first_column: bool,
    pub last_column: bool,
    pub rows: bool,
    pub columns: bool,
}

impl Uses {
    pub fn read(tag: &Tag) -> Uses {
        let bits = tag.attr("w", "val").and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0);
        let is = |name, bit| tag.attr("w", name).map_or(bits & bit != 0, |v| crate::value::is_on(Some(v)));
        Uses {
            first_row: is("firstRow", 0x20),
            last_row: is("lastRow", 0x40),
            first_column: is("firstColumn", 0x80),
            last_column: is("lastColumn", 0x100),
            rows: !is("noHBand", 0x200),
            columns: !is("noVBand", 0x400),
        }
    }
}

/// Puts the rules into the cells. `plain` says whether a cell has its own ground.
pub fn apply(table: &mut Table, look: &TableLook, uses: Uses, own_ground: &[Vec<bool>], styles: &Styles) {
    let columns = table.grid.len();
    let count = table.rows.len();
    for number in 0..count {
        let starts: Vec<usize> = table.starts(number).map(|(at, _)| at).collect();
        for (cell_number, start) in starts.into_iter().enumerate() {
            let cell = &mut table.rows[number].cells[cell_number];
            let end = start + cell.span as usize;
            let (first_row, last_row) = (uses.first_row && number == 0, uses.last_row && number + 1 == count);
            let (first_column, last_column) = (uses.first_column && start == 0, uses.last_column && end >= columns);
            let band = |at: usize, skip: bool, size: Option<usize>| (at - skip as usize) / size.unwrap_or(1) % 2;
            let mut names: Vec<&str> = Vec::new();
            if uses.columns && !first_column && !last_column {
                names.push(["band1Vert", "band2Vert"][band(start, uses.first_column, look.bands[1])]);
            }
            if uses.rows && !first_row && !last_row {
                names.push(["band1Horz", "band2Horz"][band(number, uses.first_row, look.bands[0])]);
            }
            for (holds, name) in [
                (first_column, "firstCol"), (last_column, "lastCol"), (first_row, "firstRow"), (last_row, "lastRow"),
                (first_row && first_column, "nwCell"), (first_row && last_column, "neCell"),
                (last_row && first_column, "swCell"), (last_row && last_column, "seCell"),
            ] {
                if holds {
                    names.push(name);
                }
            }
            let mut rule = Rule { letters: look.letters.clone(), ground: look.all.ground, borders: [None; 6] };
            names.iter().filter_map(|name| look.rules.get(*name)).for_each(|own| merge(&mut rule, own));
            let [top, left, bottom, right, ..] = rule.borders;
            (cell.top, cell.left) = (cell.top.or(top), cell.left.or(left));
            (cell.bottom, cell.right) = (cell.bottom.or(bottom), cell.right.or(right));
            if !own_ground.get(number).and_then(|row| row.get(cell_number)).copied().unwrap_or(false) {
                cell.ground = rule.ground.unwrap_or(cell.ground);
            }
            if !rule.letters.is_empty() || !look.para.is_empty() {
                cell.blocks.iter_mut().for_each(|block| dress(block, &rule.letters, &look.para, styles));
            }
        }
    }
}

/// Formatting of a table lies below the one of styles and of the text itself.
fn dress(block: &mut Block, letters: &Letters, para: &Para, styles: &Styles) {
    let Block::Paragraph(paragraph) = block else { return };
    let mut below = Letters::default();
    let mut shape = Para::default();
    let mut next = paragraph.style.or(styles.usual);
    for _ in 0..24 {
        let Some(style) = next.and_then(|id| styles.get(id)) else { break };
        below = joined(&style.letters, &below);
        let mut whole = style.para.clone();
        whole.put(&shape);
        shape = whole;
        next = style.parent;
    }
    let wanted = without(letters, &below);
    let paragraph: &mut Paragraph = Rc::make_mut(paragraph);
    if !wanted.is_empty() {
        let end = paragraph.text().len();
        paragraph.format(0..end, |span| {
            let style = span.style.and_then(|id| styles.get(id)).map(|s| without(&wanted, &s.letters));
            span.own = Rc::new(joined(style.as_ref().unwrap_or(&wanted), &span.own));
        });
        paragraph.mark = joined(&wanted, &paragraph.mark);
    }
    let mut own = para.clone();
    own.before = own.before.filter(|_| shape.before.is_none());
    own.after = own.after.filter(|_| shape.after.is_none());
    own.line = own.line.filter(|_| shape.line.is_none());
    own.align = own.align.filter(|_| shape.align.is_none());
    own.put(&paragraph.own);
    paragraph.own = own;
}

fn joined(below: &Letters, own: &Letters) -> Letters {
    let mut all = below.clone();
    all.put(own);
    all
}

/// What `other` does not set
fn without(letters: &Letters, other: &Letters) -> Letters {
    let mut left = letters.clone();
    macro_rules! drop_set {
        ($($name:ident),*) => { $(if other.$name.is_some() { left.$name = None; })* };
    }
    drop_set!(font, size, bold, italic, strike, underline, shift, caps, small_caps, hidden, colour, ground, spacing, language);
    left
}
