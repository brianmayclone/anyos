// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables. The file describes each row before or after its cells, so the
//! paragraphs learn only at its end to which row they belong.

use alloc::rc::Rc;

use crate::model::*;
use crate::read::{Reader, Target, MOST_PARAGRAPHS, MOST_STORED};
use crate::words;

/// Word itself has at most 63 columns.
const MOST_COLUMNS: usize = 256;
const MOST_CONTROLS: usize = 256;
/// Width of a cell without a description, in twips.
const USUAL_WIDTH: i32 = 2000;

/// The row that is being read.
#[derive(Default)]
pub(crate) struct Building {
    row: Row,
    next_cell: CellFormat,
    /// The first paragraph of the row.
    first: Option<usize>,
    pub column: usize,
}

impl Building {
    pub fn place(&mut self, paragraph: usize) -> CellPlace {
        self.first.get_or_insert(paragraph);
        CellPlace { row: usize::MAX, column: self.column }
    }

    pub fn keep(&mut self, control: Control, target: Target) {
        let list = if target == Target::Row { &mut self.row.controls } else { &mut self.next_cell.controls };
        if list.len() < MOST_CONTROLS {
            list.push(control);
        }
    }
}

impl Reader<'_> {
    pub(crate) fn table_word(&mut self, word: &str, value: Option<i32>) -> bool {
        match word {
            "trowd" => {
                self.table.row = Row::default();
                self.table.next_cell = CellFormat::default();
                self.state.target = Target::Row;
            }
            "cellx" => {
                let mut cell = core::mem::take(&mut self.table.next_cell);
                let left = self.table.row.cells.last().map_or(0, |c| c.right);
                cell.right = value.unwrap_or(0).clamp(-31680, 31680).max(left);
                if self.table.row.cells.len() < MOST_COLUMNS {
                    self.table.row.cells.push(cell);
                }
                self.state.target = Target::Row;
            }
            "cell" => {
                self.close_paragraph(true);
                if self.table.column + 1 < MOST_COLUMNS {
                    self.table.column += 1;
                }
            }
            "row" => {
                if self.pending() {
                    self.close_paragraph(true);
                    self.table.column += 1;
                }
                self.finish_row();
            }
            "nestcell" => self.nested('\t'),
            "nestrow" => self.nested(LINE_BREAK),
            "itap" if value > Some(1) => self.state.in_table = true,
            "itap" => {}
            _ if words::keeps_cell(word) => {
                self.state.target = Target::Cell;
                self.table.keep(Control::new(word, value), Target::Cell);
            }
            _ if words::keeps_row(word) => {
                self.state.target = Target::Row;
                // The number of the row is counted anew.
                if !word.starts_with("irow") {
                    self.table.keep(Control::new(word, value), Target::Row);
                }
            }
            _ => return false,
        }
        true
    }

    /// The cells of a table inside of a cell become one text.
    pub(crate) fn nested(&mut self, separator: char) {
        self.document.losses.add(Losses::NESTED_TABLES);
        self.flush();
        let style = self.state.style;
        self.insert(Content::Text(separator.into()));
        self.state.style = style;
    }

    pub(crate) fn finish_row(&mut self) {
        let Some(first) = self.table.first.take() else {
            self.table.column = 0;
            return;
        };
        let columns = core::mem::take(&mut self.table.column).clamp(1, MOST_COLUMNS);
        // A short file can repeat a long description, so all of them count.
        let words = self.table.row.words();
        if !self.spend(words) {
            return;
        }
        let same = self.document.rows.last().filter(|last| last.cells.len() >= columns && ***last == self.table.row);
        let mut row = same.cloned().unwrap_or_else(|| {
            self.stored += words;
            self.too_large |= self.stored > MOST_STORED;
            Rc::new(self.table.row.clone())
        });
        while row.cells.len() < columns {
            let row = Rc::make_mut(&mut row);
            let right = row.cells.last().map_or(0, |c| c.right) + USUAL_WIDTH;
            row.cells.push(CellFormat { right, controls: Default::default() });
        }
        let number = self.document.rows.len();
        for paragraph in &mut self.document.paragraphs[first..] {
            if let Some(place) = &mut paragraph.cell {
                *place = CellPlace { row: number, column: place.column.min(row.cells.len() - 1) };
            }
        }
        for column in columns..row.cells.len() {
            let cell = Some(CellPlace { row: number, column });
            self.document.paragraphs.push(Paragraph { cell, ..Default::default() });
        }
        self.too_large |= self.document.paragraphs.len() > MOST_PARAGRAPHS;
        self.document.rows.push(row);
    }
}
