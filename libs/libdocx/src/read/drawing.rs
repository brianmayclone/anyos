// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures and what stands in their place.

use super::State;
use crate::kept::{Mark, Place, Raw};
use crate::value::number;
use crate::{Error, NAMES};
use alloc::{format, rc::Rc, string::String};
use libdocument::length::{bounded, LARGEST};
use libdocument::{Embedded, Float, From, Length, Object, Picture, Spot, Wrap};
use libopc::xml::{Reader, Tag};

/// Reads the `w:drawing` that was just started.
pub fn read(reader: &mut Reader, state: &mut State) -> Result<Object, Error> {
    let raw = Raw::capture(reader, &state.links)?;
    let mut found = Found::default();
    let mut inner = Reader::new(raw.xml(), NAMES);
    inner.root()?;
    found.drawing(&mut inner)?;
    finish(raw, found, state)
}

/// Reads the `mc:AlternateContent` that was just started. LibreOffice wraps some
/// pictures in it. Everything but a single picture stays as it is.
pub fn choice(reader: &mut Reader, state: &mut State) -> Result<Object, Error> {
    let raw = Raw::capture(reader, &state.links)?;
    let (mut found, mut choices, mut others) = (Found::default(), 0, false);
    let mut inner = Reader::new(raw.xml(), NAMES);
    inner.root()?;
    inner.children(|reader, tag| {
        if tag.key() != ("mc", "Choice") {
            return Ok(());
        }
        choices += 1;
        let mut drawings = 0;
        reader.children(|reader, tag| {
            drawings += 1;
            others |= tag.key() != ("w", "drawing") || drawings > 1;
            if others { Ok(()) } else { found.drawing(reader) }
        })
    })?;
    if choices != 1 || others || found.picture.is_none() {
        return Ok(Object::Kept(Mark::Xml(Place::Run, raw).keep("Shape")));
    }
    finish(raw, found, state)
}

/// The picture, or the element as it is if there is none
fn finish(raw: Raw, found: Found, state: &mut State) -> Result<Object, Error> {
    let link = found.picture.as_deref().and_then(|value| raw.link(value)).filter(|link| !link.external);
    let media = match link {
        Some(link) => state.media(&link.target.clone())?,
        None => None,
    };
    let Some(media) = media else {
        return Ok(Object::Kept(Mark::Xml(Place::Run, raw).keep(found.label())));
    };
    let mut picture = Picture { media, ..found.result };
    let signature = signature(&picture);
    picture.kept = Some(Mark::Picture(signature, raw).keep(""));
    Ok(Object::Picture(Rc::new(picture)))
}

/// Reads the `w:object` that was just started. A spreadsheet becomes one that can be
/// edited, everything else stays as it is.
pub fn object(reader: &mut Reader, state: &mut State) -> Result<Object, Error> {
    let raw = Raw::capture(reader, &state.links)?;
    let (mut program, mut sheet, mut image, mut style) = (String::new(), None, None, String::new());
    let mut inner = Reader::new(raw.xml(), NAMES);
    while let Some(event) = inner.more()? {
        let libopc::xml::Event::Start(tag) = event else { continue };
        let link = tag.attr("r", "id").map(String::from);
        match tag.key() {
            ("v", "shape") => style = tag.attr("", "style").unwrap_or("").into(),
            ("v", "imagedata") => image = link,
            ("o", "OLEObject") if tag.attr("", "Type") == Some("Embed") => {
                program = tag.attr("", "ProgID").unwrap_or("").into();
                sheet = link;
            }
            _ => {}
        }
    }
    let part = |link: &Option<String>| link.as_deref().and_then(|value| raw.link(value)).filter(|l| !l.external).map(|l| l.target.clone());
    if let (true, Some(sheet), Some(image)) = (program == "Excel.Sheet.12", part(&sheet), part(&image)) {
        if let (Some(media), true) = (state.media(&image)?, state.package.has(&sheet)) {
            let data = Rc::new(state.package.read(&sheet)?);
            let size = |name: &str| {
                let value = style.split(';').find_map(|part| part.trim().strip_prefix(name)?.strip_prefix(':'));
                value.and_then(crate::value::twips).unwrap_or(0).clamp(0, LARGEST)
            };
            let picture = Picture { media, width: size("width"), height: size("height"), ..Default::default() };
            return Ok(Object::Embedded(Rc::new(Embedded { kind: "xlsx".into(), data, source: None, part: String::new(), picture })));
        }
    }
    Ok(Object::Kept(Mark::Xml(Place::Run, raw).keep("Embedded object")))
}

/// Everything the document knows of a picture. If it is the same when the file is
/// saved, the picture goes back with all that is not known here.
pub fn signature(picture: &Picture) -> String {
    let Picture { media, width, height, crop, float, about, .. } = picture;
    format!("{media} {width} {height} {crop:?} {float:?} {about:?}")
}

#[derive(Default)]
struct Found {
    result: Picture,
    /// Value of the attribute that leads to the picture
    picture: Option<String>,
    /// Address of what the drawing holds
    kind: String,
}

