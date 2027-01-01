// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Sections: paper, margins, columns, headers and footers.

use super::{letters, State};
use crate::kept::{Mark, Place, Raw};
use crate::value::{self, attr_number, attr_twips, on};
use crate::Error;
use libdocument::length::TWIP;
use libdocument::{Columns, Loss, Section, SectionStart};
use libopc::xml::Reader;

const LEAST_PAPER: i64 = 144 * TWIP;

/// Reads the `w:sectPr` that was just started.
pub fn read(reader: &mut Reader, state: &mut State) -> Result<Section, Error> {
    let mut section = Section::default();
    let mut kept = Raw::default();
    // Word takes Letter without a word of the file.
    (section.page.width, section.page.height) = (12240 * TWIP, 15840 * TWIP);
    reader.children(|reader, tag| {
        let page = &mut section.page;
        match tag.key() {
            ("w", "headerReference" | "footerReference") => {
                let target = tag.attr("r", "id").and_then(|id| state.links.get(id)).map(|link| link.target.clone());
                let place = if tag.key().1 == "headerReference" { &mut section.headers } else { &mut section.footers };
                let place = match tag.attr("w", "type") {
                    Some("first") => &mut place.first,
                    Some("even") => &mut place.even,
                    _ => &mut place.usual,
                };
                *place = target.and_then(|target| state.margins.get(&target)).copied();
            }
            ("w", "pgSz") => {
                page.width = attr_twips(&tag, "w").unwrap_or(page.width).max(LEAST_PAPER);
                page.height = attr_twips(&tag, "h").unwrap_or(page.height).max(LEAST_PAPER);
            }
            ("w", "pgMar") => {
                let side = |name, usual: i64| attr_twips(&tag, name).unwrap_or(usual);
                // Below zero: the text does not give way to a tall header.
                (page.top, page.bottom) = (side("top", page.top).abs(), side("bottom", page.bottom).abs());
                (page.left, page.right) = (side("left", page.left), side("right", page.right));
                (page.header, page.footer) = (side("header", page.header), side("footer", page.footer));
                page.gutter = side("gutter", 0);
            }
            ("w", "type") => {
                section.start = match tag.attr("w", "val") {
                    Some("continuous") => SectionStart::Continuous,
                    Some("evenPage") => SectionStart::EvenPage,
                    Some("oddPage") => SectionStart::OddPage,
                    Some("nextColumn") => SectionStart::NewColumn,
                    _ => SectionStart::NewPage,
                }
            }
            ("w", "cols") => {
                section.columns = Columns {
                    count: attr_number(&tag, "num").unwrap_or(1).clamp(1, 45) as u8,
                    gap: attr_twips(&tag, "space").unwrap_or(720 * TWIP).max(0),
                    line: tag.attr("w", "sep").is_some_and(|v| value::is_on(Some(v))),
                };
                if tag.attr("w", "equalWidth").is_some_and(|v| !value::is_on(Some(v))) && section.columns.count > 1 {
                    state.lose_named("Columns of different width");
                }
            }
            ("w", "titlePg") => section.first_differs = on(&tag),
            ("w", "pgNumType") => {
                section.number = attr_number(&tag, "start").map(|n| n.clamp(0, i32::MAX as i64) as i32);
                section.number_kind = value::number_kind(tag.attr("w", "fmt").unwrap_or("decimal"));
                if tag.attr("w", "chapStyle").is_some() {
                    state.lose_named("Chapters in page numbers");
                }
            }
            ("w", "pgBorders") => page.borders = letters::around(letters::borders(reader, state)?),
            ("w", "sectPrChange") => state.lose(Loss::TrackedChanges),
            ("w", _) => kept.add(Raw::capture(reader, &state.links)?),
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    section.kept = (!kept.is_empty()).then(|| Mark::Xml(Place::Properties, kept).keep(""));
    Ok(section)
}

