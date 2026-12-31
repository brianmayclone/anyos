// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables as tables of the document.

use crate::grid::{Area, Cell as From, Grid};
use crate::letters::{border, fill, points};
use crate::proto::Message;
use crate::styles::chain;
use crate::text::{Reader, PARAGRAPH};
use crate::value::{show, Value};
use crate::Error;
use alloc::{collections::BTreeMap, rc::Rc, vec::Vec};
use libdocument::*;

/// Cells of a table of text. The program itself has far fewer.
const MOST_CELLS: usize = 1 << 20;

/// Look of the cells with a style
#[derive(Clone, Default)]
struct Face {
    ground: Option<Colour>,
    upright: Upright,
    padding: Option<[Length; 4]>,
}

/// A field of a style, or of the nearest one below it that has it
fn field<'a, T>(chain: &[(u64, Message<'a>)], get: impl Fn(Message<'a>) -> Option<T>) -> Option<T> {
    chain.iter().rev().find_map(|(_, style)| get(style.message(11)?))
}

impl<'a> Reader<'a> {
    fn face(&mut self, id: u64) -> Face {
        let chain = chain(self.store, id);
        let padding = |from: Message| [2, 1, 4, 3].map(|side| points(from.float(side).unwrap_or(0.0).max(0.0)));
        Face {
            ground: field(&chain, |cell| cell.message(1)).and_then(fill),
            upright: match field(&chain, |cell| cell.number(8)) {
                Some(1) => Upright::Middle,
                Some(2) => Upright::Bottom,
                _ => Upright::Top,
            },
            padding: field(&chain, |cell| cell.message(9)).map(padding),
        }
    }

    /// The name of a table if it is shown, and the table
    pub fn table(&mut self, id: u64) -> Result<Vec<Block>, Error> {
        let store = self.store;
        let grid = Grid::read(store, id)?;
        let mut blocks = Vec::new();
        if grid.model.flag(22).unwrap_or(false) {
            let name = grid.model.text(8).unwrap_or_default();
            blocks.extend(self.plain(&name, grid.model.reference(30))?);
        }
        let shown = |lines: &[crate::grid::Line]| -> Vec<usize> { (0..lines.len()).filter(|n| !lines[*n].is_hidden).collect() };
        let (rows, columns) = (shown(&grid.rows), shown(&grid.columns));
        if rows.len() < grid.rows.len() || columns.len() < grid.columns.len() {
            self.lose("Hidden rows and columns");
        }
        if rows.is_empty() || columns.is_empty() {
            return Ok(blocks);
        }
        if rows.len().saturating_mul(columns.len()) > MOST_CELLS {
            return Err(Error::TooLarge);
        }
        // Empty cells count too: a few bytes may name a very large table many times.
        self.count_letters(rows.len() * columns.len() * PARAGRAPH)?;
        let mut faces: BTreeMap<u64, Face> = BTreeMap::new();
        let style = grid.model.reference(3).map(|id| chain(store, id)).unwrap_or_default();
        let line = |id: u32| field(&style, |table| table.message(id)).map(border).unwrap_or_default();
        let is_on = |id: u32| field(&style, |table| table.flag(id)).unwrap_or(true);
        let band = field(&style, |table| table.message(2)).and_then(fill).filter(|_| is_on(1));
        let only = |yes: bool, line: Border| if yes { line } else { Border::default() };
        let (across, down) = (only(is_on(38), line(58)), only(is_on(38), line(59)));
        let mut table = Table {
            format: TableFormat {
                borders: Borders { top: across, bottom: across, left: down, right: down },
                between_rows: only(is_on(34), line(60)),
                between_columns: only(is_on(33), line(61)),
                ..TableFormat::default()
            },
            ..Table::default()
        };
        let head_line = line(46);
        let size = |line: &crate::grid::Line, usual: u32| points(line.size.or(grid.model.float(usual)).unwrap_or(20.0));
        table.grid = columns.iter().map(|n| size(&grid.columns[*n], 17).max(1)).collect();
        let strokes = self.strokes(grid.model);
        // Cells of areas, by the place that they are seen at
        let mut covered: BTreeMap<(usize, usize), &Area> = BTreeMap::new();
        for area in &grid.areas {
            for row in area.row..area.row + area.rows {
                covered.insert((row, area.column), area);
            }
        }
        for (n, row) in rows.iter().copied().enumerate() {
            let is_head = row < grid.header_rows;
            let mut new = Row { height: size(&grid.rows[row], 16), header: is_head, ..Row::default() };
            let mut at = 0;
            while at < columns.len() {
                // An area may begin in a hidden column or row.
                let column = columns[at];
                let area = covered.range((row, 0)..=(row, column)).next_back().map(|(_, area)| **area);
                let area = area.filter(|area| column < area.column + area.columns);
                let end = area.map_or(column + 1, |area| area.column + area.columns);
                let span = columns[at..].iter().take_while(|c| **c < end).count().max(1);
                let is_start = area.is_none_or(|area| rows[..n].last().is_none_or(|before| *before < area.row));
                let source = area.map_or((row, column), |area| (area.row, area.column));
                let (text_style, cell_style) = grid.region(source.0, source.1);
                let empty = From::default();
                let from = grid.cells.get(&(source.0 as u32, source.1 as u32)).unwrap_or(&empty);
                let face = from.style.or(cell_style).map(|id| match faces.get(&id) {
                    Some(face) => face.clone(),
                    None => {
                        let face = self.face(id);
                        faces.insert(id, face.clone());
                        face
                    }
                });
                let face = face.unwrap_or_default();
                let is_body = row >= grid.header_rows && row < grid.rows.len() - grid.footer_rows && column >= grid.header_columns;
                let banded = band.filter(|_| is_body && (row - grid.header_rows) % 2 == 1);
                let mut cell = Cell {
                    span: span as u16,
                    ground: face.ground.filter(|ground| *ground != Colour::Rgb(0xFFFFFF)).or(banded).or(face.ground).unwrap_or_default(),
                    padding: face.padding,
                    upright: face.upright,
                    ..Cell::default()
                };
                let goes_on = area.is_some_and(|area| rows.get(n + 1).is_some_and(|next| *next < area.row + area.rows));
                cell.merge = match (is_start, goes_on) {
                    (false, _) => Merge::Above,
                    (true, true) => Merge::Below,
                    _ => Merge::None,
                };
                if is_start {
                    cell.blocks = self.cell(from, from.text_style.or(text_style))?;
                }
                if is_head && row + 1 == grid.header_rows && head_line.width > 0 {
                    cell.bottom = Some(head_line);
                }
                let side = |side: usize, line: usize, place: usize| strokes[side].get(&(line as u32))?.at(place as i64);
                cell.left = side(0, column, row).or(cell.left);
                cell.right = side(1, columns[at + span - 1], row).or(cell.right);
                cell.top = side(2, row, column).or(cell.top);
                cell.bottom = side(3, row, column).or(cell.bottom);
                new.cells.push(cell);
                at += span;
            }
            table.rows.push(new);
        }
        blocks.push(Block::Table(Rc::new(table)));
        Ok(blocks)
    }