fn length(tag: &Tag, name: &str) -> Length {
    bounded(tag.attr("", name).and_then(number).unwrap_or(0), 1)
}

impl Found {
    fn label(&self) -> &'static str {
        match self.kind.rsplit('/').next() {
            Some("chart" | "chartex") => "Chart",
            Some("diagram") => "Diagram",
            Some("picture") => "Picture",
            _ => "Shape",
        }
    }

    /// The inside of a `w:drawing`
    fn drawing(&mut self, reader: &mut Reader) -> Result<(), Error> {
        reader.children(|reader, tag| match tag.key() {
            ("wp", "inline" | "anchor") => self.place(reader, &tag),
            _ => Ok(()),
        })
    }

    fn place(&mut self, reader: &mut Reader, tag: &Tag) -> Result<(), Error> {
        let mut float = Float {
            across: (From::Text, Spot::At(0)),
            down: (From::Text, Spot::At(0)),
            wrap: Wrap::InFront,
            gaps: ["distL", "distT", "distR", "distB"].map(|name| length(tag, name).max(0)),
        };
        let floats = tag.key().1 == "anchor";
        let behind = tag.attr("", "behindDoc").is_some_and(|v| crate::value::is_on(Some(v)));
        reader.children(|reader, tag| {
            match tag.key() {
                ("wp", "extent") => {
                    self.result.width = length(&tag, "cx").clamp(0, LARGEST);
                    self.result.height = length(&tag, "cy").clamp(0, LARGEST);
                }
                ("wp", "docPr") => self.result.about = tag.attr("", "descr").unwrap_or("").into(),
                ("wp", "positionH") => float.across = spot(reader, &tag)?,
                ("wp", "positionV") => float.down = spot(reader, &tag)?,
                ("wp", "wrapSquare" | "wrapTight" | "wrapThrough") => float.wrap = Wrap::Around,
                ("wp", "wrapTopAndBottom") => float.wrap = Wrap::Between,
                ("wp", "wrapNone") => float.wrap = if behind { Wrap::Behind } else { Wrap::InFront },
                ("a", "graphic") => self.graphic(reader)?,
                _ => {}
            }
            Ok::<(), Error>(())
        })?;
        self.result.float = floats.then_some(float);
        Ok(())
    }

    fn graphic(&mut self, reader: &mut Reader) -> Result<(), Error> {
        reader.children(|reader, tag| {
            if tag.key() != ("a", "graphicData") {
                return Ok(());
            }
            self.kind = tag.attr("", "uri").unwrap_or("").into();
            reader.children(|reader, tag| {
                if tag.key() != ("pic", "pic") {
                    return Ok(());
                }
                reader.children(|reader, tag| {
                    if tag.key() != ("pic", "blipFill") {
                        return Ok(());
                    }
                    reader.children(|_, tag| {
                        match tag.key() {
                            ("a", "blip") => self.picture = tag.attr("r", "embed").map(String::from),
                            // In thousandths of a percent
                            ("a", "srcRect") => {
                                let side = |name| (tag.attr("", name).and_then(number).unwrap_or(0) / 100).clamp(-1000, 1000) as i32;
                                self.result.crop = [side("l"), side("t"), side("r"), side("b")];
                            }
                            _ => {}
                        }
                        Ok(())
                    })
                })
            })
        })
    }
}

fn spot(reader: &mut Reader, tag: &Tag) -> Result<(From, Spot), Error> {
    let from = match tag.attr("", "relativeFrom") {
        Some("page") => From::Page,
        Some(name) if name.ends_with("argin") => From::Margin,
        _ => From::Text,
    };
    let mut spot = Spot::At(0);
    reader.children(|reader, tag| {
        match tag.key() {
            ("wp", "posOffset") => spot = Spot::At(bounded(number(&reader.text()?).unwrap_or(0), 1)),
            ("wp", "align") => {
                spot = match &*reader.text()? {
                    "center" => Spot::Centre,
                    "right" | "bottom" | "outside" => Spot::End,
                    _ => Spot::Start,
                }
            }
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    Ok((from, spot))
}

/// The kind of a picture by its first bytes, or by the end of its name.
pub fn kind(name: &str, bytes: &[u8]) -> String {
    let known: [(&[u8], &str); 8] = [
        (b"\x89PNG", "png"), (b"\xFF\xD8\xFF", "jpeg"), (b"GIF8", "gif"), (b"BM", "bmp"), (b"II*\0", "tiff"), (b"MM\0*", "tiff"),
        (b"\xD7\xCD\xC6\x9A", "wmf"), (b"RIFF", "webp"),
    ];
    if let Some((_, kind)) = known.iter().find(|(magic, _)| bytes.starts_with(magic)) {
        return (*kind).into();
    }
    if bytes.starts_with(&[1, 0, 0, 0]) && bytes.get(40..44) == Some(b" EMF") {
        return "emf".into();
    }
    let end = name.rsplit('/').next().and_then(|name| name.rsplit_once('.')).map_or("", |(_, end)| end);
    end.to_ascii_lowercase()
}

