// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables. The file has only paragraphs: marks say where a cell and a row end.

use crate::bytes::{changes, i16_at, u16_at, u32_at, u8_at};
use crate::letters::{border, colour, ground, old_border, old_ground};
use alloc::{rc::Rc, vec, vec::Vec};
use libdocument::length::{twips, TWIP};
use libdocument::{Align, Block, Border, Borders, Cell, Colour, Length, Merge, Row, Table, TableFormat, Upright, DEEPEST_TABLE};

/// More columns than this are joined.
const MOST_COLUMNS: usize = 1000;

#[derive(Clone, Default)]
struct Place {
    joined: bool,
    merge: Merge,
    upright: Upright,
    /// Top, left, bottom, right
    lines: [Option<Border>; 4],
    ground: Colour,
    padding: [Option<Length>; 4],
}

#[derive(Default)]
struct Line {
    cells: Vec<Vec<Block>>,
    /// Where the cells begin and end, in twips
    edges: Vec<i32>,
    places: Vec<Place>,
    /// Around the table: top, left, bottom, right. Then between rows and columns.
    lines: [Option<Border>; 6],
    padding: [Option<Length>; 4],
    gap: i32,
    align: Align,
    height: Length,
    exact: bool,
    header: bool,
    whole: bool,
}

fn sides(flags: u8) -> impl Iterator<Item = usize> {
    (0..4).filter(move |side| flags >> side & 1 != 0)
}

impl Line {
    fn read(cells: Vec<Vec<Block>>, list: &[u8]) -> Line {
        let mut line = Line { cells, gap: 108, ..Default::default() };
        for change in changes(list) {
            let value = change.value;
            let byte = |at: usize| u8_at(value, at).unwrap_or(0);
            match change.code {
                0xD608 => line.define(value),
                0x5400 | 0x548A => {
                    line.align = match change.word() {
                        1 => Align::Centre,
                        2 => Align::Right,
                        _ => Align::Left,
                    }
                }
                0x9602 => line.gap = change.short().into(),
                0x9407 => {
                    line.height = twips(i32::from(change.short()).abs());
                    line.exact = change.short() < 0;
                }
                0x3403 | 0x3466 => line.whole = change.on(),
                0x3404 => line.header = change.on(),
                0xD605 => line.lines = core::array::from_fn(|n| old_border(value.get(4 * n..)?)),
                0xD613 => line.lines = core::array::from_fn(|n| border(value.get(8 * n..)?)),
                0xD609 => line.each(0, value, 2, |place, value| place.ground = u16_at(value, 0).map_or(Colour::Auto, old_ground)),
                0xD612 => line.each(0, value, 10, |place, value| place.ground = ground(value).unwrap_or_default()),
                0xD616 => line.each(22, value, 10, |place, value| place.ground = ground(value).unwrap_or_default()),
                0xD60C => line.each(44, value, 10, |place, value| place.ground = ground(value).unwrap_or_default()),
                0xD61A..=0xD61D => line.each(0, value, 4, |place, value| {
                    if let (Some(line), Some(Colour::Rgb(rgb))) = (&mut place.lines[usize::from(change.code - 0xD61A)], u32_at(value, 0).map(colour)) {
                        line.colour = Colour::Rgb(rgb);
                    }
                }),
                0xD620 | 0xD62F => {
                    let new = if change.code == 0xD620 { old_border(&value[value.len().min(3)..]) } else { border(&value[value.len().min(3)..]) };
                    line.some(byte(0), byte(1), |place| sides(byte(2)).for_each(|side| place.lines[side] = new));
                }
                0xD62D => {
                    let new = ground(&value[value.len().min(2)..]).unwrap_or_default();
                    line.some(byte(0), byte(1), |place| place.ground = new);
                }
                0xD62B => {
                    let merge = merge(byte(1));
                    line.some(byte(0), byte(0).saturating_add(1), |place| place.merge = merge);
                }
                0xD62C => {
                    let upright = upright(byte(2));
                    line.some(byte(0), byte(1), |place| place.upright = upright);
                }
                0xD632 | 0xD634 => {
                    let room = (byte(3) == 3).then(|| twips(u16_at(value, 4).unwrap_or(0).into()));
                    if change.code == 0xD634 {
                        sides(byte(2)).for_each(|side| line.padding[side] = room);
                    } else {
                        line.some(byte(0), byte(1), |place| sides(byte(2)).for_each(|side| place.padding[side] = room));
                    }
                }
                _ => {}
            }
        }
        line
    }

