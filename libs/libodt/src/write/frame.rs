// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures.

use super::props::{element, Attrs};
use super::{mark, Out};
use crate::kept::Mark;
use crate::read::signature;
use crate::value::to_length;
use alloc::{format, string::String};
use libdocument::length::part;
use libdocument::{Float, From, Picture, Spot, Wrap};
use libopc::xml::Writer;

pub fn picture(out: &mut Out, xml: &mut Writer, picture: &Picture) {
    if let (Some(Mark::Picture(old, raw)), true) = (picture.kept.as_deref().and_then(mark), out.origin.is_some()) {
        if old == signature(picture) {
            out.raw(xml, &raw);
            return;
        }
    }
    let Some(name) = out.media(picture.media) else { return };
    let mut attrs = Attrs::new();
    if picture.crop != [0; 4] {
        if let Some([width, height]) = crate::image::size(&out.doc.media[picture.media].data) {
            let [left, top, right, bottom] = picture.crop.map(i64::from);
            let cut = |share: i64, of: i64| to_length(part(of, share, 1000));
            let clip = [cut(top, height), cut(right, width), cut(bottom, height), cut(left, width)].join(", ");
            attrs.push(("fo:clip", format!("rect({clip})")));
        }
    }
    let mut place = None;
    match &picture.float {
        Some(float) => place = Some(floating(&mut attrs, float)),
        None => attrs.extend([("style:vertical-pos", String::from("top")), ("style:vertical-rel", "baseline".into())]),
    }
    let content = out.piece(|_, xml| element(xml, "style:graphic-properties", &attrs));
    let style = out.automatic("graphic", "G", "", &content);
    out.frames += 1;
    xml.start("draw:frame");
    xml.attr("draw:style-name", &style);
    xml.attr("draw:name", &format!("anyPicture{}", out.frames));
    xml.attr("text:anchor-type", if picture.float.is_some() { "paragraph" } else { "as-char" });
    if let Some([x, y]) = place {
        xml.attr("svg:x", &to_length(x));
        xml.attr("svg:y", &to_length(y));
    }
    xml.attr("svg:width", &to_length(picture.width));
    xml.attr("svg:height", &to_length(picture.height));
    let link = [("xlink:href", &*name), ("xlink:type", "simple"), ("xlink:show", "embed"), ("xlink:actuate", "onLoad")];
    xml.empty("draw:image", &link);
    if !picture.about.is_empty() {
        xml.start("svg:desc");
        xml.text(&picture.about);
        xml.end();
    }
    xml.end();
}

/// Where a picture stands that text goes around. Gives its distances.
fn floating(attrs: &mut Attrs, float: &Float) -> [i64; 2] {
    let (wrap, through) = match float.wrap {
        Wrap::Around => ("parallel", None),
        Wrap::Between => ("none", None),
        Wrap::InFront => ("run-through", Some("foreground")),
        Wrap::Behind => ("run-through", Some("background")),
    };
    attrs.push(("style:wrap", wrap.into()));
    attrs.extend(through.map(|word| ("style:run-through", word.into())));
    let relation = |from: From| match from {
        From::Page => "page",
        From::Margin => "page-content",
        From::Text => "paragraph",
    };
    attrs.push(("style:horizontal-rel", relation(float.across.0).into()));
    attrs.push(("style:vertical-rel", relation(float.down.0).into()));
    let words = |spot: Spot, words: [&'static str; 4]| match spot {
        Spot::At(at) => (words[0], at),
        Spot::Start => (words[1], 0),
        Spot::Centre => (words[2], 0),
        Spot::End => (words[3], 0),
    };
    let (across, x) = words(float.across.1, ["from-left", "left", "center", "right"]);
    let (down, y) = words(float.down.1, ["from-top", "top", "middle", "bottom"]);
    attrs.push(("style:horizontal-pos", across.into()));
    attrs.push(("style:vertical-pos", down.into()));
    for (name, gap) in ["fo:margin-left", "fo:margin-top", "fo:margin-right", "fo:margin-bottom"].into_iter().zip(float.gaps) {
        attrs.push((name, to_length(gap)));
    }
    [x, y]
}
