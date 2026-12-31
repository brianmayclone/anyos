// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables. RTF gives each row its own edges. The columns of the document are the
//! spaces between all edges that occur.

use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::ops::Range;

use libdocument::length::twips;
use libdocument::{Align, Block, Border, Cell, Colour, Kept, Length, Merge, Paragraph, Row, Table, TableFormat, Upright};
use librtf::Control;

use crate::controls::{borders, colour, has, parse, text, value};
use crate::reader::Reader;
use crate::FORMAT;

/// Edges that are nearer to each other are the same one, in twips.
const NEAR: i32 = 15;
const MOST_COLUMNS: usize = 256;

/// A row of the file with its paragraphs.
struct Source<'a> {
    row: &'a librtf::Row,
    paragraphs: Range<usize>,
    left: i32,
}

impl Reader<'_> {
    /// Rows without a paragraph between them are one table.
    pub(crate) fn tables(&mut self, part: &librtf::Document, range: Range<usize>, out: &mut Vec<Block>) {
        let mut rows: Vec<Source> = Vec::new();
        let mut edges: BTreeSet<i32> = BTreeSet::new();
        let mut at = range.start;
        while at < range.end {
            let number = part.paragraphs[at].cell.map(|c| c.row);
            let count = part.paragraphs[at..range.end].iter().take_while(|p| p.cell.map(|c| c.row) == number).count();
            let paragraphs = at..at + count;
            at += count;
            let Some(row) = number.and_then(|n| part.rows.get(n)) else { continue };
            let left = value(&row.controls, "trleft").unwrap_or(0).clamp(-31680, 31680);
            let own = core::iter::once(left).chain(row.cells.iter().map(|c| c.right.max(left)));
            let mut all = edges.clone();
            all.extend(own.clone());
            // Tables that have nothing to do with each other must not share too many columns.
            if all.len() > MOST_COLUMNS && !rows.is_empty() {
                self.finish(part, core::mem::take(&mut rows), core::mem::take(&mut edges), out);
                out.push(Block::Paragraph(Rc::default()));
                all = own.collect();
            }
            edges = all;
            rows.push(Source { row, paragraphs, left });
        }
        if !rows.is_empty() {
            self.finish(part, rows, edges, out);
        }
    }

    fn finish(&mut self, part: &librtf::Document, rows: Vec<Source>, edges: BTreeSet<i32>, out: &mut Vec<Block>) {
        let mut grid: Vec<i32> = Vec::new();
        for edge in edges {
            if grid.last().map_or(true, |last| edge - last > NEAR) {
                grid.push(edge);
            }
        }
        if grid.len() < 2 {
            let left = grid.first().copied().unwrap_or(0);
            grid = alloc::vec![left, left + 2000];
        }
        let mut table = Table {
            format: self.table_format(rows[0].row, grid[0]),
            grid: grid.windows(2).map(|pair| twips(pair[1] - pair[0])).collect(),
            rows: Vec::with_capacity(rows.len()),
        };
        for source in rows {
            let row = self.row(part, &source, &grid);
            table.rows.push(row);
        }
        join_rows(&mut table);
        out.push(Block::Table(Rc::new(table)));
    }

    fn table_format(&mut self, row: &librtf::Row, left: i32) -> TableFormat {
        let words = &row.controls;
        let gap = value(words, "trgaph").unwrap_or(0).clamp(0, 2000);
        let padding = |side: &str| {
            let own = value(words, &alloc::format!("trpadd{side}"));
            own.filter(|_| value(words, &alloc::format!("trpaddf{side}")) == Some(3)).map(|n| n.clamp(0, 31680))
        };
        let mut format = TableFormat {
            align: if has(words, "trqc") { Align::Centre } else if has(words, "trqr") { Align::Right } else { Align::Left },
            left: twips(left),
            padding: [padding("t").unwrap_or(0), padding("l").unwrap_or(gap), padding("b").unwrap_or(0), padding("r").unwrap_or(gap)].map(twips),
            ..Default::default()
        };
        for (side, line) in self.lines(words) {
            match side {
                "trbrdrt" => format.borders.top = line,
                "trbrdrl" => format.borders.left = line,
                "trbrdrb" => format.borders.bottom = line,
                "trbrdrr" => format.borders.right = line,
                "trbrdrh" => format.between_rows = line,
                "trbrdrv" => format.between_columns = line,
                _ => {}
            }
        }
        format
    }

    fn lines<'a>(&mut self, words: &'a [Control]) -> Vec<(&'a str, Border)> {
        let mut plain = true;
        let found = borders(words, &self.source.colors, &mut plain);
        if !plain {
            self.missed_lines();
        }
        found
    }

    fn row(&mut self, part: &librtf::Document, source: &Source, grid: &[i32]) -> Row {
        let words = &source.row.controls;
        let height = value(words, "trrh").unwrap_or(0).clamp(-31680, 31680);
        let place = |edge: i32| grid.partition_point(|e| *e < edge - NEAR).min(grid.len() - 1);
        let mut row = Row {
            height: twips(height.abs()),
            exact: height < 0,
            header: has(words, "trhdr"),
            whole: has(words, "trkeep"),
            kept: keep(words, &["tblp", "tpos", "tphpg", "tphmrg", "tphcol", "tpvpg", "tpvmrg", "tpvpara", "tdfrmtxt", "rtlrow", "taprtl"]),
            ..Default::default()
        };
        // A table that hangs over another edge of the same table.
        let mut begins = place(source.left).min(grid.len() - 2);
        row.skip = begins as u16;
        let mut paragraphs = source.paragraphs.clone();
        for (number, from) in source.row.cells.iter().enumerate() {
            let own = part.paragraphs[paragraphs.clone()].iter().take_while(|p| p.cell.is_some_and(|c| c.column <= number)).count();
            let range = paragraphs.start..paragraphs.start + own;
            paragraphs.start = range.end;
            let blocks: Vec<Block> = part.paragraphs[range].iter().map(|p| Block::Paragraph(Rc::new(self.paragraph(part, p)))).collect();
            let ends = place(from.right.max(source.left)).max(begins);
            let joins = has(&from.controls, "clmrg") || ends == begins;
            if let Some(last) = row.cells.last_mut().filter(|_| joins) {
                last.span += (ends - begins) as u16;
                last.blocks.extend(blocks.into_iter().filter(|b| !matches!(b, Block::Paragraph(p) if p.is_empty())));
                begins = ends;
                continue;
            }
            let mut cell = self.cell(&from.controls);
            cell.span = (ends - begins).max(1) as u16;
            if !blocks.is_empty() {
                cell.blocks = blocks;
            }
            begins = ends.max(begins + 1);
            row.cells.push(cell);
            if begins >= grid.len() - 1 {
                begins = grid.len() - 1;
            }
        }
        if row.cells.is_empty() {
            row.cells.push(Cell::default());
        }
        row
    }

    fn cell(&mut self, words: &[Control]) -> Cell {
        let mut cell = Cell {
            merge: if has(words, "clvmgf") { Merge::Below } else if has(words, "clvmrg") { Merge::Above } else { Merge::None },
            upright: if has(words, "clvertalc") { Upright::Middle } else if has(words, "clvertalb") { Upright::Bottom } else { Upright::Top },
            ground: value(words, "clcbpat").map_or(Colour::Auto, |n| colour(&self.source.colors, n)),
            kept: keep(words, &["clshdng", "clcfpat", "cltx", "clbg", "cldgl", "clFitText", "clNoWrap"]),
            ..Default::default()
        };
        for (side, line) in self.lines(words) {
            match side {
                "clbrdrt" => cell.top = Some(line),
                "clbrdrl" => cell.left = Some(line),
                "clbrdrb" => cell.bottom = Some(line),
                "clbrdrr" => cell.right = Some(line),
                _ => {}
            }
        }
        // Word has the words for the left and the upper side the wrong way round.
        let sides = ["l", "t", "b", "r"].map(|side| {
            value(words, &alloc::format!("clpad{side}")).filter(|_| value(words, &alloc::format!("clpadf{side}")) == Some(3))
        });
        if sides.iter().any(Option::is_some) {
            let sides: [Length; 4] = sides.map(|n| twips(n.unwrap_or(0).clamp(0, 31680)));
            cell.padding = Some(sides);
        }
        cell
    }
}

