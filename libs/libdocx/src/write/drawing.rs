// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures and embedded tables.

use super::Out;
use crate::kept::Mark;
use crate::read::signature;
use alloc::{format, string::String, string::ToString};
use libdocument::length::{part, POINT};
use libdocument::{Embedded, From, Picture, Spot, Wrap};
use libopc::xml::Writer;

const PICTURE: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

pub fn picture(out: &mut Out, xml: &mut Writer, picture: &Picture, format: &str) {
    let known = match picture.kept.as_ref().and_then(|kept| Mark::of(kept)) {
        // Only the file that it came from has what it refers to.
        Some(Mark::Picture(read, raw)) if out.origin.is_some() && read == signature(picture) => Some(raw),
        _ => None,
    };
    let element = match known {
        Some(raw) => {
            let part = out.part.clone();
            out.raw(&raw, &part).concat()
        }
        None => match drawn(out, picture) {
            Some(element) => element,
            None => return,
        },
    };
    xml.start("w:r");
    xml.raw(format);
    xml.raw(&element);
    xml.end();
}

fn drawn(out: &mut Out, picture: &Picture) -> Option<String> {
    let link = out.media(picture.media)?;
    out.drawings += 1;
    let number = out.drawings.to_string();
    let name = format!("Picture {number}");
    let (cx, cy) = (picture.width.max(1).to_string(), picture.height.max(1).to_string());
    Some(out.piece(|_, xml| {
        xml.start("w:drawing");
        match &picture.float {
            None => {
                xml.start("wp:inline");
                ["distT", "distB", "distL", "distR"].iter().for_each(|side| xml.attr(side, "0"));
                xml.empty("wp:extent", &[("cx", &cx), ("cy", &cy)]);
            }
            Some(float) => {
                xml.start("wp:anchor");
                let [left, top, right, bottom] = float.gaps.map(|gap| gap.max(0).to_string());
                let behind = if float.wrap == Wrap::Behind { "1" } else { "0" };
                for (name, value) in [
                    ("distT", &*top), ("distB", &bottom), ("distL", &left), ("distR", &right), ("simplePos", "0"), ("relativeHeight", &number),
                    ("behindDoc", behind), ("locked", "0"), ("layoutInCell", "1"), ("allowOverlap", "1"),
                ] {
                    xml.attr(name, value);
                }
                xml.empty("wp:simplePos", &[("x", "0"), ("y", "0")]);
                position(xml, true, float.across);
                position(xml, false, float.down);
                xml.empty("wp:extent", &[("cx", &cx), ("cy", &cy)]);
                match float.wrap {
                    Wrap::Around => xml.empty("wp:wrapSquare", &[("wrapText", "bothSides")]),
                    Wrap::Between => xml.empty("wp:wrapTopAndBottom", &[]),
                    Wrap::InFront | Wrap::Behind => xml.empty("wp:wrapNone", &[]),
                }
            }
        }
        xml.empty("wp:docPr", &[("id", &number), ("name", &name), ("descr", &picture.about)]);
        xml.start("a:graphic");
        xml.attr("xmlns:a", DRAWING);
        xml.start("a:graphicData");
        xml.attr("uri", PICTURE);
        xml.start("pic:pic");
        xml.attr("xmlns:pic", PICTURE);
        xml.start("pic:nvPicPr");
        xml.empty("pic:cNvPr", &[("id", &number), ("name", &name)]);
        xml.empty("pic:cNvPicPr", &[]);
        xml.end();
        xml.start("pic:blipFill");
        xml.empty("a:blip", &[("r:embed", &link)]);
        if picture.crop != [0; 4] {
            let [l, t, r, b] = picture.crop.map(|side| (i64::from(side) * 100).to_string());
            xml.empty("a:srcRect", &[("l", &l), ("t", &t), ("r", &r), ("b", &b)]);
        }
        xml.start("a:stretch");
        xml.empty("a:fillRect", &[]);
        xml.end();
        xml.end();
        xml.start("pic:spPr");
        xml.start("a:xfrm");
        xml.empty("a:off", &[("x", "0"), ("y", "0")]);
        xml.empty("a:ext", &[("cx", &cx), ("cy", &cy)]);
        xml.end();
        xml.start("a:prstGeom");
        xml.attr("prst", "rect");
        xml.empty("a:avLst", &[]);
        // The writer closes what is still open.
    }))
}

fn position(xml: &mut Writer, across: bool, (from, spot): (From, Spot)) {
    let from = match (from, across) {
        (From::Page, _) => "page",
        (From::Margin, _) => "margin",
        (From::Text, true) => "column",
        (From::Text, false) => "paragraph",
    };
    xml.start(if across { "wp:positionH" } else { "wp:positionV" });
    xml.attr("relativeFrom", from);
    let name = match (spot, across) {
        (Spot::At(offset), _) => {
            xml.start("wp:posOffset");
            xml.text(&offset.to_string());
            xml.end();
            xml.end();
            return;
        }
        (Spot::Start, true) => "left",
        (Spot::End, true) => "right",
        (Spot::Start, false) => "top",
        (Spot::End, false) => "bottom",
        (Spot::Centre, _) => "center",
    };
    xml.start("wp:align");
    xml.text(name);
    xml.end();
    xml.end();
}

/// A spreadsheet with its picture, as Word writes it.
pub fn embedded(out: &mut Out, xml: &mut Writer, embedded: &Embedded, format: &str) {
    let Some(image) = out.media(embedded.picture.media).filter(|_| embedded.kind == "xlsx" && !embedded.data.is_empty()) else {
        // Its picture is all that can be kept.
        return picture(out, xml, &embedded.picture, format);
    };
    let sheet = out.embed(&embedded.data);
    out.drawings += 1;
    let shape = format!("_x0000_i{}", 1024 + out.drawings);
    let points = |length| part(length, 1, POINT).max(1);
    let style = format!("width:{}pt;height:{}pt", points(embedded.picture.width), points(embedded.picture.height));
    xml.start("w:r");
    xml.raw(format);
    xml.start("w:object");
    xml.start("v:shape");
    xml.attr("xmlns:v", "urn:schemas-microsoft-com:vml");
    xml.attr("id", &shape);
    xml.attr("style", &style);
    xml.start("v:imagedata");
    xml.attr("r:id", &image);
    xml.end();
    xml.end();
    xml.start("o:OLEObject");
    xml.attr("xmlns:o", "urn:schemas-microsoft-com:office:office");
    for (name, value) in [
        ("Type", "Embed"), ("ProgID", "Excel.Sheet.12"), ("ShapeID", &*shape), ("DrawAspect", "Content"),
        ("ObjectID", &format!("_{}", 1_600_000_000 + out.drawings)), ("r:id", &sheet),
    ] {
        xml.attr(name, value);
    }
    xml.end();
    xml.end();
    xml.end();
}
