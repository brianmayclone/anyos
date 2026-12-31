// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! `styles.xml` and `numbering.xml`.

use super::{props, Out, MAIN};
use crate::value::{number_name, to_twips};
use alloc::{format, string::String, string::ToString, vec::Vec};
use libdocument::{list::After, Letters, Level, NumberKind, Para, Style, StyleId, StyleKind};
use libopc::xml::Writer;

pub fn styles(out: &Out) -> Vec<u8> {
    let mut xml = Writer::new();
    xml.start("w:styles");
    xml.attr("xmlns:w", MAIN);
    let all = &out.doc.styles;
    match out.origin.and_then(|o| o.defaults.as_ref()).filter(|known| known.value.0 == all.letters && known.value.1 == all.para) {
        Some(known) => xml.raw(&known.xml),
        None => defaults(&mut xml, &all.letters, &all.para),
    }
    if let Some(origin) = out.origin {
        xml.raw(&origin.latent);
    }
    for (number, style) in all.list.iter().enumerate() {
        // Rules of a table style are not in the document, so its text stays in any case.
        let known = out.origin.and_then(|o| o.style(style)).filter(|k| k.value == *style || style.kind == StyleKind::Table);
        match known {
            Some(known) => xml.raw(&known.xml),
            None => one(&mut xml, out, StyleId(number as u32), style),
        }
    }
    xml.finish()
}

fn defaults(xml: &mut Writer, letters: &Letters, para: &Para) {
    xml.start("w:docDefaults");
    xml.start("w:rPrDefault");
    props::letters(xml, letters, None);
    xml.end();
    xml.start("w:pPrDefault");
    if !para.is_empty() {
        xml.start("w:pPr");
        props::para_inner(xml, para, None, &[]);
        xml.end();
    }
    xml.end();
    xml.end();
}

fn one(xml: &mut Writer, out: &Out, id: StyleId, style: &Style) {
    let kind = match style.kind {
        StyleKind::Paragraph => "paragraph",
        StyleKind::Letters => "character",
        StyleKind::Table => "table",
        StyleKind::List => "numbering",
    };
    xml.start("w:style");
    xml.attr("w:type", kind);
    if out.doc.styles.usual == Some(id) {
        xml.attr("w:default", "1");
    }
    let key = out.style_key(Some(id)).unwrap_or("");
    xml.attr("w:styleId", key);
    let val = |xml: &mut Writer, name: &str, value: &str| xml.empty(name, &[("w:val", value)]);
    val(xml, "w:name", if style.name.is_empty() { key } else { &style.name });
    let same_kind = |id: &StyleId| out.doc.styles.get(*id).is_some_and(|s| s.kind == style.kind);
    if let Some(parent) = out.style_key(style.parent.filter(same_kind)) {
        val(xml, "w:basedOn", parent);
    }
    if let Some(next) = out.style_key(style.next.filter(same_kind)) {
        val(xml, "w:next", next);
    }
    if style.shown {
        xml.empty("w:qFormat", &[]);
    }
    if !style.para.is_empty() && style.kind != StyleKind::Letters {
        xml.start("w:pPr");
        props::para_inner(xml, &style.para, None, &out.lists);
        xml.end();
    }
    props::letters(xml, &style.letters, None);
    xml.end();
}

/// What the ids of the lists in the new file are.
pub fn list_ids(out: &Out) -> Vec<i64> {
    let known = |n: usize| out.origin.and_then(|o| o.lists.get(n)).map(|(_, id)| *id);
    let mut next = out.origin.and_then(|o| o.lists.iter().map(|(_, id)| *id).max()).unwrap_or(0).max(0) + 1;
    (0..out.doc.lists.lists.len())
        .map(|n| {
            known(n).unwrap_or_else(|| {
                next += 1;
                next - 1
            })
        })
        .collect()
}

