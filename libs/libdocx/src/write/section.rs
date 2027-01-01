// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! `w:sectPr`.

use super::props::{self, Sorted};
use super::Out;
use crate::kept::Mark;
use crate::value::{number_name, to_twips};
use alloc::string::ToString;
use libdocument::{NumberKind, Section, SectionStart};
use libopc::xml::Writer;

const ORDER: &[&str] = &[
    "headerReference", "footerReference", "footnotePr", "endnotePr", "type", "pgSz", "pgMar", "paperSrc", "pgBorders", "lnNumType",
    "pgNumType", "cols", "formProt", "vAlign", "noEndnote", "titlePg", "textDirection", "bidi", "rtlGutter", "docGrid", "printerSettings",
];

pub fn write(out: &mut Out, xml: &mut Writer, section: &Section) {
    let mut sorted = Sorted::new(ORDER);
    for (name, margins) in [("header", &section.headers), ("footer", &section.footers)] {
        for (kind, story) in [("default", margins.usual), ("first", margins.first), ("even", margins.even)] {
            if let Some(id) = story.and_then(|story| out.margin(name, story)) {
                let element = if name == "header" { "w:headerReference" } else { "w:footerReference" };
                sorted.empty(element, &[("w:type", kind), ("r:id", &id)]);
            }
        }
    }
    let start = match section.start {
        SectionStart::NewPage => "nextPage",
        SectionStart::Continuous => "continuous",
        SectionStart::EvenPage => "evenPage",
        SectionStart::OddPage => "oddPage",
        SectionStart::NewColumn => "nextColumn",
    };
    sorted.empty("w:type", &[("w:val", start)]);
    let page = &section.page;
    let twips = |length| to_twips(length).to_string();
    let (width, height) = (twips(page.width), twips(page.height));
    let mut size = alloc::vec![("w:w", &*width), ("w:h", &*height)];
    if page.width > page.height {
        size.push(("w:orient", "landscape"));
    }
    sorted.empty("w:pgSz", &size);
    let margins = [
        ("w:top", page.top), ("w:right", page.right), ("w:bottom", page.bottom), ("w:left", page.left), ("w:header", page.header),
        ("w:footer", page.footer), ("w:gutter", page.gutter),
    ];
    let margins = margins.map(|(name, length)| (name, twips(length)));
    sorted.empty("w:pgMar", &margins.each_ref().map(|(name, length)| (*name, &**length)));
    if !page.borders.is_none() {
        sorted.add(out.piece(|_, xml| props::borders(xml, "w:pgBorders", &page.borders, None)));
    }
    if section.number.is_some() || section.number_kind != NumberKind::Decimal {
        let number = section.number.map(|n| n.to_string());
        let mut attrs = alloc::vec![("w:fmt", number_name(section.number_kind))];
        attrs.extend(number.as_deref().map(|n| ("w:start", n)));
        sorted.empty("w:pgNumType", &attrs);
    }
    let (count, gap) = (section.columns.count.max(1).to_string(), twips(section.columns.gap));
    let line = if section.columns.line { "1" } else { "0" };
    sorted.empty("w:cols", &[("w:num", &count), ("w:sep", line), ("w:space", &gap)]);
    if section.first_differs {
        sorted.empty("w:titlePg", &[]);
    }
    if let Some(Mark::Xml(_, raw)) = section.kept.as_ref().and_then(|kept| Mark::of(kept)) {
        let part = out.part.clone();
        out.raw(&raw, &part).into_iter().for_each(|element| sorted.add(element));
    }
    sorted.write(xml, "w:sectPr");
}
