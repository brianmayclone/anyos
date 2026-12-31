// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures, fields, notes and marks between the letters.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::{bounded, twips, TWIP};
use libdocument::{Field, FieldKind, Float, From, Kept, NoteKind, Object, Paragraph, Picture, Span, Spot, Story, Wrap};
use librtf::prolog::{children, destination};
use librtf::token::{Groups, Token, Tokens};
use librtf::{Content, ObjectKind};

use crate::controls::value;
use crate::reader::Reader;
use crate::FORMAT;

/// Twips of a pixel at 96 dpi.
const PIXEL: i64 = 15;

impl Reader<'_> {
    pub(crate) fn picture(&mut self, from: &librtf::Picture, span: Span, out: &mut Paragraph) {
        let picture = self.take_picture(from);
        out.push_object(Object::Picture(Rc::new(picture)), span);
    }

    fn take_picture(&mut self, from: &librtf::Picture) -> Picture {
        let (across, down) = librtf::dimensions(&from.data).unwrap_or((96, 96));
        let goal = |own: u32, pixels: u32| if own > 0 { own as i64 } else { (pixels as i64 * PIXEL).clamp(1, 100_000) };
        let goal = [goal(from.width, across), goal(from.height, down)];
        let cut = |word: &str| value(&from.controls, word).unwrap_or(0) as i64;
        let cuts = [cut("piccropl"), cut("piccropt"), cut("piccropr"), cut("piccropb")];
        let crop = [0, 1, 2, 3].map(|n| (cuts[n] * 1000 / goal[n % 2]).clamp(-1000, 990) as i32);
        let shown = |n: usize| {
            let rest = goal[n] - cuts[n] - cuts[n + 2];
            bounded(if rest > 0 { rest } else { goal[n] }, TWIP)
        };
        let kind = if from.data.starts_with(b"\xff\xd8") { "jpeg" } else { "png" };
        Picture {
            media: self.out.add_media(kind, from.data.clone()),
            width: shown(0),
            height: shown(1),
            crop,
            ..Default::default()
        }
    }

    pub(crate) fn object(&mut self, from: &librtf::Object, span: Span, out: &mut Paragraph) {
        let object = match from.kind {
            ObjectKind::PageBreak if from.raw.starts_with(b"\\column") => Object::ColumnBreak,
            ObjectKind::PageBreak => Object::PageBreak,
            ObjectKind::Field => match field(from) {
                Some(object) => object,
                // Entries of an index are not seen, everything else is.
                None => kept(if from.label.is_empty() { "" } else { "Field" }, from),
            },
            ObjectKind::Note => self.note(from).unwrap_or_else(|| kept("Note", from)),
            ObjectKind::Comment => self.comment(from).unwrap_or_else(|| kept("Comment", from)),
            ObjectKind::Shape => self.shape_picture(&from.raw).unwrap_or_else(|| kept("Shape", from)),
            ObjectKind::Picture => kept("Picture", from),
            ObjectKind::Embedded => kept("Embedded object", from),
        };
        out.push_object(object, span);
    }

    fn note(&mut self, from: &librtf::Object) -> Option<Object> {
        let at = from.raw.iter().position(|b| *b == b'{')?;
        let group = &from.raw[at..];
        let end = Tokens::new(group, 1, group.len()).take(4).any(|t| matches!(t, Token::Word("ftnalt", _)));
        let blocks = self.part(group)?;
        let kind = if end { NoteKind::End } else { NoteKind::Foot };
        Some(self.story(kind, Story { blocks, ..Default::default() }))
    }

    fn story(&mut self, kind: NoteKind, story: Story) -> Object {
        self.out.stories.push(story);
        Object::Note { kind, story: self.out.stories.len() - 1 }
    }

    fn comment(&mut self, from: &librtf::Object) -> Option<Object> {
        let raw = &from.raw;
        // The groups follow each other without one around them.
        let mut whole = Vec::with_capacity(raw.len() + 2);
        whole.push(b'{');
        whole.extend_from_slice(raw);
        whole.push(b'}');
        let groups = Groups::new(&whole)?;
        let (mut author, mut blocks) = (String::new(), None);
        for (start, end) in children(&whole, &groups, 0) {
            let group = whole.get(start..=end)?;
            match destination(&whole, start, end).0 {
                "atnauthor" => author = words(group),
                "annotation" => blocks = self.part(group),
                _ => {}
            }
        }
        Some(self.story(NoteKind::Comment, Story { blocks: blocks?, author, ..Default::default() }))
    }

    /// A shape that is nothing but a picture.
    fn shape_picture(&mut self, raw: &[u8]) -> Option<Object> {
        let mut spots = [0i32; 4];
        let (mut across, mut down) = (From::Text, From::Text);
        let (mut wrap, mut behind, mut kind) = (Wrap::Around, false, None);
        let mut tokens = Tokens::new(raw, 0, raw.len());
        let groups = Groups::new(raw)?;
        let mut picture = None;
        let mut name = false;
        while let Some(token) = tokens.next() {
            match token {
                Token::Open => {
                    let start = tokens.at - 1;
                    let end = groups.end(start);
                    match destination(raw, start, end).0 {
                        "pict" => {
                            picture = picture.or(Some((start, end)));
                            tokens.at = end;
                        }
                        // Other programs show this instead of the shape.
                        "shprslt" => tokens.at = end,
                        "shptxt" => return None,
                        _ if name => continue,
                        _ => {}
                    }
                }
                Token::Text(text) if name => kind = core::str::from_utf8(text).ok().and_then(|t| t.trim().parse::<i32>().ok()),
                Token::Text(b"shapeType") => {
                    name = true;
                    continue;
                }
                Token::Close | Token::Word("sv", _) if name => continue,
                Token::Word(word, value) => {
                    let number = value.unwrap_or(0).clamp(-31680, 31680);
                    match word {
                        "shpleft" => spots[0] = number,
                        "shptop" => spots[1] = number,
                        "shpright" => spots[2] = number,
                        "shpbottom" => spots[3] = number,
                        "shpbxpage" => across = From::Page,
                        "shpbxmargin" => across = From::Margin,
                        "shpbypage" => down = From::Page,
                        "shpbymargin" => down = From::Margin,
                        "shpfblwtxt" => behind = number == 1,
                        "shpwr" => wrap = match number {
                            1 => Wrap::Between,
                            3 => Wrap::InFront,
                            _ => Wrap::Around,
                        },
                        _ => {}
                    }
                }
                _ => {}
            }
            name = false;
        }
        if kind != Some(75) {
            return None;
        }
        let (start, end) = picture?;
        let part = librtf::read_part(&librtf::Document::default(), &[b"{", raw.get(start..=end)?, b"}"].concat()).ok()?;
        let content = part.paragraphs.first()?.runs.first().map(|r| &r.content);
        let Some(Content::Picture(from)) = content else { return None };
        let mut picture = self.take_picture(from);
        let size = [twips(spots[2].saturating_sub(spots[0])), twips(spots[3].saturating_sub(spots[1]))];
        if size[0] > 0 && size[1] > 0 {
            (picture.width, picture.height) = (size[0], size[1]);
        }
        let wrap = if wrap == Wrap::InFront && behind { Wrap::Behind } else { wrap };
        let spot = |n: usize| Spot::At(twips(spots[n]));
        picture.float = Some(Float { across: (across, spot(0)), down: (down, spot(1)), wrap, gaps: [twips(180), 0, twips(180), 0] });
        Some(Object::Picture(Rc::new(picture)))
    }
}

