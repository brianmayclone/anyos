// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures, fields, notes and marks on their way into a file.

use alloc::string::String;
use alloc::vec::Vec;

use libdocument::{FieldKind, Float, From, Media, NoteKind, Object, Picture, Spot, Wrap};
use librtf::{Content, Control, ObjectKind};

use crate::controls::to_twips;
use crate::writer::Writer;
use crate::FORMAT;

const HEX: &[u8; 16] = b"0123456789abcdef";

impl Writer<'_> {
    pub(crate) fn object_out(&mut self, object: &Object) -> Option<Content> {
        let raw = match object {
            Object::Picture(picture) => return self.picture_out(picture),
            Object::Embedded(embedded) => return self.picture_out(&embedded.picture),
            Object::PageBreak => b"\\page ".to_vec(),
            Object::ColumnBreak => b"\\column ".to_vec(),
            Object::Field(field) => {
                let code = match &field.kind {
                    FieldKind::PageNumber => String::from("PAGE"),
                    FieldKind::PageCount => String::from("NUMPAGES"),
                    FieldKind::Date(pattern) if pattern.is_empty() => String::from("DATE"),
                    FieldKind::Date(pattern) => alloc::format!("DATE \\@ \"{pattern}\""),
                    FieldKind::PageOf(mark) => alloc::format!("PAGEREF {mark} \\h"),
                    FieldKind::TextOf(mark) => alloc::format!("REF {mark} \\h"),
                    FieldKind::Other(code) => code.clone(),
                };
                [b"{\\field{\\*\\fldinst{ ", &*librtf::escaped(&code), b" }}{\\fldrslt{", &librtf::escaped(&field.shown), b"}}}"].concat()
            }
            Object::BookmarkStart(name) => [b"{\\*\\bkmkstart ", &*librtf::escaped(name), b"}"].concat(),
            Object::BookmarkEnd(name) => [b"{\\*\\bkmkend ", &*librtf::escaped(name), b"}"].concat(),
            Object::Note { kind, story } => self.note_out(*kind, *story)?,
            Object::Kept(kept) if kept.format == FORMAT => kept.data.clone(),
            Object::Kept(_) => return None,
        };
        Some(content(raw))
    }

    fn note_out(&mut self, kind: NoteKind, story: usize) -> Option<Vec<u8>> {
        // Notes that lead to each other would never end.
        if self.parts >= 3 {
            return None;
        }
        let story = self.document.stories.get(story)?;
        let inner = self.part(&story.blocks, true);
        let mark: &[u8] = b"{\\super\\chftn }";
        Some(match kind {
            NoteKind::Foot => [mark, b"{\\footnote ", mark, &inner, b"}"].concat(),
            NoteKind::End => [mark, b"{\\footnote\\ftnalt ", mark, &inner, b"}"].concat(),
            NoteKind::Comment => {
                let author = librtf::escaped(&story.author);
                let short: String = story.author.split_whitespace().filter_map(|w| w.chars().next()).take(3).collect();
                let short = librtf::escaped(&short);
                [b"{\\*\\atnid ", &*short, b"}{\\*\\atnauthor ", &author, b"}\\chatn{\\*\\annotation ", &inner, b"}"].concat()
            }
        })
    }

    fn picture_out(&mut self, picture: &Picture) -> Option<Content> {
        let media = self.document.media.get(picture.media)?;
        // The file gives the size of the whole picture, and what is cut away from it.
        let whole = |size: i64, first: i32, last: i32| {
            let shown = (1000 - first as i64 - last as i64).clamp(10, 3000);
            to_twips(size * 1000 / shown).max(1)
        };
        let [left, top, right, bottom] = picture.crop;
        let (width, height) = (whole(picture.width, left, right), whole(picture.height, top, bottom));
        let cut = |word: &str, part: i32, size: i32| (part != 0).then(|| Control::new(word, Some(part.saturating_mul(size) / 1000)));
        let controls: Vec<Control> = [
            cut("piccropl", left, width),
            cut("piccropt", top, height),
            cut("piccropr", right, width),
            cut("piccropb", bottom, height),
        ].into_iter().flatten().collect();
        let shown = matches!(media.kind.as_str(), "png" | "jpeg" | "jpg");
        let raw = if shown {
            let made = librtf::Picture { data: media.data.to_vec(), width: width as u32, height: height as u32, controls };
            if picture.float.is_none() {
                return Some(Content::Picture(made));
            }
            librtf::raw_picture(&made)
        } else {
            other_picture(media, width, height, &controls)?
        };
        Some(content(match picture.float {
            None => raw,
            Some(float) => shape(&float, to_twips(picture.width), to_twips(picture.height), &raw),
        }))
    }
}

fn content(raw: Vec<u8>) -> Content {
    Content::Object(librtf::Object { kind: ObjectKind::Field, label: String::new(), raw })
}

/// Pictures that RTF knows besides PNG and JPEG.
pub fn kind_word(kind: &str) -> Option<&'static str> {
    match kind {
        "emf" => Some("emfblip"),
        "wmf" => Some("wmetafile8"),
        _ => None,
    }
}

fn other_picture(media: &Media, width: i32, height: i32, controls: &[Control]) -> Option<Vec<u8>> {
    let word = kind_word(&media.kind)?;
    // The header in front of the old format does not belong into a file.
    let data = media.data.strip_prefix(b"\xd7\xcd\xc6\x9a").and_then(|d| d.get(18..)).unwrap_or(&media.data);
    let mut out = alloc::format!("{{\\pict\\{word}\\picwgoal{width}\\pichgoal{height}").into_bytes();
    out.extend(crate::controls::text(controls));
    out.push(b'\n');
    for line in data.chunks(64) {
        out.extend(line.iter().flat_map(|b| [HEX[*b as usize >> 4], HEX[*b as usize & 15]]));
        out.push(b'\n');
    }
    out.push(b'}');
    Some(out)
}

fn shape(float: &Float, width: i32, height: i32, picture: &[u8]) -> Vec<u8> {
    let at = |spot: Spot| if let Spot::At(length) = spot { to_twips(length) } else { 0 };
    let (left, top) = (at(float.across.1), at(float.down.1));
    let across = match float.across.0 {
        From::Page => "page",
        From::Margin => "margin",
        From::Text => "column",
    };
    let down = match float.down.0 {
        From::Page => "page",
        From::Margin => "margin",
        From::Text => "para",
    };
    let (wrap, behind) = match float.wrap {
        Wrap::Around => (2, 0),
        Wrap::Between => (1, 0),
        Wrap::InFront => (3, 0),
        Wrap::Behind => (3, 1),
    };
    let mut out = alloc::format!(
        "{{\\shp{{\\*\\shpinst\\shpleft{left}\\shptop{top}\\shpright{}\\shpbottom{}\\shpbx{across}\\shpby{down}\\shpwr{wrap}\\shpwrk0\\shpfblwtxt{behind}{{\\sp{{\\sn shapeType}}{{\\sv 75}}}}",
        left.saturating_add(width), top.saturating_add(height),
    );
    // Places that depend on the page instead of a number.
    for (name, spot) in [("posh", float.across.1), ("posv", float.down.1)] {
        let number = match spot {
            Spot::At(_) => continue,
            Spot::Start => 1,
            Spot::Centre => 2,
            Spot::End => 3,
        };
        out += &alloc::format!("{{\\sp{{\\sn {name}}}{{\\sv {number}}}}}");
    }
    let mut out = out.into_bytes();
    out.extend_from_slice(b"{\\sp{\\sn pib}{\\sv ");
    out.extend_from_slice(picture);
    out.extend_from_slice(b"}}}}");
    out
}