    /// Edges and properties of all cells
    fn define(&mut self, value: &[u8]) {
        let count = usize::from(u8_at(value, 0).unwrap_or(0));
        self.edges = (0..=count).map_while(|n| i16_at(value, 1 + 2 * n)).map(i32::from).collect();
        self.places = Vec::new();
        for n in 0..count {
            let cell = value.get(1 + 2 * (count + 1) + 20 * n..).unwrap_or(&[]);
            let flags = u16_at(cell, 0).unwrap_or(0);
            // Without a kind the line is that of the table.
            let line = |side: usize| cell.get(4 + 4 * side..8 + 4 * side).filter(|line| line[1] != 0).and_then(old_border);
            self.places.push(Place {
                joined: flags & 3 == 1,
                merge: merge((flags >> 5 & 3) as u8),
                upright: upright((flags >> 7 & 3) as u8),
                lines: core::array::from_fn(line),
                ..Default::default()
            });
        }
    }

    fn each(&mut self, first: usize, value: &[u8], size: usize, mut put: impl FnMut(&mut Place, &[u8])) {
        self.places.iter_mut().skip(first).zip(value.chunks_exact(size)).for_each(|(place, value)| put(place, value));
    }

    fn some(&mut self, from: u8, to: u8, put: impl FnMut(&mut Place)) {
        let to = usize::from(to).min(self.places.len());
        self.places[usize::from(from).min(to)..to].iter_mut().for_each(put);
    }

    /// Lets edges and places fit to the cells that there are.
    fn mend(&mut self) {
        self.places.resize(self.cells.len(), Place::default());
        self.edges.truncate(self.cells.len() + 1);
        while self.edges.len() <= self.cells.len() {
            self.edges.push(self.edges.last().map_or(-self.gap, |last| last + 1440));
        }
        for n in 1..self.edges.len() {
            self.edges[n] = self.edges[n].max(self.edges[n - 1]);
        }
    }

    /// The line of the table at a side of a cell
    fn line(&self, side: usize, cell: usize, first: bool, last: bool) -> Option<Border> {
        let outside = match side {
            0 => first,
            1 => cell == 0,
            2 => last,
            _ => cell + 1 == self.cells.len(),
        };
        self.lines[if outside { side } else { 4 + side % 2 }]
    }
}

fn merge(flags: u8) -> Merge {
    match flags {
        1 => Merge::Above,
        2 | 3 => Merge::Below,
        _ => Merge::None,
    }
}

fn upright(value: u8) -> Upright {
    match value {
        1 => Upright::Middle,
        2 => Upright::Bottom,
        _ => Upright::Top,
    }
}

/// A table that is not at its end yet
#[derive(Default)]
struct Open {
    rows: Vec<Line>,
    cells: Vec<Vec<Block>>,
    blocks: Vec<Block>,
}

/// Collects blocks and makes tables of them.
#[derive(Default)]
pub struct Builder {
    out: Vec<Block>,
    open: Vec<Open>,
}

impl Builder {
    /// Says how deep in tables the next paragraph lies. Gives whether that is too deep.
    pub fn depth(&mut self, depth: usize) -> bool {
        while self.open.len() > depth {
            self.close();
        }
        self.open.resize_with(depth.min(DEEPEST_TABLE), Open::default);
        depth > DEEPEST_TABLE
    }

    pub fn push(&mut self, block: Block) {
        self.open.last_mut().map_or(&mut self.out, |open| &mut open.blocks).push(block);
    }

    pub fn end_cell(&mut self) {
        if let Some(open) = self.open.last_mut() {
            open.cells.push(core::mem::take(&mut open.blocks));
        }
    }

    pub fn end_row(&mut self, list: &[u8]) {
        if let Some(open) = self.open.last_mut() {
            if !open.blocks.is_empty() {
                open.cells.push(core::mem::take(&mut open.blocks));
            }
            let cells = core::mem::take(&mut open.cells);
            if !cells.is_empty() {
                open.rows.push(Line::read(cells, list));
            }
        }
    }

    fn close(&mut self) {
        // A damaged file may lack the end of the last row.
        self.end_row(&[]);
        let Some(open) = self.open.pop().filter(|open| !open.rows.is_empty()) else { return };
        self.push(Block::Table(Rc::new(table(open.rows))));
    }

