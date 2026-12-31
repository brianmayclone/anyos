// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lays out tables. The result are groups of rows: rows that share a cell stay
//! together, all others are groups of their own.

use alloc::vec::Vec;

use super::builder::{frame, Builder};
use super::measure::Rect;
use super::page::{Address, CellArea, Strip};
use crate::format::{Align, Borders, Colour};
use crate::length::{part, Length, TWIP};
use crate::table::{Merge, Table, Upright};

pub struct Group {
    pub strip: Strip,
    pub header: bool,
    /// Moves to the next page as a whole.
    pub whole: bool,
}

struct Box {
    row: usize,
    cell: usize,
    /// The row after its last one.
    reach: usize,
    x: Length,
    w: Length,
    strip: Strip,
    padding: [Length; 4],
}

/// Edges of the columns from the left side of the table.
pub fn edges(table: &Table, width: Length) -> Vec<Length> {
    let columns = (0..table.rows.len()).map(|r| table.starts(r).last().map_or(0, |(at, c)| at + c.span.max(1) as usize)).max().unwrap_or(0).max(1);
    let mut grid = table.grid.clone();
    if grid.iter().all(|w| *w <= 0) {
        grid = alloc::vec![width / columns as Length; columns];
    }
    let usual = part(grid.iter().fold(0, |a: Length, b| a.saturating_add(*b)).clamp(0, crate::length::LARGEST), 1, grid.len() as i64);
    grid.resize(columns.max(grid.len()), usual);
    let mut at: Length = 0;
    let mut all = alloc::vec![0];
    for column in grid {
        at = at.saturating_add(column.clamp(TWIP, crate::length::LARGEST)).min(crate::length::LARGEST);
        all.push(at);
    }
    all
}

impl Builder<'_> {
    pub fn table(&mut self, table: &Table, address: &Address, width: Length) -> Vec<Group> {
        let edges = edges(table, width);
        let total = *edges.last().unwrap_or(&0);
        let left = match table.format.align {
            Align::Right => width - total,
            Align::Centre => (width - total) / 2,
            // The text of the first column stands in line with the text around the table.
            _ => table.format.left - table.format.padding[1],
        };
        let mut boxes: Vec<Box> = Vec::new();
        let mut heights: Vec<Length> = table.rows.iter().map(|r| r.height.max(0)).collect();
        for (r, row) in table.rows.iter().enumerate() {
            for (c, (start, cell)) in table.starts(r).enumerate() {
                if cell.merge == Merge::Above && r > 0 {
                    continue;
                }
                let end = (start + cell.span.max(1) as usize).min(edges.len() - 1);
                let (x, w) = (edges[start.min(end)], edges[end] - edges[start.min(end)]);
                let padding = cell.padding.unwrap_or(table.format.padding).map(|p| p.clamp(0, w.max(TWIP)));
                let room = (w - padding[1] - padding[3]).max(TWIP);
                let before: Vec<u32> = address.path.iter().copied().chain([r as u32, c as u32]).collect();
                let strip = self.strip(&cell.blocks, address.story, &before, room);
                let reach = if cell.merge == Merge::Below { table.reach(r, start) } else { r + 1 };
                if reach == r + 1 && !(row.exact && row.height > 0) {
                    heights[r] = heights[r].max(strip.height + padding[0] + padding[2]);
                }
                boxes.push(Box { row: r, cell: c, reach, x: left + x, w, strip, padding });
            }
        }
        // What a cell needs beyond its rows makes the last one higher.
        for b in boxes.iter().filter(|b| b.reach > b.row + 1) {
            let have: Length = heights[b.row..b.reach].iter().sum();
            let missing = b.strip.height + b.padding[0] + b.padding[2] - have;
            heights[b.reach - 1] += missing.max(0);
        }
        let mut groups = Vec::new();
        let mut boxes = boxes.into_iter().peekable();
        let mut first = 0;
        while first < table.rows.len() {
            let mut own: Vec<Box> = Vec::new();
            let mut end = first + 1;
            while let Some(next) = boxes.next_if(|b| b.row < end) {
                end = end.max(next.reach);
                own.push(next);
            }
            let mut strip = Strip::default();
            let top = |r: usize| -> Length { heights[first..r].iter().sum() };
            for b in &own {
                let area = Rect { x: b.x, y: top(b.row), w: b.w, h: top(b.reach) - top(b.row) };
                if let Colour::Rgb(colour) = table.rows[b.row].cells[b.cell].ground {
                    strip.items.push(super::page::Item::Fill { area, colour });
                }
            }
            for b in own {
                let cell = &table.rows[b.row].cells[b.cell];
                let area = Rect { x: b.x, y: top(b.row), w: b.w, h: top(b.reach) - top(b.row) };
                let spare = (area.h - b.padding[0] - b.padding[2] - b.strip.height).max(0);
                let down = match cell.upright {
                    Upright::Top => 0,
                    Upright::Middle => spare / 2,
                    Upright::Bottom => spare,
                };
                let format = &table.format;
                let outer = |edge: bool, line, between| if edge { line } else { between };
                let borders = Borders {
                    top: cell.top.unwrap_or(outer(b.row == 0, format.borders.top, format.between_rows)),
                    bottom: cell.bottom.unwrap_or(outer(b.reach >= table.rows.len(), format.borders.bottom, format.between_rows)),
                    left: cell.left.unwrap_or(outer(b.x <= left, format.borders.left, format.between_columns)),
                    right: cell.right.unwrap_or(outer(b.x + b.w >= left + total, format.borders.right, format.between_columns)),
                };
                strip.cells.push(CellArea { area, table: address.clone(), row: b.row, cell: b.cell, edge: borders.bottom });
                strip.take(b.strip, b.x + b.padding[1], area.y + b.padding[0] + down);
                frame(area, &borders, &mut strip.items);
            }
            strip.height = top(end);
            let rows = &table.rows[first..end];
            groups.push(Group { strip, header: rows.iter().all(|r| r.header), whole: rows.iter().any(|r| r.whole || r.exact) });
            first = end;
        }
        groups
    }
}
