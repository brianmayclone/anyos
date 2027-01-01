// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables.

use super::props::{self, Sorted};
use super::{body, Out};
use crate::kept::Mark;
use crate::origin::TableLines;
use crate::read::table::NO_RULES;
use crate::value::to_twips;
use alloc::{rc::Rc, string::String, string::ToString, vec::Vec};
use libdocument::table::Upright;
use libdocument::{Block, Cell, Colour, Kept, Length, Merge, Table};
use libopc::xml::Writer;

const TABLE: &[&str] = &[
    "tblStyle", "tblpPr", "tblOverlap", "bidiVisual", "tblStyleRowBandSize", "tblStyleColBandSize", "tblW", "jc", "tblCellSpacing", "tblInd",
    "tblBorders", "shd", "tblLayout", "tblCellMar", "tblLook", "tblCaption", "tblDescription",
];
const ROW: &[&str] = &["cnfStyle", "divId", "gridBefore", "gridAfter", "wBefore", "wAfter", "cantSplit", "trHeight", "tblHeader"];
const CELL: &[&str] =
    &["cnfStyle", "tcW", "gridSpan", "hMerge", "vMerge", "tcBorders", "shd", "noWrap", "tcMar", "textDirection", "tcFitText", "vAlign", "hideMark"];

fn width(name: &str, length: Length) -> String {
    props::element(name, &[("w:w", &to_twips(length).to_string()), ("w:type", "dxa")])
}

fn padding(out: &mut Out, name: &str, sides: &[Length; 4]) -> String {
    out.piece(|_, xml| {
        xml.start(name);
        for (side, length) in ["w:top", "w:left", "w:bottom", "w:right"].into_iter().zip(sides) {
            xml.raw(&width(side, *length));
        }
        xml.end();
    })
}

fn kept(out: &mut Out, kept: &Option<Rc<Kept>>) -> Vec<String> {
    match kept.as_ref().and_then(|kept| Mark::of(kept)) {
        Some(Mark::Xml(_, raw)) => {
            let part = out.part.clone();
            out.raw(&raw, &part)
        }
        _ => Vec::new(),
    }
}

pub fn write(out: &mut Out, xml: &mut Writer, table: &Table) {
    let format = &table.format;
    let total: Length = table.grid.iter().sum();
    let mut sorted = Sorted::new(TABLE);
    kept(out, &format.kept).into_iter().for_each(|element| sorted.add(element));
    if let Some(style) = out.style_key(format.style) {
        sorted.empty("w:tblStyle", &[("w:val", style)]);
    }
    if !sorted.has("tblW") {
        sorted.add(width("w:tblW", total));
    }
    sorted.empty("w:jc", &[("w:val", props::align_name(format.align))]);
    if format.left != 0 {
        sorted.add(width("w:tblInd", format.left));
    }
    let lines = TableLines::of(format);
    let style = format.style.and_then(|id| out.origin?.tables.get(&id.0)).copied();
    if style.is_none_or(|style| (style.borders, style.between) != (lines.borders, lines.between)) {
        let inside = Some((&format.between_rows, &format.between_columns));
        sorted.add(out.piece(|_, xml| props::borders(xml, "w:tblBorders", &format.borders, inside)));
    }
    if style.is_none_or(|style| style.padding != lines.padding) {
        let room = padding(out, "w:tblCellMar", &format.padding);
        sorted.add(room);
    }
    if !sorted.has("tblLook") {
        // The rules of a style are in the cells already.
        sorted.empty("w:tblLook", &[("w:val", NO_RULES), ("w:noHBand", "1"), ("w:noVBand", "1")]);
    }
    xml.start("w:tbl");
    sorted.write(xml, "w:tblPr");
    xml.start("w:tblGrid");
    for column in &table.grid {
        xml.empty("w:gridCol", &[("w:w", &to_twips(*column).to_string())]);
    }
    xml.end();
    for (number, row) in table.rows.iter().enumerate() {
        if row.cells.is_empty() {
            continue;
        }
        let cells: Vec<(usize, &Cell)> = table.starts(number).collect();
        let used = cells.last().map_or(0, |(at, cell)| at + cell.span.max(1) as usize);
        let mut sorted = Sorted::new(ROW);
        kept(out, &row.kept).into_iter().for_each(|element| sorted.add(element));
        for (name, count) in [("w:gridBefore", row.skip as usize), ("w:gridAfter", table.grid.len().saturating_sub(used))] {
            if count > 0 {
                sorted.empty(name, &[("w:val", &count.to_string())]);
            }
        }
        if row.whole {
            sorted.empty("w:cantSplit", &[]);
        }
        if row.height > 0 {
            let rule = if row.exact { "exact" } else { "atLeast" };
            sorted.empty("w:trHeight", &[("w:val", &to_twips(row.height).to_string()), ("w:hRule", rule)]);
        }
        if row.header {
            sorted.empty("w:tblHeader", &[]);
        }
        xml.start("w:tr");
        sorted.write(xml, "w:trPr");
        for (at, one) in cells {
            let end = (at + one.span.max(1) as usize).min(table.grid.len());
            let wide = table.grid.get(at..end).map_or(0, |columns| columns.iter().sum());
            cell(out, xml, one, wide);
        }
        xml.end();
    }
    xml.end();
}

fn cell(out: &mut Out, xml: &mut Writer, cell: &Cell, wide: Length) {
    let mut sorted = Sorted::new(CELL);
    kept(out, &cell.kept).into_iter().for_each(|element| sorted.add(element));
    sorted.add(width("w:tcW", wide));
    if cell.span > 1 {
        sorted.empty("w:gridSpan", &[("w:val", &cell.span.to_string())]);
    }
    match cell.merge {
        Merge::None => {}
        Merge::Below => sorted.empty("w:vMerge", &[("w:val", "restart")]),
        Merge::Above => sorted.empty("w:vMerge", &[]),
    }
    let lines = [("w:top", cell.top), ("w:left", cell.left), ("w:bottom", cell.bottom), ("w:right", cell.right)];
    if lines.iter().any(|(_, line)| line.is_some()) {
        sorted.add(out.piece(|_, xml| {
            xml.start("w:tcBorders");
            lines.iter().filter_map(|(name, line)| Some((name, line.as_ref()?))).for_each(|(name, line)| props::border(xml, name, line));
            xml.end();
        }));
    }
    if cell.ground != Colour::Auto {
        sorted.add(out.piece(|_, xml| props::shade(xml, cell.ground)));
    }
    if let Some(sides) = &cell.padding {
        let room = padding(out, "w:tcMar", sides);
        sorted.add(room);
    }
    let upright = match cell.upright {
        Upright::Top => "top",
        Upright::Middle => "center",
        Upright::Bottom => "bottom",
    };
    sorted.empty("w:vAlign", &[("w:val", upright)]);
    xml.start("w:tc");
    sorted.write(xml, "w:tcPr");
    body::blocks(out, xml, &cell.blocks);
    // A cell ends with a paragraph, or Word calls the file damaged.
    if !matches!(cell.blocks.last(), Some(Block::Paragraph(_))) {
        xml.empty("w:p", &[]);
    }
    xml.end();
}

