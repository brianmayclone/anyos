// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! `settings.xml` and the properties of the file.

use super::{Out, MAIN, TYPE};
use crate::kept::capture;
use crate::value::to_twips;
use crate::{Error, NAMES};
use alloc::{format, string::String, string::ToString, vec::Vec};
use libopc::xml::{decode, Reader, Writer};

const PART: &str = "word/settings.xml";
/// What stands before `w:defaultTabStop`, and between it and `w:evenAndOddHeaders`
const BEFORE_TAB: &[&str] = &[
    "writeProtection", "view", "zoom", "removePersonalInformation", "removeDateAndTime", "doNotDisplayPageBoundaries",
    "displayBackgroundShape", "printPostScriptOverText", "printFractionalCharacterWidth", "printFormsData", "embedTrueTypeFonts",
    "embedSystemFonts", "saveSubsetFonts", "saveFormsData", "mirrorMargins", "alignBordersAndEdges", "bordersDoNotSurroundHeader",
    "bordersDoNotSurroundFooter", "gutterAtTop", "hideSpellingErrors", "hideGrammaticalErrors", "activeWritingStyle", "proofState",
    "formsDesign", "attachedTemplate", "linkStyles", "stylePaneFormatFilter", "stylePaneSortMethod", "documentType", "mailMerge",
    "revisionView", "trackRevisions", "doNotTrackMoves", "doNotTrackFormatting", "documentProtection", "autoFormatOverride",
    "styleLockTheme", "styleLockQFSet",
];
const BEFORE_EVEN: &[&str] = &[
    "autoHyphenation", "consecutiveHyphenLimit", "hyphenationZone", "doNotHyphenateCaps", "showEnvelope", "summaryLength",
    "clickAndTypeStyle", "defaultTableStyle",
];
/// Word would otherwise lay the text out as Word 2007 did.
const COMPATIBLE: &str = "<w:compatSetting w:name=\"compatibilityMode\" \
    w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/>";

pub fn write(out: &mut Out) -> Result<(), Error> {
    let old = match out.origin {
        Some(origin) => origin.package.related(&origin.main, "settings")?.filter(|part| origin.package.has(part)),
        None => None,
    };
    if let (Some(part), Some(origin)) = (old, out.origin) {
        out.package.keep(&origin.package, &part)?;
        out.link("settings", &part, false);
        if origin.even_differs != out.doc.even_differs || origin.tab != out.doc.tab {
            let bytes = origin.package.read(&part)?;
            let text = decode(&bytes)?;
            let bytes = changed(out, &text)?;
            out.package.replace(&part, bytes);
        }
        return Ok(());
    }
    let mut xml = Writer::new();
    xml.start("w:settings");
    xml.attr("xmlns:w", MAIN);
    if let libdocument::Colour::Rgb(_) = out.doc.ground {
        xml.empty("w:displayBackgroundShape", &[]);
    }
    tab(&mut xml, out);
    even(&mut xml, out);
    xml.start("w:compat");
    if !out.doc.gaps_collapse {
        xml.empty("w:doNotUseHTMLParagraphAutoSpacing", &[]);
    }
    xml.raw(COMPATIBLE);
    xml.end();
    out.package.add(PART, &format!("{TYPE}settings+xml"), xml.finish());
    out.link("settings", PART, false);
    Ok(())
}

fn tab(xml: &mut Writer, out: &Out) {
    if out.doc.tab > 0 {
        xml.empty("w:defaultTabStop", &[("w:val", &to_twips(out.doc.tab).to_string())]);
    }
}

fn even(xml: &mut Writer, out: &Out) {
    if out.doc.even_differs {
        xml.empty("w:evenAndOddHeaders", &[]);
    }
}

/// The old settings with the two that the document knows.
fn changed(out: &Out, text: &str) -> Result<Vec<u8>, Error> {
    let mut reader = Reader::new(text, NAMES);
    reader.root()?;
    let mut parts: [Vec<String>; 3] = Default::default();
    reader.children(|reader, tag| {
        let place = match tag.key().1 {
            "defaultTabStop" | "evenAndOddHeaders" => return Ok(()),
            name if BEFORE_TAB.contains(&name) => 0,
            name if BEFORE_EVEN.contains(&name) => 1,
            _ => 2,
        };
        parts[place].push(capture(reader)?);
        Ok::<(), Error>(())
    })?;
    let mut xml = Writer::new();
    xml.start("w:settings");
    xml.attr("xmlns:w", MAIN);
    parts[0].iter().for_each(|part| xml.raw(part));
    tab(&mut xml, out);
    parts[1].iter().for_each(|part| xml.raw(part));
    even(&mut xml, out);
    parts[2].iter().for_each(|part| xml.raw(part));
    Ok(xml.finish())
}

/// A date as in 2026-12-31T18:35:00Z. Word refuses a file with another form.
pub fn is_date(text: &str) -> bool {
    let shape = text.bytes().map(|b| if b.is_ascii_digit() { b'0' } else { b });
    let (date, time) = (b"0000-00-00", b"0000-00-00T00:00:00");
    match text.len() {
        10 => shape.eq(date.iter().copied()),
        19 => shape.eq(time.iter().copied()),
        20 => text.ends_with('Z') && shape.take(19).eq(time.iter().copied()),
        _ => false,
    }
}

/// `docProps/core.xml`
pub fn about(out: &mut Out) {
    let about = &out.doc.about;
    let mut xml = Writer::new();
    xml.start("cp:coreProperties");
    for (name, uri) in [
        ("xmlns:cp", "http://schemas.openxmlformats.org/package/2006/metadata/core-properties"),
        ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
        ("xmlns:dcterms", "http://purl.org/dc/terms/"),
        ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
    ] {
        xml.attr(name, uri);
    }
    for (name, value) in [
        ("dc:title", &about.title), ("dc:subject", &about.subject), ("dc:creator", &about.author), ("cp:keywords", &about.keywords),
        ("dc:description", &about.comment),
    ] {
        if !value.is_empty() {
            xml.start(name);
            xml.text(value);
            xml.end();
        }
    }
    for (name, value) in [("dcterms:created", &about.created), ("dcterms:modified", &about.changed)] {
        if is_date(value) {
            xml.start(name);
            xml.attr("xsi:type", "dcterms:W3CDTF");
            xml.text(value);
            xml.end();
        }
    }
    if let Some(origin) = out.origin {
        origin.about.elements(|_| String::new()).iter().for_each(|element| xml.raw(element));
    }
    let part = "docProps/core.xml";
    out.package.add(part, "application/vnd.openxmlformats-package.core-properties+xml", xml.finish());
    out.package.relate("", "core-properties", part);
}