fn kept(label: &str, from: &librtf::Object) -> Object {
    Object::Kept(Rc::new(Kept { format: FORMAT, label: String::from(label), data: from.raw.clone() }))
}

/// The text of a group without the words in it.
pub fn words(group: &[u8]) -> String {
    match librtf::read_part(&librtf::Document::default(), group) {
        Ok(part) => {
            let runs = part.paragraphs.iter().flat_map(|p| &p.runs);
            let text = runs.filter_map(|r| if let Content::Text(text) = &r.content { Some(text.as_str()) } else { None });
            let text: String = text.collect();
            String::from(text.trim())
        }
        Err(_) => String::new(),
    }
}

/// Nothing if it is only kept.
fn field(from: &librtf::Object) -> Option<Object> {
    let raw = from.raw.as_slice();
    let made = |kind| Some(Object::Field(Field { kind, shown: from.label.clone() }));
    match raw.trim_ascii_end() {
        b"\\chpgn" => return made(FieldKind::PageNumber),
        b"\\chdate" | b"\\chdpl" | b"\\chdpa" | b"\\chtime" => return made(FieldKind::Date(String::new())),
        b"\\sectnum" => return made(FieldKind::Other("SECTION".into())),
        _ => {}
    }
    let groups = Groups::new(raw)?;
    match destination(raw, 0, groups.end(0)).0 {
        "bkmkstart" => return Some(Object::BookmarkStart(Rc::from(words(raw)))),
        "bkmkend" => return Some(Object::BookmarkEnd(Rc::from(words(raw)))),
        "field" => {}
        _ => return None,
    }
    let inner = children(raw, &groups, 0);
    let code = inner.iter().find(|g| destination(raw, g.0, g.1).0 == "fldinst")?;
    let code = words(raw.get(code.0..=code.1)?);
    let mut parts = code.split_whitespace();
    let name = parts.next()?.to_ascii_uppercase();
    let target = || parts.next().map(|t| Rc::from(t.trim_matches('"')));
    let pattern = || {
        let rest = &code[code.find("\\@")? + 2..];
        Some(String::from(rest.trim_start().strip_prefix('"')?.split('"').next()?))
    };
    made(match name.as_str() {
        "PAGE" => FieldKind::PageNumber,
        "NUMPAGES" => FieldKind::PageCount,
        "DATE" | "TIME" => FieldKind::Date(pattern().unwrap_or_default()),
        "PAGEREF" => FieldKind::PageOf({ target }()?),
        "REF" => FieldKind::TextOf({ target }()?),
        _ if from.label.is_empty() => return None,
        _ => FieldKind::Other(code.clone()),
    })
}