    pub fn finish(mut self) -> Vec<Block> {
        self.depth(0);
        if !matches!(self.out.last(), Some(Block::Paragraph(_))) {
            self.push(Block::Paragraph(Rc::default()));
        }
        self.out
    }
}

/// All edges of the table without those that are nearly the same
fn grid(rows: &[Line]) -> Vec<i32> {
    let mut all: Vec<i32> = rows.iter().flat_map(|row| row.edges.iter().copied()).collect();
    all.sort_unstable();
    let mut near = 5;
    loop {
        let mut kept: Vec<i32> = Vec::new();
        for edge in &all {
            if kept.last().is_none_or(|last| edge - last > near) {
                kept.push(*edge);
            }
        }
        if kept.len() <= MOST_COLUMNS {
            return kept;
        }
        near *= 2;
    }
}

fn table(mut rows: Vec<Line>) -> Table {
    rows.iter_mut().for_each(Line::mend);
    let edges = grid(&rows);
    let column = |edge: i32| edges.partition_point(|known| *known <= edge).saturating_sub(1);
    let first = &rows[0];
    let line = |n: usize| first.lines[n].unwrap_or_default();
    let side = twips(first.gap);
    let usual = [0, side, 0, side];
    let format = TableFormat {
        align: first.align,
        left: twips(edges[0]),
        borders: Borders { top: line(0), left: line(1), bottom: line(2), right: line(3) },
        between_rows: line(4),
        between_columns: line(5),
        padding: core::array::from_fn(|n| first.padding[n].unwrap_or(usual[n]).max(0)),
        ..Default::default()
    };
    let lines = first.lines;
    let count = rows.len();
    let mut table = Table { format, grid: edges.windows(2).map(|pair| twips(pair[1] - pair[0])).collect(), rows: Vec::with_capacity(count) };
    for (number, mut line) in rows.into_iter().enumerate() {
        let start = column(line.edges[0]);
        let mut row = Row { skip: start as u16, height: line.height, exact: line.exact, header: line.header, whole: line.whole, ..Default::default() };
        let mut at = start;
        for (n, blocks) in core::mem::take(&mut line.cells).into_iter().enumerate() {
            let place = &line.places[n];
            let end = column(line.edges[n + 1]).max(at + usize::from(!place.joined));
            let span = (end - at) as u16;
            at = end;
            if let (true, Some(cell)) = (place.joined, row.cells.last_mut()) {
                cell.span += span;
                // Nothing is shown of it, but text would be missed.
                let empty = blocks.iter().all(|block| matches!(block, Block::Paragraph(p) if p.is_empty()));
                cell.blocks.extend(blocks.into_iter().filter(|_| !empty));
                continue;
            }
            row.cells.push(cell(place, blocks, span.max(1)));
        }
        // Rows may have other lines than the first one.
        if line.lines != lines {
            line.cells.resize(row.cells.len(), Vec::new());
            for (n, cell) in row.cells.iter_mut().enumerate() {
                for (side, own) in [&mut cell.top, &mut cell.left, &mut cell.bottom, &mut cell.right].into_iter().enumerate() {
                    *own = own.or(Some(line.line(side, n, number == 0, number + 1 == count).unwrap_or_default()));
                }
            }
        }
        for cell in &mut row.cells {
            if let Some(own) = &mut cell.padding {
                *own = core::array::from_fn(|n| if own[n] < 0 { table.format.padding[n] } else { own[n] });
            }
        }
        let needed = usize::from(row.skip) + row.cells.iter().map(|cell| usize::from(cell.span)).sum::<usize>();
        if table.grid.len() < needed {
            table.grid.resize(needed, 15 * TWIP);
        }
        table.rows.push(row);
    }
    table
}

fn cell(place: &Place, mut blocks: Vec<Block>, span: u16) -> Cell {
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        blocks.extend(vec![Block::Paragraph(Rc::default())]);
    }
    let [top, left, bottom, right] = place.lines;
    let own = place.padding.iter().any(Option::is_some);
    Cell {
        blocks,
        span,
        merge: place.merge,
        top,
        left,
        bottom,
        right,
        ground: place.ground,
        // What the cell leaves open is below zero until the table is whole.
        padding: own.then(|| place.padding.map(|side| side.unwrap_or(-1))),
        upright: place.upright,
        kept: None,
    }
}
