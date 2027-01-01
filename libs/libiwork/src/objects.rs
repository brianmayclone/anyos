// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures, text boxes, tables and fields that stand in the text or on a page.

use crate::letters::points;
use crate::proto::Message;
use crate::store::{kind, Object as Found};
use crate::text::Reader;
use crate::Error;
use alloc::{rc::Rc, string::String, vec::Vec};
use libdocument::*;

type Parts = (Option<Object>, Vec<Block>);

/// Which kind of picture it is. Only its first bytes count, not its name.
fn picture_kind(bytes: &[u8], name: &str) -> String {
    let starts: [(&[u8], &str); 7] = [
        (b"\x89PNG", "png"),
        (b"\xFF\xD8\xFF", "jpeg"),
        (b"GIF8", "gif"),
        (b"%PDF", "pdf"),
        (b"II*\0", "tiff"),
        (b"MM\0*", "tiff"),
        (b"BM", "bmp"),
    ];
    let known = starts.iter().find(|(start, _)| bytes.starts_with(start)).map(|(_, kind)| String::from(*kind));
    known.unwrap_or_else(|| name.rsplit_once('.').map_or(String::new(), |(_, end)| end.to_ascii_lowercase()))
}

impl<'a> Reader<'a> {
    /// What stands for a letter: an object of the line, or whole paragraphs
    pub fn attachment(&mut self, id: u64) -> Result<Parts, Error> {
        self.count_object()?;
        let Some(found) = self.store.object(id) else {
            self.doc.lose(Loss::Damaged);
            return Ok((None, Vec::new()));
        };
        let place = match found.kind {
            kind::DRAWABLE_ATTACHMENT => Some(found.message),
            kind::CONTENTS_ATTACHMENT => found.message.message(1),
            _ => None,
        };
        if let Some(place) = place {
            let mut parts = (None, Vec::new());
            if let Some(id) = place.reference(1) {
                self.drawable(id, Some(place), &mut parts)?;
            }
            return Ok(parts);
        }
        if found.kind == kind::FOOTNOTE {
            let Some(id) = found.message.reference(2) else { return Ok((None, Vec::new())) };
            let mut blocks = self.story(id, None)?;
            // The mark in the note is made by the layout, only the gap behind it is left.
            if let Some(Block::Paragraph(first)) = blocks.first_mut() {
                let gap = first.text().len() - first.text().trim_start().len();
                Rc::make_mut(first).remove(0..gap);
            }
            self.doc.stories.push(Story { blocks, ..Story::default() });
            let story = self.doc.stories.len() - 1;
            return Ok((Some(Object::Note { kind: self.note_kind, story }), Vec::new()));
        }
        let text = if found.kind == kind::NUMBER_ATTACHMENT { found.message.message(1).unwrap_or_default() } else { found.message };
        let shown = found.message.text(3).filter(|_| found.kind == kind::NUMBER_ATTACHMENT).or(text.text(1));
        let field = |kind| Some(Object::Field(Field { kind, shown: shown.unwrap_or_default() }));
        let object = match (found.kind, text.number(2).unwrap_or(0)) {
            (2004 | 2007 | 2009 | kind::NUMBER_ATTACHMENT, 0) => field(FieldKind::PageNumber),
            (2004 | 2007 | 2009 | kind::NUMBER_ATTACHMENT, 1) => field(FieldKind::PageCount),
            (2004 | 2007 | 2009 | kind::NUMBER_ATTACHMENT, 2) => None,
            _ => {
                self.lose("Unknown objects");
                None
            }
        };
        Ok((object, Vec::new()))
    }

    /// Everything that has a place and a size
    fn drawable(&mut self, id: u64, place: Option<Message>, parts: &mut Parts) -> Result<(), Error> {
        self.count_object()?;
        let Some(found) = self.store.object(id) else {
            self.doc.lose(Loss::Damaged);
            return Ok(());
        };
        let inner = found.message.message(1).unwrap_or_default();
        let base = match found.kind {
            kind::TEXT_SHAPE | kind::TEXT_TABLE => inner.message(1).unwrap_or_default(),
            kind::CONTENTS => inner.message(1).and_then(|shape| shape.message(1)).unwrap_or_default(),
            _ => inner,
        };
        self.caption(base, 10, 12, parts)?;
        match found.kind {
            kind::IMAGE => self.picture(found, base, place, parts)?,
            kind::TEXT_SHAPE => self.shape(found.message, parts)?,
            kind::CONTENTS => self.shape(inner, parts)?,
            kind::TABLE | kind::TEXT_TABLE => parts.1.extend(self.table(id)?),
            kind::GROUP => {
                self.lose("Groups of objects");
                if self.depth < 8 {
                    self.depth += 1;
                    for child in found.message.references(2) {
                        self.drawable(child, None, parts)?;
                    }
                    self.depth -= 1;
                }
            }
            kind::MOVIE => self.lose("Films and sound"),
            other if kind::CHARTS.contains(&other) => self.doc.lose(Loss::Charts),
            _ => self.doc.lose(Loss::Shapes),
        }
        self.caption(base, 11, 13, parts)
    }

    /// The title above or the caption below an object
    fn caption(&mut self, base: Message, field: u32, hidden: u32, parts: &mut Parts) -> Result<(), Error> {
        if base.flag(hidden).unwrap_or(true) {
            return Ok(());
        }
        let found = base.reference(field).and_then(|id| self.store.object(id)).filter(|c| c.kind != kind::NO_CAPTION);
        let shape = found.and_then(|caption| caption.message.message(1));
        let text = shape.and_then(|shape| shape.reference(4).or(shape.reference(2)));
        if let Some(id) = text.filter(|id| self.store.of_kind(*id, &kind::STORAGES).is_some()) {
            let blocks = self.story(id, None)?;
            parts.1.extend(blocks);
        }
        Ok(())
    }

