// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables.

use super::table_style::{self, TableLook, Uses};
use super::{body, letters, State};
use crate::kept::{Mark, Place, Raw};
use crate::origin::TableLines;
use crate::value::{attr_number, attr_twips, on};
use crate::Error;
use alloc::{rc::Rc, vec, vec::Vec};
use libdocument::length::TWIP;
use libdocument::{Block, Border, Cell, Colour, Length, Loss, Merge, Row, StyleKind, Table, TableFormat, DEEPEST_TABLE};
use libopc::xml::{Reader, Tag};

const MOST_SPAN: i64 = 1000;
/// `w:tblLook` of a table that uses no rules of its style
pub(crate) const NO_RULES: &str = "0600";

/// Room between the edge of a cell and its text: top, left, bottom, right.
pub fn padding(reader: &mut Reader) -> Result<[Option<Length>; 4], Error> {
    let mut found = [None; 4];
    reader.children(|_, tag| {
        let place = match tag.key() {
            ("w", "top") => 0,
            ("w", "left" | "start") => 1,
            ("w", "bottom") => 2,
            ("w", "right" | "end") => 3,
            _ => return Ok(()),
        };
        if tag.attr("w", "type") != Some("pct") {
            found[place] = attr_twips(&tag, "w");
        }
        Ok::<(), Error>(())
    })?;
    Ok(found)
}

fn keep(raw: Raw) -> Option<Rc<libdocument::Kept>> {
    (!raw.is_empty()).then(|| Mark::Xml(Place::Properties, raw).keep(""))
}

/// Adds the table that was just started to `out`.
pub fn read(reader: &mut Reader, state: &mut State, out: &mut Vec<Block>) -> Result<(), Error> {
    state.tables += 1;
    let mut found = Found { uses: Uses::read_none(), ..Default::default() };
    let result = reader.children(|reader, tag| found.child(reader, &tag, state));
    state.tables -= 1;
    result?;
    let mut table = found.finish(state);
    // Each row and cell has its place, or programs do not open the file again.
    table.rows.retain(|row| !row.cells.is_empty());
    if state.tables >= DEEPEST_TABLE {
        state.lose(Loss::DeepTables);
        out.extend(table.rows.into_iter().flat_map(|row| row.cells).flat_map(|cell| cell.blocks));
    } else if !table.rows.is_empty() {
        out.push(Block::Table(Rc::new(table)));
    }
    Ok(())
}

#[derive(Default)]
struct Found {
    table: Table,
    uses: Uses,
    borders: [Option<Border>; 6],
    padding: [Option<Length>; 4],
    kept: Raw,
    /// Cells with a ground of their own
    grounds: Vec<Vec<bool>>,
}

impl Default for Uses {
    fn default() -> Self {
        Uses::read_none()
    }
}

impl Uses {
    fn read_none() -> Uses {
        Uses { first_row: false, last_row: false, first_column: false, last_column: false, rows: false, columns: false }
    }
}

