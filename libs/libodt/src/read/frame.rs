// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures and other things with a frame.

use super::State;
use crate::kept::{inside, Mark};
use crate::value::{length, percent};
use crate::{Error, NAMES};
use alloc::{format, rc::Rc, string::String};
use libdocument::length::{part, LARGEST};
use libdocument::{Float, From, Loss, Object, Picture, Spot, Wrap};
use libopc::xml::{Reader, Tag};

/// Kind of a picture by its first bytes, or else by its name.
pub fn kind(name: &str, data: &[u8]) -> String {
    const SIGNS: &[(&[u8], &str)] = &[
        (b"\x89PNG", "png"), (b"\xFF\xD8\xFF", "jpeg"), (b"GIF8", "gif"), (b"BM", "bmp"), (b"II*\0", "tiff"), (b"MM\0*", "tiff"),
        (b"\xD7\xCD\xC6\x9A", "wmf"), (b"\x01\0\0\0", "emf"),
    ];
    let known = SIGNS.iter().find(|(sign, _)| data.starts_with(sign)).map(|(_, kind)| *kind);
    let end = || name.rsplit_once('.').map_or("", |(_, end)| end).to_ascii_lowercase();
    known.map_or_else(end, String::from)
}

/// What the user can change on a picture. If it is the same, the old XML is good.
pub fn signature(picture: &Picture) -> String {
    let Picture { media, width, height, crop, float, about, .. } = picture;
    format!("{:?}", (media, width, height, crop, float, about))
}

/// What a `draw:frame` has in it
#[derive(Default)]
struct Inside {
    images: alloc::vec::Vec<String>,
    /// Name of an object, and whether it is one of another program
    object: Option<(String, bool)>,
    text_box: bool,
    other: bool,
    about: String,
    title: String,
}

fn look(xml: &str) -> Result<Inside, Error> {
    let mut found = Inside::default();
    let mut reader = Reader::new(xml, NAMES);
    reader.root()?;
    reader.children(|reader, tag| {
        let address = tag.attr("xlink", "href").and_then(inside).map(String::from);
        match tag.key() {
            ("draw", "image") => found.images.push(address.unwrap_or_default()),
            ("draw", "object") => found.object = Some((address.unwrap_or_default(), false)),
            ("draw", "object-ole") => found.object = Some((address.unwrap_or_default(), true)),
            ("draw", "text-box") => found.text_box = true,
            ("svg", "desc") => found.about = reader.text()?,
            ("svg", "title") => found.title = reader.text()?,
            _ => found.other = true,
        }
        Ok::<(), Error>(())
    })?;
    Ok(found)
}

/// Reads the `draw:…` element that was just started.
pub fn read(reader: &mut Reader, tag: &Tag, state: &mut State) -> Result<Object, Error> {
    let xml = reader.capture()?;
    let label = match tag.key().1 {
        "frame" => {
            let inside = look(&xml)?;
            match &inside.object {
                Some((_, true)) => "Embedded object",
                Some((name, _)) => {
                    let kind = state.package.content_type(&format!("{}/", name.trim_end_matches('/'))).unwrap_or("");
                    match kind.rsplit('.').next() {
                        Some("formula") => "Formula",
                        Some("chart") => "Chart",
                        Some("spreadsheet") => "Embedded table",
                        _ => "Embedded object",
                    }
                }
                None if inside.text_box => "Text box",
                None if inside.other && inside.images.is_empty() => "Shape",
                None => match picture(tag, &inside, &xml, state)? {
                    Some(picture) => return Ok(Object::Picture(Rc::new(picture))),
                    None => "Picture",
                },
            }
        }
        "a" => "Picture with a link",
        "control" => {
            state.lose(Loss::Forms);
            "Form"
        }
        _ => "Shape",
    };
    Ok(Object::Kept(Mark::Xml(xml).keep(label)))
}

