// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables.

use super::styles::Automatic;
use super::{body, State};
use crate::kept::Mark;
use crate::value::{colour, length, number, percent};
use crate::{Error, NAMES};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec, vec::Vec};
use libdocument::length::{part, LARGEST};
use libdocument::{Align, Block, Cell, Merge, Row, Table, TableFormat, Upright, DEEPEST_TABLE};
use libopc::xml::{Event, Reader, Tag};

const MOST_COLUMNS: usize = 1000;

struct Grid {
    out: Table,
    /// Shares of columns whose width is not said
    shares: Vec<Option<i64>>,
    /// Cells that go on in rows below, by column: rows left and the cell
    down: BTreeMap<usize, (usize, Cell)>,
    /// The usual style of cells by column
    usual: Vec<Option<String>>,
    /// Title and description
    about: String,
}

/// Text in cells that a joined cell covers. Programs keep it, so it stays in the file.
pub const COVERED: &str = "Hidden text of joined cells";

pub fn read(reader: &mut Reader, tag: &Tag, state: &mut State, out: &mut Vec<Block>) -> Result<(), Error> {
    let style = state.named("table", tag.attr("table", "style-name"));
    let page = body::begin(state, &style, out);
    if state.tables == DEEPEST_TABLE {
        state.lose(libdocument::Loss::DeepTables);
        return flat(reader, state, out);
    }
    let format = |name: &str| style.others.get("table", name);
    let mut table = Table { format: TableFormat { padding: [0; 4], ..Default::default() }, ..Default::default() };
    table.format.align = match format("align") {
        Some("center") => Align::Centre,
        Some("right") => Align::Right,
        _ => Align::Left,
    };
    let edge = |name: &str| style.others.length("fo", name).unwrap_or(0);
    if !matches!(format("align"), Some("center" | "right")) {
        table.format.left = edge("margin-left");
    }
    let name = tag.attr("table", "name").map(|name| ("table:name".into(), name.into()));
    let share = style.others.get("style", "rel-width").and_then(percent).map(|share| part(state.room, share.clamp(1, 1000), 1000));
    let width = style.others.length("style", "width").or(share).unwrap_or(state.room - edge("margin-left") - edge("margin-right"));
    let mut grid = Grid { out: table, shares: Vec::new(), down: BTreeMap::new(), usual: Vec::new(), about: String::new() };
    state.tables += 1;
    let outside = state.room;
    rows(reader, state, &mut grid, width.clamp(0, LARGEST), false)?;
    state.room = outside;
    state.tables -= 1;
    let mut table = grid.out;
    if name.is_some() || !grid.about.is_empty() {
        table.format.kept = Some(Mark::Rest(name.into_iter().collect(), grid.about).keep(""));
    }
    widths(&mut table.grid, &grid.shares, width.clamp(0, LARGEST));
    state.more_cells(table.rows.len().saturating_mul(table.grid.len().max(1)))?;
    if table.rows.is_empty() {
        return Ok(());
    }
    if page {
        // As in Word: a table begins a page with its first paragraph.
        if let Some(Block::Paragraph(first)) = table.rows[0].cells.first_mut().and_then(|cell| cell.blocks.first_mut()) {
            Rc::make_mut(first).own.page_before = Some(true);
        }
    }
    out.push(Block::Table(Rc::new(table)));
    Ok(())
}

/// Tables that lie too deep: only their text.
fn flat(reader: &mut Reader, state: &mut State, out: &mut Vec<Block>) -> Result<(), Error> {
    reader.children(|reader, tag| match tag.key() {
        ("table", "table-cell" | "covered-table-cell") => reader.children(|reader, tag| body::block(reader, &tag, state, None, out)),
        ("table", _) => flat(reader, state, out),
        _ => Ok(()),
    })
}

