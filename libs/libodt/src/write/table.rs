// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables.

use super::props::{self, Attrs};
use super::{body, mark, Out};
use crate::kept::Mark;
use crate::value::{to_border, to_colour, to_length};
use alloc::{collections::BTreeMap, rc::Rc, string::String, string::ToString, vec::Vec};
use libdocument::{Align, Block, Border, Cell, Colour, Merge, Row, Table, Upright};
use libopc::xml::Writer;

pub fn write(out: &mut Out, xml: &mut Writer, table: &Table) {
    let begins = core::mem::take(&mut out.begins);
    let columns = (0..table.rows.len()).map(|row| table.starts(row).map(|(at, cell)| at + usize::from(cell.span.max(1))).max().unwrap_or(0));
    let columns = columns.max().unwrap_or(0).max(table.grid.len()).max(1);
    let width: i64 = table.grid.iter().sum();
    let mut attrs = Attrs::new();
    if width > 0 {
        attrs.push(("style:width", to_length(width)));
    }
    let align = match table.format.align {
        Align::Centre => "center",
        Align::Right => "right",
        _ => "left",
    };
    attrs.push(("table:align", align.into()));
    if table.format.left != 0 {
        attrs.push(("fo:margin-left", to_length(table.format.left)));
    }
    attrs.push(("table:border-model", "collapsing".into()));
    if begins.master.is_none() && page_before(table) {
        attrs.push(("fo:break-before", "page".into()));
    }
    if let Some(number) = begins.number {
        attrs.push(("style:page-number", number.to_string()));
    }
    let head = begins.master.map(|name| body::attribute("style:master-page-name", &name)).unwrap_or_default();
    let style = automatic(out, "table", "Table", &head, "style:table-properties", &attrs);

    xml.start("table:table");
    let kept = table.format.kept.as_deref().and_then(mark);
    if let Some(Mark::Rest(rest, _)) = &kept {
        rest.iter().for_each(|(name, value)| xml.attr(name, value));
    }
    xml.attr("table:style-name", &style);
    if let Some(Mark::Rest(_, about)) = &kept {
        xml.raw(about);
    }
    for column in 0..columns {
        let width = table.grid.get(column).copied().unwrap_or(0);
        xml.start("table:table-column");
        if width > 0 {
            let style = automatic(out, "table-column", "Column", "", "style:table-column-properties", &[("style:column-width", to_length(width))].to_vec());
            xml.attr("table:style-name", &style);
        }
        xml.end();
    }
    let heads = table.rows.iter().take_while(|row| row.header).count();
    // By column: the row after the last one that a cell above reaches
    let mut down: BTreeMap<usize, usize> = BTreeMap::new();
    if heads > 0 {
        xml.start("table:table-header-rows");
    }
    for (number, row) in table.rows.iter().enumerate() {
        if number == heads && heads > 0 {
            xml.end();
        }
        out.cells = out.cells.saturating_add(columns);
        if out.cells > crate::MOST_CELLS {
            break;
        }
        self::row(out, xml, table, row, number, columns, &mut down);
    }
    if heads > 0 && heads == table.rows.len() {
        xml.end();
    }
    xml.end();
}

/// Word lets a table begin a page with its first paragraph.
fn page_before(table: &Table) -> bool {
    let first = table.rows.first().and_then(|row| row.cells.first()).and_then(|cell| cell.blocks.first());
    matches!(first, Some(Block::Paragraph(one)) if one.own.page_before == Some(true))
}

fn automatic(out: &mut Out, family: &str, short: &'static str, head: &str, element: &str, attrs: &Attrs) -> String {
    let content = out.piece(|_, xml| props::element(xml, element, attrs));
    out.automatic(family, short, head, &content)
}

