// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables: insert them, and change their rows and columns.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::{Editor, Kind, Place, Selection};
use crate::layout::Address;
use crate::length::Length;
use crate::model::{Block, DEEPEST_TABLE};
use crate::table::{Cell, Merge, Table};

/// The table around the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InTable {
    pub table: Address,
    pub row: usize,
    pub cell: usize,
}

impl Editor {
    pub fn insert_table(&mut self, rows: usize, columns: usize, width: Length) -> bool {
        if self.selection.ends().0.address.path.len() / 3 >= DEEPEST_TABLE {
            return false;
        }
        self.begin(Kind::Other);
        self.take_out();
        let Place { address, at } = self.selection.caret.clone();
        let Some(paragraph) = self.paragraph_mut(&address) else { return false };
        // In an empty paragraph the table takes its place.
        let rest = (!paragraph.is_empty()).then(|| paragraph.split(at));
        let table = Block::Table(Rc::new(Table::new(rows.min(500), columns, width)));
        let number = address.number() + rest.is_some() as usize;
        if let Some(blocks) = self.blocks_mut(address.story, address.parent()) {
            blocks.insert(number, table);
            if let Some(rest) = rest {
                blocks.insert(number + 1, Block::Paragraph(Rc::new(rest)));
            }
        }
        self.selection = Selection::at(Place::new(address.beside(number).inside(0, 0, 0), 0));
        self.settle();
        self.end(Kind::Other);
        true
    }

    pub fn in_table(&self) -> Option<InTable> {
        let Address { story, path } = &self.selection.caret.address;
        let depth = path.len().checked_sub(4)?;
        let table = Address { story: *story, path: path[..=depth].into() };
        Some(InTable { table, row: path[depth + 1] as usize, cell: path[depth + 2] as usize })
    }

    pub fn table_at(&self, address: &Address) -> Option<&Rc<Table>> {
        match self.blocks(address.story, address.parent())?.get(address.number())? {
            Block::Table(table) => Some(table),
            _ => None,
        }
    }

    pub fn change_table(&mut self, address: &Address, change: impl FnOnce(&mut Table)) {
        if self.table_at(address).is_none() {
            return;
        }
        self.begin(Kind::Other);
        let number = address.number();
        if let Some(Block::Table(table)) = self.blocks_mut(address.story, address.parent()).and_then(|b| b.get_mut(number)) {
            change(Rc::make_mut(table));
        }
        self.settle();
        self.end(Kind::Other);
    }

    pub fn add_row(&mut self, below: bool) {
        let Some(at) = self.in_table() else { return };
        let row = at.row + below as usize;
        self.change_table(&at.table, |table| {
            let Some(model) = table.rows.get(at.row).cloned() else { return };
            // Cells that go through this place go through the new row too.
            let through: Vec<usize> = table.starts(row).filter(|(_, c)| c.merge == Merge::Above).map(|(n, _)| n).collect();
            let mut start = model.skip as usize;
            let mut new = model;
            new.header = false;
            for cell in &mut new.cells {
                let merge = if through.contains(&start) { Merge::Above } else { Merge::None };
                start += cell.span.max(1) as usize;
                *cell = Cell { merge, ..empty(cell) };
            }
            table.rows.insert(row, new);
        });
        self.go_to_cell(&at.table, row, at.cell);
    }

    pub fn add_column(&mut self, right: bool) {
        let Some(at) = self.in_table() else { return };
        self.change_table(&at.table, |table| {
            let Some((start, span)) = table.starts(at.row).nth(at.cell).map(|(n, c)| (n, c.span.max(1) as usize)) else { return };
            let edge = if right { start + span } else { start };
            let width = table.grid.get(start).copied().unwrap_or(0);
            let total: Length = table.grid.iter().sum();
            table.grid.insert(edge.min(table.grid.len()), width);
            // The table stays as wide as it was.
            if total > 0 && width > 0 {
                table.grid.iter_mut().for_each(|w| *w = crate::length::part(*w, total, total + width));
            }
            for row in 0..table.rows.len() {
                let place = table.starts(row).enumerate().find(|(_, (n, c))| n + c.span.max(1) as usize >= edge.max(1)).map(|(k, (n, c))| (k, n, c.span.max(1) as usize));
                let cells = &mut table.rows[row].cells;
                match place {
                    Some((k, n, span)) if n < edge && n + span > edge => cells[k].span += 1,
                    Some((k, n, _)) => {
                        let k = if n < edge { k + 1 } else { k };
                        let new = Cell { span: 1, merge: Merge::None, ..empty(&cells[k.saturating_sub(1).min(cells.len() - 1)]) };
                        cells.insert(k, new);
                    }
                    None => cells.push(Cell::default()),
                }
            }
        });
        self.go_to_cell(&at.table, at.row, at.cell + right as usize);
    }

