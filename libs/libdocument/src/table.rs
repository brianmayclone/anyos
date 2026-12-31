// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables. A row lists only cells that begin in it from left to right; a cell that
//! goes down through several rows has a cell with `Merge::Above` in each further row.

use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::format::{Align, Borders, Colour};
use crate::length::{Length, TWIP};
use crate::model::{Block, Kept};
use crate::style::StyleId;

#[derive(Clone, Debug, PartialEq)]
pub struct TableFormat {
    pub style: Option<StyleId>,
    pub align: Align,
    /// From the left edge of the text.
    pub left: Length,
    /// Lines around the table, and between its cells.
    pub borders: Borders,
    pub between_rows: crate::format::Border,
    pub between_columns: crate::format::Border,
    /// Room between the edge of a cell and its text: top, left, bottom, right.
    pub padding: [Length; 4],
    pub kept: Option<Rc<Kept>>,
}

impl Default for TableFormat {
    fn default() -> Self {
        Self {
            style: None,
            align: Align::Left,
            left: 0,
            borders: Borders::default(),
            between_rows: Default::default(),
            between_columns: Default::default(),
            padding: [0, 108 * TWIP, 0, 108 * TWIP],
            kept: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Merge {
    #[default]
    None,
    /// The first of several rows.
    Below,
    /// Belongs to the cell above.
    Above,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Upright {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub blocks: Vec<Block>,
    /// Columns of the grid that it takes, at least 1.
    pub span: u16,
    pub merge: Merge,
    /// Lines that differ from those of the table.
    pub top: Option<crate::format::Border>,
    pub left: Option<crate::format::Border>,
    pub bottom: Option<crate::format::Border>,
    pub right: Option<crate::format::Border>,
    pub ground: Colour,
    pub padding: Option<[Length; 4]>,
    pub upright: Upright,
    pub kept: Option<Rc<Kept>>,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            blocks: alloc::vec![Block::Paragraph(Rc::default())],
            span: 1,
            merge: Merge::None,
            top: None,
            left: None,
            bottom: None,
            right: None,
            ground: Colour::Auto,
            padding: None,
            upright: Upright::Top,
            kept: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Grid columns that stay empty before the first cell.
    pub skip: u16,
    /// At least this height, or exactly this one. 0 follows the text.
    pub height: Length,
    pub exact: bool,
    /// Repeated at the top of each page.
    pub header: bool,
    /// Never broken between two pages.
    pub whole: bool,
    pub kept: Option<Rc<Kept>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub format: TableFormat,
    /// Widths of the columns.
    pub grid: Vec<Length>,
    pub rows: Vec<Row>,
}

impl Table {
    pub fn new(rows: usize, columns: usize, width: Length) -> Self {
        let columns = columns.clamp(1, 63);
        let line = crate::format::Border { width: crate::length::HALF_POINT, colour: Colour::Auto, gap: 0 };
        let row = Row { cells: alloc::vec![Cell::default(); columns], ..Default::default() };
        Self {
            format: TableFormat {
                borders: Borders { top: line, left: line, bottom: line, right: line },
                between_rows: line,
                between_columns: line,
                ..Default::default()
            },
            grid: alloc::vec![width / columns as Length; columns],
            rows: alloc::vec![row; rows.max(1)],
        }
    }

    /// The grid column in which each cell of a row begins.
    pub fn starts(&self, row: usize) -> impl Iterator<Item = (usize, &Cell)> {
        let mut at = self.rows.get(row).map_or(0, |r| r.skip as usize);
        self.rows.get(row).map_or(&[][..], |r| &r.cells).iter().map(move |cell| {
            let start = at;
            at += cell.span.max(1) as usize;
            (start, cell)
        })
    }

    /// The number of the row after the last one that a cell reaches.
    pub fn reach(&self, row: usize, column: usize) -> usize {
        let goes_on = |r: usize| self.starts(r).any(|(at, c)| at == column && c.merge == Merge::Above);
        (row + 1..self.rows.len()).find(|r| !goes_on(*r)).unwrap_or(self.rows.len())
    }
}
