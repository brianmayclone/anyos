// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The styles of a new document. Their keys are the ones that DOCX files use, so
//! that other programs know them.

use alloc::rc::Rc;
use alloc::string::String;

use crate::format::{Align, Colour, Letters, LineHeight, Para};
use crate::length::points;
use crate::style::{Style, StyleId, StyleKind, Styles};

pub fn styles() -> Styles {
    let mut all = Styles {
        letters: Letters { font: Some(Rc::from("Inter")), size: Some(22), ..Default::default() },
        ..Default::default()
    };
    let text = Para { after: Some(points(8)), line: Some(LineHeight::Factor(276)), ..Default::default() };
    let usual = add(&mut all, "Normal", "Normal", None, Letters::default(), text);
    all.usual = Some(usual);
    let head = |size| Letters { size: Some(size), bold: Some(true), ..Default::default() };
    let gaps = |before, after| Para {
        before: Some(points(before)),
        after: Some(points(after)),
        line: Some(LineHeight::Factor(240)),
        keep_next: Some(true),
        keep_lines: Some(true),
        ..Default::default()
    };
    let title = Para { keep_lines: Some(false), ..gaps(0, 6) };
    add(&mut all, "Title", "Title", Some(usual), head(56), title);
    let grey = Letters { size: Some(28), colour: Some(Colour::Rgb(0x6B7280)), ..Default::default() };
    add(&mut all, "Subtitle", "Subtitle", Some(usual), grey, gaps(0, 14));
    for (level, size, before) in [(0u8, 36, 20), (1, 28, 16), (2, 24, 12)] {
        let number = level + 1;
        let para = Para { outline: Some(level), ..gaps(before, 6) };
        let (key, name) = (alloc::format!("Heading{number}"), alloc::format!("heading {number}"));
        add(&mut all, &key, &name, Some(usual), head(size), para);
    }
    let quote = Para { left: Some(points(24)), right: Some(points(24)), ..Default::default() };
    add(&mut all, "Quote", "Quote", Some(usual), Letters { italic: Some(true), ..Default::default() }, quote);
    let small = Letters { size: Some(18), colour: Some(Colour::Rgb(0x6B7280)), ..Default::default() };
    add(&mut all, "Caption", "caption", Some(usual), small.clone(), Para { align: Some(Align::Left), ..Default::default() });
    let tight = Para { after: Some(0), line: Some(LineHeight::Factor(240)), ..Default::default() };
    add(&mut all, "Header", "header", Some(usual), small.clone(), tight.clone());
    add(&mut all, "Footer", "footer", Some(usual), small, tight);
    all
}

fn add(all: &mut Styles, key: &str, name: &str, parent: Option<StyleId>, letters: Letters, para: Para) -> StyleId {
    let body = !matches!(key, "Header" | "Footer" | "Normal" | "Quote");
    all.add(Style {
        key: String::from(key),
        name: String::from(name),
        kind: StyleKind::Paragraph,
        parent,
        next: parent.filter(|_| body),
        letters,
        para,
        shown: true,
    })
}