    /// Of a shape only its text is taken over.
    fn shape(&mut self, shape: Message, parts: &mut Parts) -> Result<(), Error> {
        self.doc.lose(Loss::Shapes);
        if let Some(id) = shape.reference(4).or(shape.reference(2)) {
            let blocks = self.story(id, None)?;
            let has_text = blocks.iter().any(|block| !matches!(block, Block::Paragraph(p) if p.is_empty()));
            parts.1.extend(blocks.into_iter().filter(|_| has_text));
        } else if shape.reference(3).is_some() {
            self.lose("Text that flows through several boxes");
        }
        Ok(())
    }

    /// The number of a file with a picture. Each is read once.
    fn media(&mut self, id: u64) -> Option<usize> {
        let name = self.store.file_name(id)?;
        if let Some(known) = self.files.get(name) {
            return *known;
        }
        let found = self.store.file(id).map(|(name, bytes)| self.doc.add_media(&picture_kind(&bytes, name), bytes));
        self.files.insert(String::from(name), found);
        found
    }

    fn picture(&mut self, found: Found, base: Message, place: Option<Message>, parts: &mut Parts) -> Result<(), Error> {
        let image = found.message;
        if image.fields().any(|(id, _)| matches!(id, 100 | 103)) {
            self.doc.lose(Loss::Formulas);
        }
        // The changed picture, the picture, then the small one if the kind is not known.
        let (mut first, mut shown) = (None, None);
        for id in [15, 11, 13, 12].iter().filter_map(|id| image.reference(*id)) {
            let Some(media) = self.media(id) else { continue };
            first = first.or(Some(media));
            if matches!(self.doc.media[media].kind.as_str(), "png" | "jpeg") {
                shown = Some(media);
                break;
            }
        }
        let Some(media) = shown.or(first) else {
            self.lose("Pictures that are not in the file");
            return Ok(());
        };
        let frame = |base: Message| {
            let shape = base.message(1).unwrap_or_default();
            let pair = |id: u32| shape.message(id).map(|p| (p.float(1).unwrap_or(0.0), p.float(2).unwrap_or(0.0))).unwrap_or_default();
            (pair(1), pair(2), shape.float(4).unwrap_or(0.0))
        };
        let (at, (mut width, mut height), angle) = frame(base);
        if angle != 0.0 {
            self.lose("Turned pictures");
        }
        let mut picture = Picture { about: base.text(8).unwrap_or_default(), ..Picture::default() };
        let mask = image.reference(5).and_then(|id| self.store.object(id)).and_then(|mask| mask.message.message(1));
        let mut moved = (0.0, 0.0);
        if let Some(((x, y), (w, h), _)) = mask.map(frame).filter(|(_, (w, h), _)| *w > 0.0 && *h > 0.0 && width > 0.0 && height > 0.0) {
            let share = |part: f64, of: f64| (part / of * 1000.0).clamp(0.0, 999.0) as i32;
            picture.crop = [share(x, width), share(y, height), share(width - x - w, width), share(height - y - h, height)];
            (width, height, moved) = (w, h, (x, y));
        }
        (picture.width, picture.height) = (points(width.max(1.0)), points(height.max(1.0)));
        let wrap = base.message(3).unwrap_or_default();
        // Kind 0 stands in the line.
        if let Some(place) = place.filter(|_| wrap.number(1).unwrap_or(0) != 0) {
            let gap = points(wrap.float(4).unwrap_or(0.0).max(0.0));
            let spot = |kind: u32, offset: u32, from: From, at: f64| match (place.number(kind), place.float(offset)) {
                (Some(0) | None, Some(offset)) => (from, Spot::At(points(offset))),
                _ => (From::Page, Spot::At(points(at))),
            };
            picture.float = Some(Float {
                across: spot(2, 3, From::Margin, at.0 + moved.0),
                down: spot(4, 5, From::Text, at.1 + moved.1),
                wrap: Wrap::Around,
                gaps: [gap; 4],
            });
        }
        picture.media = media;
        let object = Object::Picture(Rc::new(picture));
        // Several pictures of a group need a paragraph each.
        if place.is_some() {
            parts.0 = Some(object);
        } else {
            let mut paragraph = Paragraph::default();
            paragraph.push_object(object, Span::default());
            parts.1.push(Block::Paragraph(Rc::new(paragraph)));
        }
        Ok(())
    }

    /// Objects that belong to a page and not to the text. They come at the end.
    pub fn floating(&mut self, root: Message, blocks: &mut Vec<Block>) -> Result<(), Error> {
        let Some(list) = root.reference(3).and_then(|id| self.store.object(id)) else { return Ok(()) };
        let mut groups: Vec<Message> = list.message.messages(1).collect();
        groups.sort_by_key(|group| group.number(1));
        for group in groups {
            let mut parts = (None, Vec::new());
            for field in [2, 3, 4] {
                for entry in group.messages(field) {
                    if let Some(id) = entry.reference(1) {
                        self.lose("Places of objects that belong to a page");
                        self.drawable(id, None, &mut parts)?;
                    }
                }
            }
            if matches!((blocks.last(), parts.1.first()), (Some(Block::Table(_)), Some(Block::Table(_)))) {
                blocks.push(Block::Paragraph(Rc::default()));
            }
            blocks.extend(parts.1);
        }
        Ok(())
    }
}