impl Found {
    fn child(&mut self, reader: &mut Reader, tag: &Tag, state: &mut State) -> Result<(), Error> {
        match tag.key() {
            ("w", "tblPr") => self.properties(reader, state),
            ("w", "tblGrid") => reader.children(|_, tag| {
                if tag.key() == ("w", "gridCol") && self.table.grid.len() < MOST_SPAN as usize {
                    self.table.grid.push(attr_twips(&tag, "w").unwrap_or(0).max(0));
                }
                Ok(())
            }),
            ("w", "tr") => self.row(reader, state),
            ("w", "bookmarkStart" | "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd") => {
                state.waiting_mark(tag);
                Ok(())
            }
            ("w", "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo") => {
                body::note_wrapper(tag, state);
                reader.children(|reader, tag| self.child(reader, &tag, state))
            }
            ("w", "tblPrEx" | "del" | "moveFrom") => {
                body::note_wrapper(tag, state);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn properties(&mut self, reader: &mut Reader, state: &mut State) -> Result<(), Error> {
        reader.children(|reader, tag| {
            let format = &mut self.table.format;
            match tag.key() {
                ("w", "tblStyle") => format.style = tag.attr("w", "val").and_then(|key| state.style(StyleKind::Table, key)),
                ("w", "jc") => format.align = tag.attr("w", "val").map(letters::align).unwrap_or_default(),
                ("w", "tblInd") => format.left = attr_twips(&tag, "w").unwrap_or(0),
                ("w", "tblBorders") => self.borders = letters::borders(reader, state)?,
                ("w", "tblCellMar") => self.padding = padding(reader)?,
                ("w", "tblPrChange") => state.lose(Loss::TrackedChanges),
                // The writer counts it again.
                ("w", "tblW") if matches!(tag.attr("w", "type"), None | Some("dxa")) => {}
                ("w", name) => {
                    if name == "tblLook" {
                        self.uses = Uses::read(&tag);
                        if tag.attr("w", "val") == Some(NO_RULES) {
                            return Ok(());
                        }
                    }
                    self.kept.add(Raw::capture(reader, &state.links)?);
                }
                _ => {}
            }
            Ok::<(), Error>(())
        })
    }

    fn row(&mut self, reader: &mut Reader, state: &mut State) -> Result<(), Error> {
        let (mut row, mut kept, mut grounds) = (Row::default(), Raw::default(), Vec::new());
        reader.children(|reader, tag| row_child(reader, &tag, state, &mut row, &mut kept, &mut grounds))?;
        row.kept = keep(kept);
        self.table.rows.push(row);
        self.grounds.push(grounds);
        Ok(())
    }

    fn finish(self, state: &mut State) -> Table {
        let mut table = self.table;
        let look = table.format.style.and_then(|id| state.table_looks.get(&id.0));
        let format = &mut table.format;
        lines(format, &self.borders, &self.padding, look);
        format.kept = keep(self.kept);
        let whole = format.padding;
        for own in table.rows.iter_mut().flat_map(|row| &mut row.cells).filter_map(|cell| cell.padding.as_mut()) {
            *own = core::array::from_fn(|n| if own[n] < 0 { whole[n] } else { own[n] });
        }
        mend_grid(&mut table);
        if let Some(look) = look {
            table_style::apply(&mut table, look, self.uses, &self.grounds, &state.doc.styles);
        }
        table
    }
}

/// Lines and padding: the own ones, or those of the style.
fn lines(format: &mut TableFormat, own: &[Option<Border>; 6], room: &[Option<Length>; 4], look: Option<&TableLook>) {
    let line = |n: usize| own[n].or(look.and_then(|look| look.all.borders[n]));
    format.borders = letters::around([0, 1, 2, 3, 4, 5].map(line));
    (format.between_rows, format.between_columns) = (line(4).unwrap_or_default(), line(5).unwrap_or_default());
    let usual = [0, 108 * TWIP, 0, 108 * TWIP];
    format.padding = core::array::from_fn(|n| room[n].or(look.and_then(|look| look.padding[n])).unwrap_or(usual[n]).max(0));
}

/// What a table has that sets nothing of its own.
pub fn lines_of(look: &TableLook) -> TableLines {
    let mut format = TableFormat::default();
    lines(&mut format, &[None; 6], &[None; 4], Some(look));
    TableLines::of(&format)
}

/// Some files have fewer columns in the grid than in the rows, or none at all.
fn mend_grid(table: &mut Table) {
    let needed = (0..table.rows.len()).filter_map(|r| table.starts(r).last().map(|(at, cell)| at + cell.span as usize)).max().unwrap_or(1);
    let usual = 1440 * TWIP;
    if table.grid.len() < needed.min(MOST_SPAN as usize) {
        table.grid.resize(needed.min(MOST_SPAN as usize), usual);
    }
    if table.grid.iter().all(|width| *width == 0) {
        table.grid.fill(usual);
    }
}

fn row_child(
    reader: &mut Reader,
    tag: &Tag,
    state: &mut State,
    row: &mut Row,
    kept: &mut Raw,
    grounds: &mut Vec<bool>,
) -> Result<(), Error> {
    match tag.key() {
        ("w", "trPr") => reader.children(|reader, tag| {
            match tag.key() {
                ("w", "gridBefore") => row.skip = attr_number(&tag, "val").unwrap_or(0).clamp(0, MOST_SPAN) as u16,
                ("w", "trHeight") => {
                    row.height = attr_twips(&tag, "val").unwrap_or(0).max(0);
                    row.exact = tag.attr("w", "hRule") == Some("exact");
                }
                ("w", "tblHeader") => row.header = on(&tag),
                ("w", "cantSplit") => row.whole = on(&tag),
                ("w", "ins" | "del" | "trPrChange") => state.lose(Loss::TrackedChanges),
                // The writer counts them again.
                ("w", "gridAfter" | "wBefore" | "wAfter" | "cnfStyle") => {}
                ("w", _) => kept.add(Raw::capture(reader, &state.links)?),
                _ => {}
            }
            Ok(())
        }),
        ("w", "tc") => {
            let (cell, ground) = cell(reader, state)?;
            row.cells.push(cell);
            grounds.push(ground);
            Ok(())
        }
        ("w", "bookmarkStart" | "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd") => {
            state.waiting_mark(tag);
            Ok(())
        }
        ("w", "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo") => {
            body::note_wrapper(tag, state);
            reader.children(|reader, tag| row_child(reader, &tag, state, row, kept, grounds))
        }
        _ => {
            body::note_wrapper(tag, state);
            Ok(())
        }
    }
}

fn cell(reader: &mut Reader, state: &mut State) -> Result<(Cell, bool), Error> {
    let mut cell = Cell { blocks: Vec::new(), ..Default::default() };
    let (mut kept, mut has_ground) = (Raw::default(), false);
    let mut own_padding = None;
    let mut blocks = Vec::new();
    reader.children(|reader, tag| {
        if tag.key() != ("w", "tcPr") {
            return body::block(reader, &tag, state, &mut blocks);
        }
        reader.children(|reader, tag| {
            let val = tag.attr("w", "val");
            match tag.key() {
                ("w", "gridSpan") => cell.span = attr_number(&tag, "val").unwrap_or(1).clamp(1, MOST_SPAN) as u16,
                ("w", "vMerge") => cell.merge = if val == Some("restart") { Merge::Below } else { Merge::Above },
                ("w", "hMerge") => state.lose_named("Joined cells of an old kind"),
                ("w", "tcBorders") => {
                    let [top, left, bottom, right, ..] = letters::borders(reader, state)?;
                    (cell.top, cell.left, cell.bottom, cell.right) = (top, left, bottom, right);
                }
                ("w", "shd") => {
                    let ground = letters::ground(&tag);
                    has_ground = ground.is_some();
                    cell.ground = ground.unwrap_or(Colour::Auto);
                }
                ("w", "tcMar") => own_padding = Some(padding(reader)?),
                ("w", "vAlign") => {
                    cell.upright = match val {
                        Some("center") => libdocument::table::Upright::Middle,
                        Some("bottom") => libdocument::table::Upright::Bottom,
                        _ => libdocument::table::Upright::Top,
                    }
                }
                ("w", "cellIns" | "cellDel" | "cellMerge" | "tcPrChange") => state.lose(Loss::TrackedChanges),
                ("w", "tcW" | "cnfStyle") => {}
                ("w", _) => kept.add(Raw::capture(reader, &state.links)?),
                _ => {}
            }
            Ok::<(), Error>(())
        })
    })?;
    body::settle(state, &mut blocks);
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        blocks.extend(vec![Block::Paragraph(Rc::default())]);
    }
    cell.blocks = blocks;
    // What the cell leaves open is below zero until the table is whole.
    cell.padding = own_padding.map(|own: [Option<Length>; 4]| own.map(|side| side.map_or(-1, |side| side.max(0))));
    cell.kept = keep(kept);
    Ok((cell, has_ground))
}