    fn cell(&mut self, from: &From, style: Option<u64>) -> Result<Vec<Block>, Error> {
        if let Value::Rich(id) = from.value {
            let blocks = self.story(id, style)?;
            return Ok(if blocks.is_empty() { alloc::vec![Block::Paragraph(Rc::default())] } else { blocks });
        }
        let (text, is_exact) = show(&from.value, from.format, self.signs);
        if !is_exact {
            self.lose("Formats of numbers in tables");
        }
        if from.formula.is_some() {
            self.lose("Formulas in tables");
        }
        if from.comment.is_some() {
            self.doc.lose(Loss::Comments);
        }
        let mut blocks = self.plain(&text, style)?;
        // Numbers stand on the right if the style leaves the side open.
        let is_number = matches!(from.value, Value::Number(_) | Value::Currency(_) | Value::Date(_) | Value::Duration(_));
        let is_natural = style.is_none_or(|id| self.styles.paragraph(self.store, id, &mut self.doc).is_natural);
        if is_number && is_natural {
            if let Some(Block::Paragraph(first)) = blocks.first_mut() {
                Rc::make_mut(first).own.align = Some(Align::Right);
            }
        }
        Ok(blocks)
    }

    /// Lines that were set by hand, for the left, right, top and bottom of cells
    fn strokes(&mut self, model: Message) -> [BTreeMap<u32, Strokes>; 4] {
        let sidecar = model.reference(49).and_then(|id| self.store.object(id));
        let mut found: [BTreeMap<u32, Strokes>; 4] = Default::default();
        let Some(sidecar) = sidecar else { return found };
        for (side, lines) in found.iter_mut().enumerate() {
            for layer in sidecar.message.references(side as u32 + 4).filter_map(|id| self.store.object(id)) {
                let Some(line) = layer.message.number(1) else { continue };
                let runs = layer.message.messages(2).filter_map(|run| {
                    let start = run.signed(1).unwrap_or(0);
                    Some((start, start.checked_add(i64::try_from(run.number(2)?).ok()?)?, border(run.message(3)?)))
                });
                let mut runs: Vec<_> = runs.collect();
                runs.sort_by_key(|(start, ..)| *start);
                lines.entry(line as u32).or_insert(Strokes(runs));
            }
        }
        found
    }
}

/// Pieces of a line: start, end and look
struct Strokes(Vec<(i64, i64, Border)>);

impl Strokes {
    fn at(&self, place: i64) -> Option<Border> {
        let before = self.0.partition_point(|(start, ..)| *start <= place);
        self.0[..before].last().filter(|(_, end, _)| place < *end).map(|(.., border)| *border)
    }
}