fn picture(tag: &Tag, inside: &Inside, xml: &str, state: &mut State) -> Result<Option<Picture>, Error> {
    // One picture may be there in several forms. One with dots can be shown.
    let mut chosen = None;
    for name in &inside.images {
        let Some(number) = state.media(name)? else { continue };
        if chosen.is_none() || matches!(&*state.doc.media[number].kind, "png" | "jpeg") {
            chosen = Some(number);
        }
    }
    let Some(media) = chosen else { return Ok(None) };
    let style = state.named("graphic", tag.attr("draw", "style-name"));
    let get = |space: &str, name: &str| {
        // Common styles for frames are not read, only what this one sets.
        style.others.get(space, name)
    };
    let size = |name: &str| tag.attr("svg", name).and_then(length).unwrap_or(0).clamp(0, LARGEST);
    let crop = get("fo", "clip").and_then(|clip| crop(clip, crate::image::size(&state.doc.media[media].data)?)).unwrap_or_default();
    let anchor = tag.attr("text", "anchor-type").or_else(|| get("text", "anchor-type")).unwrap_or("paragraph");
    let float = (anchor != "as-char").then(|| {
        let spot = |kind: Option<&str>, at: Option<&str>| match kind {
            Some("left" | "top" | "inside" | "from-inside") => Spot::Start,
            Some("center" | "middle") => Spot::Centre,
            Some("right" | "bottom" | "outside" | "below") => Spot::End,
            _ => Spot::At(at.and_then(length).unwrap_or(0)),
        };
        let from = |relation: Option<&str>| match relation {
            Some("page") => From::Page,
            Some("page-content" | "page-start-margin" | "page-end-margin") => From::Margin,
            None if anchor == "page" => From::Page,
            _ => From::Text,
        };
        let gap = |name: &str| get("fo", &format!("margin-{name}")).or_else(|| get("fo", "margin")).and_then(length).unwrap_or(0).max(0);
        Float {
            across: (from(get("style", "horizontal-rel")), spot(get("style", "horizontal-pos"), tag.attr("svg", "x"))),
            down: (from(get("style", "vertical-rel")), spot(get("style", "vertical-pos"), tag.attr("svg", "y"))),
            wrap: match (get("style", "wrap"), get("style", "run-through")) {
                (Some("run-through"), Some("background")) => Wrap::Behind,
                (Some("run-through"), _) => Wrap::InFront,
                (Some("none"), _) => Wrap::Between,
                _ => Wrap::Around,
            },
            gaps: ["left", "top", "right", "bottom"].map(gap),
        }
    });
    let about = if inside.about.is_empty() { inside.title.clone() } else { inside.about.clone() };
    let mut picture = Picture { media, width: size("width"), height: size("height"), crop, float, about, kept: None };
    if let (0, Some(share)) = (picture.width, tag.attr("style", "rel-width").and_then(percent)) {
        picture.width = part(state.room, share.clamp(0, 1000), 1000);
    }
    picture.kept = Some(Mark::Picture(signature(&picture), xml.into()).keep(""));
    Ok(Some(picture))
}

/// "rect(top, right, bottom, left)" of the natural size as thousandths
fn crop(clip: &str, natural: [i64; 2]) -> Option<[i32; 4]> {
    let inner = clip.trim().strip_prefix("rect(")?.strip_suffix(')')?;
    let mut sides = inner.split([',', ' ']).filter(|side| !side.is_empty()).map(|side| length(side).unwrap_or(0));
    let [top, right, bottom, left] = [sides.next()?, sides.next()?, sides.next()?, sides.next()?];
    let share = |cut: i64, of: i64| part(cut, 1000, of).clamp(-10_000, 990) as i32;
    Some([share(left, natural[0]), share(top, natural[1]), share(right, natural[0]), share(bottom, natural[1])])
}

/// Whether an element of the text is something with a frame.
pub fn is_drawing(tag: &Tag) -> bool {
    matches!(tag.key().0, "draw" | "dr3d")
}