/// Columns and rows, also those in groups
fn rows(reader: &mut Reader, state: &mut State, grid: &mut Grid, width: i64, header: bool) -> Result<(), Error> {
    reader.children(|reader, tag| {
        match tag.key() {
            ("table", "table-column") => {
                let count = tag.attr("table", "number-columns-repeated").and_then(number).unwrap_or(1).max(1) as usize;
                let count = count.min(MOST_COLUMNS - grid.shares.len().min(MOST_COLUMNS));
                let style = state.named("table-column", tag.attr("table", "style-name"));
                let own = style.others.length("style", "column-width").map(|width| width.clamp(0, LARGEST));
                let share = style.others.get("style", "rel-column-width").and_then(|text| number(text.strip_suffix('*')?));
                for _ in 0..count {
                    grid.out.grid.push(own.unwrap_or(0));
                    grid.shares.push(if own.is_some() { None } else { Some(share.unwrap_or(1).clamp(1, 1 << 24)) });
                    grid.usual.push(tag.attr("table", "default-cell-style-name").map(String::from));
                }
            }
            ("table", "table-header-rows") => rows(reader, state, grid, width, true)?,
            ("table", "table-rows" | "table-row-group" | "table-columns" | "table-column-group" | "table-header-columns") => {
                rows(reader, state, grid, width, header)?;
            }
            ("table", "title" | "desc") => grid.about += &reader.capture()?,
            ("table", "table-row") => {
                // The widths are needed for tables in the cells.
                let shares = core::mem::take(&mut grid.shares);
                widths(&mut grid.out.grid, &shares, width);
                grid.shares = vec![None; shares.len()];
                let count = tag.attr("table", "number-rows-repeated").and_then(number).unwrap_or(1).max(1) as usize;
                let before = state.cells;
                let row = row(reader, &tag, state, grid, header)?;
                let count = state.repeat(count)?.min(100_000);
                // Tables in the row are there again and again.
                state.more_cells((state.cells - before).saturating_mul(count - 1))?;
                grid.out.rows.extend(core::iter::repeat_n(row, count));
            }
            _ => {}
        }
        Ok(())
    })
}

/// Divides what is left of the width.
fn widths(grid: &mut [i64], shares: &[Option<i64>], width: i64) {
    let left = (width - grid.iter().sum::<i64>()).max(0);
    let all: i64 = shares.iter().flatten().sum();
    for (column, share) in grid.iter_mut().zip(shares) {
        if let Some(share) = share {
            *column = part(left, *share, all);
        }
    }
}