fn row(out: &mut Out, xml: &mut Writer, table: &Table, row: &Row, number: usize, columns: usize, down: &mut BTreeMap<usize, usize>) {
    let mut attrs = Attrs::new();
    if row.height > 0 {
        attrs.push((if row.exact { "style:row-height" } else { "style:min-row-height" }, to_length(row.height)));
    }
    attrs.push(("fo:keep-together", if row.whole { "always" } else { "auto" }.into()));
    let style = automatic(out, "table-row", "Row", "", "style:table-row-properties", &attrs);
    xml.start("table:table-row");
    xml.attr("table:style-name", &style);
    empty(xml, usize::from(row.skip));
    let mut end = usize::from(row.skip);
    let cells: Vec<(usize, &Cell)> = table.starts(number).collect();
    for (at, cell) in cells {
        let span = usize::from(cell.span.max(1));
        end = at + span;
        if cell.merge == Merge::Above && down.get(&at).is_some_and(|last| *last > number) {
            let hidden = |block: &Block| !matches!(block, Block::Paragraph(one) if one.is_empty());
            if cell.blocks.iter().any(hidden) {
                xml.start("table:covered-table-cell");
                body::story(out, xml, &cell.blocks);
                xml.end();
            } else {
                covered(xml, 1);
            }
            beside(out, xml, cell, span);
            continue;
        }
        let reach = if cell.merge == Merge::Below { table.reach(number, at) } else { number + 1 };
        down.insert(at, reach);
        let style = cell_style(out, table, cell, number == 0, reach == table.rows.len(), at == 0, end == columns);
        xml.start("table:table-cell");
        if let Some(style) = style {
            xml.attr("table:style-name", &style);
        }
        for (name, count) in [("table:number-columns-spanned", span), ("table:number-rows-spanned", reach - number)] {
            if count > 1 {
                xml.attr(name, &count.to_string());
            }
        }
        if number == 0 && at == 0 && page_before(table) {
            // The table itself says it.
            let mut blocks = cell.blocks.clone();
            if let Some(Block::Paragraph(first)) = blocks.first_mut() {
                Rc::make_mut(first).own.page_before = None;
            }
            body::story(out, xml, &blocks);
        } else {
            body::story(out, xml, &cell.blocks);
        }
        xml.end();
        beside(out, xml, cell, span);
    }
    empty(xml, columns.saturating_sub(end));
    xml.end();
}

/// The columns after the first one of a cell, with the text that it hides.
fn beside(out: &mut Out, xml: &mut Writer, cell: &Cell, span: usize) {
    let hidden = match cell.kept.as_deref().and_then(mark) {
        Some(Mark::Rest(hidden, _)) => hidden,
        _ => Vec::new(),
    };
    for place in (1..span).rev() {
        match hidden.iter().find(|(own, _)| own.parse() == Ok(place)) {
            Some((_, text)) => {
                xml.start("table:covered-table-cell");
                out.raw(xml, text);
                xml.end();
            }
            None => covered(xml, 1),
        }
    }
}

fn covered(xml: &mut Writer, count: usize) {
    (0..count).for_each(|_| xml.empty("table:covered-table-cell", &[]));
}

/// Columns in which the row has no cell
fn empty(xml: &mut Writer, count: usize) {
    for _ in 0..count {
        xml.start("table:table-cell");
        xml.empty("text:p", &[]);
        xml.end();
    }
}

fn cell_style(out: &mut Out, table: &Table, cell: &Cell, first: bool, last: bool, start: bool, end: bool) -> Option<String> {
    let format = &table.format;
    let or = |edge: bool, outer: Border, inner: Border| if edge { outer } else { inner };
    let lines = [
        ("fo:border-top", props::cell_line(cell.top, or(first, format.borders.top, format.between_rows))),
        ("fo:border-left", props::cell_line(cell.left, or(start, format.borders.left, format.between_columns))),
        ("fo:border-bottom", props::cell_line(cell.bottom, or(last, format.borders.bottom, format.between_rows))),
        ("fo:border-right", props::cell_line(cell.right, or(end, format.borders.right, format.between_columns))),
    ];
    let mut attrs: Attrs = lines.into_iter().filter_map(|(name, line)| Some((name, to_border(&line?)))).collect();
    if let Some(padding) = cell.padding.or(Some(format.padding).filter(|padding| *padding != [0; 4])) {
        let names = ["fo:padding-top", "fo:padding-left", "fo:padding-bottom", "fo:padding-right"];
        attrs.extend(names.into_iter().zip(padding).map(|(name, gap)| (name, to_length(gap))));
    }
    if cell.ground != Colour::Auto {
        attrs.push(("fo:background-color", to_colour(cell.ground)));
    }
    match cell.upright {
        Upright::Top => {}
        Upright::Middle => attrs.push(("style:vertical-align", "middle".into())),
        Upright::Bottom => attrs.push(("style:vertical-align", "bottom".into())),
    }
    (!attrs.is_empty()).then(|| automatic(out, "table-cell", "Cell", "", "style:table-cell-properties", &attrs))
}