/// Words with these beginnings, as they stand in the file.
fn keep(words: &[Control], which: &[&str]) -> Option<Rc<Kept>> {
    let kept: Vec<Control> = words.iter().filter(|c| which.iter().any(|w| c.word.starts_with(w))).cloned().collect();
    (!kept.is_empty()).then(|| Rc::new(Kept { format: FORMAT, label: Default::default(), data: text(&kept) }))
}

pub fn kept_words(kept: &Option<Rc<Kept>>) -> Vec<Control> {
    kept.as_ref().filter(|k| k.format == FORMAT).map_or_else(Vec::new, |k| parse(&k.data))
}

/// A cell can only go on below one with the same edges.
fn join_rows(table: &mut Table) {
    let mut above: Vec<(usize, u16)> = Vec::new();
    for number in 0..table.rows.len() {
        let starts: Vec<usize> = table.starts(number).map(|s| s.0).collect();
        let mut open = Vec::new();
        for (start, cell) in starts.into_iter().zip(&mut table.rows[number].cells) {
            // Text in such a cell would not be seen, so it stays a cell of its own.
            let silent = cell.blocks.iter().all(|b| matches!(b, Block::Paragraph(p) if p.is_empty()));
            if cell.merge == Merge::Above && !(silent && above.contains(&(start, cell.span))) {
                cell.merge = Merge::None;
            }
            if cell.merge == Merge::Above {
                cell.blocks = alloc::vec![empty_paragraph()];
            }
            if cell.merge != Merge::None {
                open.push((start, cell.span));
            }
        }
        above = open;
    }
}

pub fn empty_paragraph() -> Block {
    Block::Paragraph(Rc::new(Paragraph::default()))
}