fn row(reader: &mut Reader, tag: &Tag, state: &mut State, grid: &mut Grid, header: bool) -> Result<Row, Error> {
    let style = state.named("table-row", tag.attr("table", "style-name"));
    let usual = tag.attr("table", "default-cell-style-name").map(String::from);
    let exact = style.others.length("style", "row-height");
    let mut row = Row {
        height: exact.or_else(|| style.others.length("style", "min-row-height")).unwrap_or(0).max(0),
        exact: exact.is_some_and(|height| height > 0),
        header,
        whole: style.others.get("fo", "keep-together") == Some("always"),
        ..Default::default()
    };
    let mut at = 0usize;
    // Columns that belong to a cell of this row
    let mut covered = 0usize;
    reader.children(|reader, tag| {
        let count = tag.attr("table", "number-columns-repeated").and_then(number).unwrap_or(1).max(1) as usize;
        let count = state.repeat(count.min(MOST_COLUMNS))?;
        match tag.key() {
            ("table", "table-cell") => {
                let spans = |name: &str| tag.attr("table", name).and_then(number).unwrap_or(1).clamp(1, 1 << 20) as usize;
                let span = spans("number-columns-spanned").min(MOST_COLUMNS);
                let name = tag.attr("table", "style-name").map(String::from);
                let name = name.or_else(|| usual.clone()).or_else(|| grid.usual.get(at).cloned().flatten());
                let style = state.named("table-cell", name.as_deref());
                let mut cell = cell(&style, state);
                cell.span = span as u16;
                if tag.attr("table", "formula").is_some() {
                    state.lose_named("Calculations in tables");
                }
                let room = grid.out.grid.iter().skip(at).take(span).sum::<i64>();
                let sides = cell.padding.unwrap_or_default();
                state.room = (room - sides[1] - sides[3]).max(0);
                let before = state.cells;
                cell.blocks = body::story(reader, state)?;
                state.more_cells((state.cells - before).saturating_mul(count - 1))?;
                if cell.blocks.is_empty() {
                    cell.blocks.push(Block::Paragraph(Rc::default()));
                }
                let below = spans("number-rows-spanned");
                for _ in 0..count {
                    if at >= MOST_COLUMNS {
                        break;
                    }
                    if below > 1 {
                        let rest = Cell { merge: Merge::Above, blocks: vec![Block::Paragraph(Rc::default())], ..cell.clone() };
                        grid.down.insert(at, (below - 1, rest));
                        cell.merge = Merge::Below;
                    }
                    row.cells.push(cell.clone());
                    at += span;
                    covered = span - 1;
                }
            }
            ("table", "covered-table-cell") => {
                let hidden = hidden(reader)?;
                let blocks = if hidden.is_empty() || covered >= count { None } else { Some(blocks_of(&hidden, state)?) };
                for _ in 0..count {
                    if covered > 0 {
                        if let (false, Some(cell)) = (hidden.is_empty(), row.cells.last_mut()) {
                            // With the number of columns from the end of the cell
                            keep_hidden(cell, covered, &hidden);
                        }
                        covered -= 1;
                    } else if let Some((left, cell)) = grid.down.get_mut(&at) {
                        covered = usize::from(cell.span) - 1;
                        let mut cell = cell.clone();
                        cell.blocks = blocks.clone().unwrap_or(cell.blocks);
                        row.cells.push(cell.clone());
                        let here = at;
                        at += usize::from(cell.span);
                        *left -= 1;
                        if *left == 0 {
                            grid.down.remove(&here);
                        }
                    } else if at < MOST_COLUMNS {
                        // Covered by nothing: the file is wrong, the column stays.
                        let mut cell = Cell::default();
                        cell.blocks = blocks.clone().unwrap_or(cell.blocks);
                        row.cells.push(cell);
                        at += 1;
                    }
                }
            }
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    // Cells that the row says nothing about do not go on.
    grid.down.retain(|column, _| *column < at);
    while grid.out.grid.len() < at.min(MOST_COLUMNS) {
        grid.out.grid.push(0);
        grid.shares.push(None);
        grid.usual.push(None);
    }
    Ok(row)
}

/// The content of a covered cell, empty if there is nothing in it.
fn hidden(reader: &mut Reader) -> Result<String, Error> {
    let mut xml = String::new();
    reader.children(|reader, _| {
        xml += &reader.capture()?;
        Ok::<(), Error>(())
    })?;
    let whole = alloc::format!("<cell>{xml}</cell>");
    let mut inner = Reader::new(&whole, NAMES);
    inner.root()?;
    while let Some(event) = inner.more()? {
        match event {
            Event::Text(text) if !text.trim().is_empty() => return Ok(xml),
            Event::Start(tag) if !matches!(tag.key(), ("text", "p" | "h")) => return Ok(xml),
            _ => {}
        }
    }
    Ok(String::new())
}

fn blocks_of(xml: &str, state: &mut State) -> Result<Vec<Block>, Error> {
    let xml = alloc::format!("<cell>{xml}</cell>");
    let mut inner = Reader::new(&xml, NAMES);
    inner.root()?;
    let mut blocks = body::story(&mut inner, state)?;
    if blocks.is_empty() {
        blocks.push(Block::Paragraph(Rc::default()));
    }
    Ok(blocks)
}

fn keep_hidden(cell: &mut Cell, place: usize, xml: &str) {
    let mut all = match cell.kept.as_deref().and_then(Mark::of) {
        Some(Mark::Rest(all, _)) => all,
        _ => vec![],
    };
    all.push((alloc::format!("{place}"), xml.into()));
    cell.kept = Some(Mark::Rest(all, String::new()).keep(COVERED));
}

fn cell(style: &Automatic, state: &mut State) -> Cell {
    let get = |space: &str, name: &str| style.others.get(space, name);
    let side = |name: &str, side: &str| {
        let own = alloc::format!("{name}-{side}");
        style.others.get("fo", &own).or_else(|| style.others.get("fo", name)).map(String::from)
    };
    let mut line = |name: &str| {
        side("border", name).map(|text| {
            let (line, plain) = crate::value::border(&text);
            if !plain {
                state.lose_named("Patterns of lines");
            }
            line
        })
    };
    let [top, left, bottom, right] = ["top", "left", "bottom", "right"].map(&mut line);
    let padding = ["top", "left", "bottom", "right"].map(|name| side("padding", name).as_deref().and_then(length).map(|gap| gap.max(0)));
    if get("style", "writing-mode").is_some_and(|mode| mode.starts_with("tb")) || get("style", "rotation-angle").is_some_and(|a| a != "0") {
        state.lose_named("Upright text in tables");
    }
    Cell {
        top,
        left,
        bottom,
        right,
        ground: get("fo", "background-color").and_then(colour).unwrap_or_default(),
        padding: padding.iter().any(Option::is_some).then(|| padding.map(Option::unwrap_or_default)),
        upright: match get("style", "vertical-align") {
            Some("middle") => Upright::Middle,
            Some("bottom") => Upright::Bottom,
            _ => Upright::Top,
        },
        ..Default::default()
    }
}