    pub fn remove_row(&mut self) {
        let Some(at) = self.in_table() else { return };
        if self.table_at(&at.table).is_some_and(|t| t.rows.len() < 2) {
            return self.remove_table();
        }
        self.change_table(&at.table, |table| {
            // What began in this row begins in the next one.
            let begun: Vec<(usize, Cell)> = table.starts(at.row).filter(|(_, c)| c.merge == Merge::Below).map(|(n, c)| (n, c.clone())).collect();
            for (start, cell) in begun {
                let reach = table.reach(at.row, start);
                let next = table.starts(at.row + 1).position(|(n, c)| n == start && c.merge == Merge::Above);
                if let Some(k) = next {
                    let merge = if reach > at.row + 2 { Merge::Below } else { Merge::None };
                    table.rows[at.row + 1].cells[k] = Cell { merge, ..cell };
                }
            }
            table.rows.remove(at.row);
        });
        self.go_to_cell(&at.table, at.row, at.cell);
    }

    pub fn remove_column(&mut self) {
        let Some(at) = self.in_table() else { return };
        let Some(start) = self.table_at(&at.table).and_then(|t| t.starts(at.row).nth(at.cell).map(|(n, _)| n)) else { return };
        if self.table_at(&at.table).is_some_and(|t| t.grid.len() < 2) {
            return self.remove_table();
        }
        self.change_table(&at.table, |table| {
            let total: Length = table.grid.iter().sum();
            if start < table.grid.len() {
                let width = table.grid.remove(start);
                if total > width && width > 0 {
                    table.grid.iter_mut().for_each(|w| *w = crate::length::part(*w, total, total - width));
                }
            }
            for row in 0..table.rows.len() {
                let hit = table.starts(row).enumerate().find(|(_, (n, c))| *n <= start && start < n + c.span.max(1) as usize).map(|h| h.0);
                let Some(k) = hit else { continue };
                let cells = &mut table.rows[row].cells;
                if cells[k].span > 1 {
                    cells[k].span -= 1;
                } else {
                    cells.remove(k);
                }
            }
            table.rows.retain(|r| !r.cells.is_empty());
        });
        if self.table_at(&at.table).is_some_and(|t| t.rows.is_empty()) {
            return self.remove_table();
        }
        self.go_to_cell(&at.table, at.row, at.cell);
    }

    pub fn remove_table(&mut self) {
        let Some(at) = self.in_table() else { return };
        self.begin(Kind::Other);
        let number = at.table.number();
        if let Some(blocks) = self.blocks_mut(at.table.story, at.table.parent()) {
            blocks.remove(number);
        }
        self.selection = Selection::at(Place::new(at.table, 0));
        self.settle();
        self.end(Kind::Other);
    }

    fn go_to_cell(&mut self, table: &Address, row: usize, cell: usize) {
        let Some(rows) = self.table_at(table).map(|t| &t.rows) else { return self.settle() };
        let row = row.min(rows.len().saturating_sub(1));
        let cell = cell.min(rows.get(row).map_or(0, |r| r.cells.len().saturating_sub(1)));
        let place = Place::new(table.inside(row, cell, 0), 0);
        if self.paragraph(&place.address).is_some() {
            self.selection = Selection::at(place);
        }
        self.settle();
    }

    /// The tabulator key in a table. Behind the last cell it adds a row.
    pub fn next_cell(&mut self, back: bool) -> bool {
        let Some(at) = self.in_table() else { return false };
        let Some(table) = self.table_at(&at.table) else { return false };
        let cells: Vec<(usize, usize)> = table.rows.iter().enumerate().flat_map(|(r, row)| {
            row.cells.iter().enumerate().filter(|(_, c)| c.merge != Merge::Above).map(move |(c, _)| (r, c))
        }).collect();
        let now = cells.iter().position(|c| *c == (at.row, at.cell)).unwrap_or(0);
        match if back { now.checked_sub(1) } else { Some(now + 1) }.map(|n| cells.get(n)) {
            Some(Some(&(row, cell))) => {
                self.go_to_cell(&at.table, row, cell);
                self.pause();
            }
            Some(None) => {
                self.add_row(true);
                self.go_to_cell(&at.table, at.row + 1, 0);
            }
            None => {}
        }
        true
    }
}

/// A cell like this one without its text.
fn empty(cell: &Cell) -> Cell {
    let paragraph = cell.blocks.iter().find_map(|b| match b {
        Block::Paragraph(p) => Some(p.slice(0..0)),
        _ => None,
    });
    Cell { blocks: alloc::vec![Block::Paragraph(Rc::new(paragraph.unwrap_or_default()))], kept: None, ..cell.clone() }
}
