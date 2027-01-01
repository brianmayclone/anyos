// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables on their way into a file.

use alloc::rc::Rc;
use alloc::vec::Vec;

use libdocument::{Align, Border, Cell, Colour, Merge, Table, Upright};
use librtf::{CellFormat, CellPlace, Control, Row};

use crate::controls::{flag, put, put_border, to_twips};
use crate::table::{empty_paragraph, kept_words};
use crate::writer::Writer;

impl Writer<'_> {
    pub(crate) fn table(&mut self, table: &Table) {
        for number in 0..table.rows.len() {
            let row = self.row(table, number);
            let at = self.out.rows.len();
            self.out.rows.push(Rc::new(row));
            for (column, cell) in table.rows[number].cells.iter().enumerate() {
                let before = self.out.paragraphs.len();
                let place = Some(CellPlace { row: at, column });
                // Also in a cell that belongs to the one above: hidden text is not lost.
                self.blocks(&cell.blocks, place);
                if self.out.paragraphs.len() == before {
                    self.blocks(&[empty_paragraph()], place);
                }
            }
        }
    }

    fn row(&mut self, table: &Table, number: usize) -> Row {
        let (format, row) = (&table.format, &table.rows[number]);
        let edge = |column: usize| format.left + table.grid.iter().take(column).sum::<i64>();
        let mut words = Vec::new();
        let gap = to_twips((format.padding[1] + format.padding[3]) / 2).max(0);
        put(&mut words, "trgaph", gap);
        put(&mut words, "trleft", to_twips(edge(row.skip as usize)));
        match format.align {
            Align::Centre => flag(&mut words, "trqc"),
            Align::Right => flag(&mut words, "trqr"),
            _ => {}
        }
        if row.height > 0 {
            let height = to_twips(row.height).max(1);
            put(&mut words, "trrh", if row.exact { -height } else { height });
        }
        for (on, word) in [(row.header, "trhdr"), (row.whole, "trkeep")] {
            if on {
                flag(&mut words, word);
            }
        }
        for (side, line) in [
            ("trbrdrt", format.borders.top),
            ("trbrdrl", format.borders.left),
            ("trbrdrb", format.borders.bottom),
            ("trbrdrr", format.borders.right),
            ("trbrdrh", format.between_rows),
            ("trbrdrv", format.between_columns),
        ] {
            self.line(&mut words, side, line);
        }
        for (side, length) in ["t", "l", "b", "r"].iter().zip(format.padding) {
            put(&mut words, &alloc::format!("trpadd{side}"), to_twips(length).max(0));
            put(&mut words, &alloc::format!("trpaddf{side}"), 3);
        }
        words.extend(kept_words(&row.kept));
        let last = table.grid.len();
        let mut cells = Vec::new();
        for (start, cell) in table.starts(number) {
            let end = start + cell.span.max(1) as usize;
            let below = if cell.merge == Merge::None { number + 1 } else { table.reach(number, start) };
            let outer = [number == 0, start == row.skip as usize, below >= table.rows.len(), end >= last];
            let controls = self.cell(table, cell, outer);
            cells.push(CellFormat { right: to_twips(edge(end)), controls });
        }
        Row { controls: words, cells }
    }

    /// `outer` says which sides are edges of the table: top, left, bottom, right.
    fn cell(&mut self, table: &Table, cell: &Cell, outer: [bool; 4]) -> Vec<Control> {
        let format = &table.format;
        let mut words = Vec::new();
        match cell.merge {
            Merge::None => {}
            Merge::Below => flag(&mut words, "clvmgf"),
            Merge::Above => flag(&mut words, "clvmrg"),
        }
        match cell.upright {
            Upright::Top => flag(&mut words, "clvertalt"),
            Upright::Middle => flag(&mut words, "clvertalc"),
            Upright::Bottom => flag(&mut words, "clvertalb"),
        }
        let usual = |n: usize, edge: Border, between: Border| if outer[n] { edge } else { between };
        for (side, own, usual) in [
            ("clbrdrt", cell.top, usual(0, format.borders.top, format.between_rows)),
            ("clbrdrl", cell.left, usual(1, format.borders.left, format.between_columns)),
            ("clbrdrb", cell.bottom, usual(2, format.borders.bottom, format.between_rows)),
            ("clbrdrr", cell.right, usual(3, format.borders.right, format.between_columns)),
        ] {
            let line = own.unwrap_or(usual);
            if own.is_some() || line.width > 0 {
                self.line(&mut words, side, line);
            }
        }
        if cell.ground != Colour::Auto {
            put(&mut words, "clcbpat", self.colour(cell.ground));
        }
        if let Some(padding) = cell.padding {
            for (side, length) in ["l", "t", "b", "r"].iter().zip(padding) {
                put(&mut words, &alloc::format!("clpad{side}"), to_twips(length).max(0));
                put(&mut words, &alloc::format!("clpadf{side}"), 3);
            }
        }
        words.extend(kept_words(&cell.kept));
        words
    }

    fn line(&mut self, words: &mut Vec<Control>, side: &str, line: Border) {
        let color = self.colour(line.colour);
        put_border(words, side, line, color);
    }
}