/// None if the document has no lists.
pub fn numbering(out: &mut Out, part: &str) -> Option<Vec<u8>> {
    let lists = &out.doc.lists;
    if lists.shapes.is_empty() {
        return None;
    }
    let mut xml = Writer::new();
    xml.start("w:numbering");
    xml.attr("xmlns:w", MAIN);
    if let Some(origin) = out.origin {
        let bullets = out.raw(&origin.bullets, part);
        bullets.iter().for_each(|bullet| xml.raw(bullet));
    }
    let known = |n: usize| out.origin.and_then(|o| o.shapes.get(n));
    let mut next = out.origin.and_then(|o| o.shapes.iter().map(|(_, id)| *id).max()).unwrap_or(-1).max(-1) + 1;
    let mut ids = Vec::new();
    for (number, shape) in lists.shapes.iter().enumerate() {
        let (same, id) = known(number).map_or((false, -1), |(known, id)| (known.value == *shape, *id));
        if id >= 0 && same {
            xml.raw(&known(number)?.0.xml);
        } else if id >= 0 || !same {
            let id = if id >= 0 { id } else { next };
            next = next.max(id + 1);
            xml.start("w:abstractNum");
            xml.attr("w:abstractNumId", &id.to_string());
            xml.empty("w:multiLevelType", &[("w:val", "multilevel")]);
            shape.levels.iter().take(9).enumerate().for_each(|(depth, one)| level(&mut xml, depth, one));
            xml.end();
            ids.push(id);
            continue;
        }
        // Below zero: the levels are in the list itself.
        ids.push(id);
    }
    for (number, list) in lists.lists.iter().enumerate() {
        let shape = ids.get(list.shape).copied().unwrap_or(-1);
        let origin = out.origin.and_then(|o| o.lists.get(number));
        let has_shape = |known: &crate::origin::Known<_>| known.value == *list && known_shape_holds(out, list.shape, shape);
        if let Some((known, _)) = origin.filter(|(known, _)| has_shape(known)) {
            xml.raw(&known.xml);
            continue;
        }
        xml.start("w:num");
        xml.attr("w:numId", &out.lists[number].to_string());
        xml.empty("w:abstractNumId", &[("w:val", &shape.max(0).to_string())]);
        for (depth, start) in list.starts.iter().enumerate() {
            if let Some(start) = start {
                xml.start("w:lvlOverride");
                xml.attr("w:ilvl", &depth.to_string());
                xml.empty("w:startOverride", &[("w:val", &start.to_string())]);
                xml.end();
            }
        }
        xml.end();
    }
    Some(xml.finish())
}

/// Whether the text of a list from the file still says the truth about its shape.
fn known_shape_holds(out: &Out, shape: usize, written: i64) -> bool {
    let known = out.origin.and_then(|o| o.shapes.get(shape)).map(|(_, id)| *id);
    known == Some(written)
}

fn level(xml: &mut Writer, depth: usize, level: &Level) {
    let val = |xml: &mut Writer, name: &str, value: &str| xml.empty(name, &[("w:val", value)]);
    xml.start("w:lvl");
    xml.attr("w:ilvl", &depth.to_string());
    val(xml, "w:start", &level.start.max(0).to_string());
    val(xml, "w:numFmt", number_name(level.kind));
    if level.legal {
        xml.empty("w:isLgl", &[]);
    }
    match level.after {
        After::Tab => {}
        After::Space => val(xml, "w:suff", "space"),
        After::Nothing => val(xml, "w:suff", "nothing"),
    }
    let text = if level.kind == NumberKind::None { "" } else { &level.text };
    val(xml, "w:lvlText", text);
    val(xml, "w:lvlJc", props::align_name(level.align));
    xml.start("w:pPr");
    let first = if level.first < 0 { ("w:hanging", -level.first) } else { ("w:firstLine", level.first) };
    xml.empty("w:ind", &[("w:left", &to_twips(level.left).to_string()), (first.0, &to_twips(first.1).to_string())]);
    xml.end();
    props::letters(xml, &level.letters, None);
    xml.end();
}

/// Names of the styles in the file. They are unique and never empty.
pub fn keys(out: &Out) -> Vec<String> {
    let mut used = alloc::collections::BTreeSet::new();
    let key = |(number, style): (usize, &Style)| {
        let wanted: String = style.key.chars().filter(|c| !c.is_control()).collect();
        let wanted = if wanted.is_empty() { format!("Style{number}") } else { wanted };
        let free = (0..).map(|n| if n == 0 { wanted.clone() } else { format!("{wanted}-{n}") }).find(|key| !used.contains(key));
        let free = free.unwrap_or_default();
        used.insert(free.clone());
        free
    };
    out.doc.styles.list.iter().enumerate().map(key).collect()
}
