//! The text of the `RichTextEditor` as an RTF document. What the editor does
//! not show stays in `Doc::source` and in the objects, and is written back.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use librtf::{Align, Content, Document, Item, Paragraph, ParaFormat, Picture, Run, Shift};

use super::rich_text_doc::*;
use super::rich_text_img::decode_image;

/// Twips of a logical pixel.
pub const PIXEL: i32 = 15;
/// More than this is refused, never cut off.
const MOST_CHARS: usize = 2_000_000;
const MOST_PICTURES: usize = 2_000;
/// Decoded pictures of one document, in pixels.
const MOST_PIXELS: usize = 120_000_000;
const MOST_NUMBERS: usize = 60_000;

impl Doc {
    /// Replaces the text with the document. The losses are those of its file.
    pub fn set_rtf(&mut self, data: &[u8]) -> Result<librtf::Losses, librtf::Error> {
        let mut source = librtf::read(data)?;
        let mut doc = Doc::new();
        doc.fonts = source.fonts.iter().take(MOST_NUMBERS).map(|f| f.name.clone()).collect();
        doc.links = source.links.iter().take(MOST_NUMBERS).cloned().collect();
        doc.rows = Rc::new(core::mem::take(&mut source.rows));
        let paragraphs = core::mem::take(&mut source.paragraphs);
        let losses = source.losses;
        doc.source = Rc::new(source);
        let count = paragraphs.len();
        let mut pictures = 0;
        let mut pixels = 0;
        for (at, paragraph) in paragraphs.into_iter().enumerate() {
            doc.set_last_para(para(&paragraph));
            for run in paragraph.runs {
                let style = style(&run.style);
                match run.content {
                    Content::Text(text) => {
                        for letter in text.chars().filter(|c| *c != OBJ_CHAR && *c != '\n') {
                            doc.push(letter, style);
                        }
                    }
                    Content::Picture(picture) => {
                        pictures += 1;
                        let shown = pictures <= MOST_PICTURES && pixels <= MOST_PIXELS;
                        let image = if shown { doc.picture(&picture) } else { 0 };
                        if image != 0 {
                            pixels += doc.image(image).map_or(0, |i| i.pixels.len());
                            doc.push(OBJ_CHAR, Style { image, ..style });
                        } else {
                            // A box that keeps the file of the picture.
                            doc.keep(picture_object(&picture), style);
                        }
                    }
                    Content::Object(object) => doc.keep(object, style),
                }
            }
            if doc.chars.len() > MOST_CHARS || doc.objects.len() > MOST_NUMBERS {
                return Err(librtf::Error::TooLarge);
            }
            if at + 1 < count {
                doc.end_para(self::style(&paragraph.mark));
            }
        }
        if doc.paras.last().is_some_and(|p| p.cell.is_some()) {
            // Text can follow each table.
            doc.end_para(Style::DEFAULT);
            doc.set_last_para(Para::DEFAULT);
        }
        doc.resources = core::mem::take(&mut self.resources);
        *self = doc;
        Ok(losses)
    }

    fn keep(&mut self, object: librtf::Object, style: Style) {
        self.objects.push(Rc::new(object));
        self.push(OBJ_CHAR, Style { object: self.objects.len() as u16, ..style });
    }

    fn picture(&mut self, picture: &Picture) -> u16 {
        // Cut edges are only kept, so such a picture stays as it is.
        if !picture.controls.is_empty() {
            return 0;
        }
        let Some(mut image) = decode_image(picture.data.clone(), None) else { return 0 };
        // The same picture can stand in the text in several sizes.
        image.cid = alloc::format!("{}x{}-{}", picture.width, picture.height, image.cid);
        if picture.width >= PIXEL as u32 && picture.height >= PIXEL as u32 {
            image.dw = picture.width / PIXEL as u32;
            image.dh = picture.height / PIXEL as u32;
            image.twips = (picture.width, picture.height);
        }
        self.import_image(&Rc::new(image))
    }

    pub fn to_rtf(&self, base_size: u16) -> Vec<u8> {
        let mut out: Document = (*self.source).clone();
        if out.fonts.is_empty() {
            // A new document names the font it is shown in.
            out.font_named("Inter");
        }
        out.links = self.links.clone();
        out.rows = (*self.rows).clone();
        let fonts: Vec<u16> = self.fonts.iter().enumerate().map(|(at, name)| {
            // The fonts of the file are at the beginning, in their order.
            if at < self.source.fonts.len() { at as u16 + 1 } else { out.font_named(name) }
        }).collect();
        let mono = if self.styles.iter().any(|s| s.font == FONT_MONO) { out.font_named(self.font_name(FONT_MONO)) } else { 0 };
        let of = |s: &Style| librtf::Style {
            bold: s.flags & F_BOLD != 0,
            italic: s.flags & F_ITALIC != 0,
            underline: s.flags & F_UNDER != 0,
            strike: s.flags & F_STRIKE != 0,
            shift: match s.flags & (F_SUPER | F_SUB) {
                0 => Shift::None,
                F_SUB => Shift::Sub,
                _ => Shift::Super,
            },
            font: match s.font {
                FONT_SANS => 0,
                FONT_MONO => mono,
                named => fonts.get((named - FONT_NAMED) as usize).copied().unwrap_or(0),
            },
            half_points: match (s.half_points, s.size) {
                (0, 0) if base_size == 16 => 0,
                (0, 0) => base_size * 3 / 2,
                (0, size) => size as u16 * 3 / 2,
                (exact, _) => exact,
            },
            color: s.color,
            background: s.back,
            link: s.link as u32,
            extra: s.extra,
        };
        let mut start = 0;
        for para in &self.paras {
            let rest = &self.chars[start.min(self.chars.len())..];
            let end = start + rest.iter().position(|c| *c == '\n').unwrap_or(rest.len());
            let mut runs = Vec::new();
            let mut at = start;
            while at < end {
                let shown = self.styles[at];
                let mut to = at + 1;
                while to < end && self.styles[to] == shown && self.chars[at] != OBJ_CHAR && self.chars[to] != OBJ_CHAR {
                    to += 1;
                }
                let content = if self.chars[at] != OBJ_CHAR {
                    Some(Content::Text(self.chars[at..to].iter().collect::<String>()))
                } else if let Some(image) = self.image(shown.image) {
                    Some(image_content(image))
                } else {
                    self.object(shown.object).map(|object| Content::Object((**object).clone()))
                };
                if let Some(content) = content {
                    runs.push(Run { style: of(&shown), content });
                }
                at = to;
            }
            let mark = self.styles.get(end).map(|s| librtf::Style { link: 0, ..of(s) }).unwrap_or_default();
            out.paragraphs.push(Paragraph { format: format(para), runs, mark, cell: para.cell, ends_section: false });
            start = end + 1;
        }
        self.number_rows(&mut out);
        librtf::write(&out)
    }

    /// Rows that stand behind each other get numbers in this order.
    fn number_rows(&self, out: &mut Document) {
        let rows = core::mem::take(&mut out.rows);
        let mut last = None;
        for paragraph in &mut out.paragraphs {
            let Some(cell) = &mut paragraph.cell else {
                last = None;
                continue;
            };
            if last != Some(cell.row) {
                last = Some(cell.row);
                out.rows.push(rows.get(cell.row).cloned().unwrap_or_default());
            }
            cell.row = out.rows.len() - 1;
        }
    }
}

fn picture_object(picture: &Picture) -> librtf::Object {
    librtf::Object { kind: librtf::ObjectKind::Picture, label: String::new(), raw: librtf::raw_picture(picture) }
}

fn image_content(image: &super::rich_text_img::ImageData) -> Content {
    let (width, height) = match image.twips {
        (0, _) => (image.dw * PIXEL as u32, image.dh * PIXEL as u32),
        exact => exact,
    };
    if image.mime == "image/gif" {
        // RTF knows no such pictures, so its pixels become a PNG file.
        let data = super::rich_text_img::png(&image.pixels, image.pw, image.ph);
        return Content::Picture(Picture { data, width, height, controls: Vec::new() });
    }
    Content::Picture(Picture { data: image.data.clone(), width, height, controls: Vec::new() })
}

fn style(from: &librtf::Style) -> Style {
    let mut flags = 0;
    for (on, flag) in [
        (from.bold, F_BOLD),
        (from.italic, F_ITALIC),
        (from.underline, F_UNDER),
        (from.strike, F_STRIKE),
        (from.shift == Shift::Super, F_SUPER),
        (from.shift == Shift::Sub, F_SUB),
    ] {
        flags |= if on { flag } else { 0 };
    }
    Style {
        flags,
        font: if from.font == 0 { FONT_SANS } else { from.font - 1 + FONT_NAMED },
        half_points: from.half_points,
        link: u16::try_from(from.link).unwrap_or(0),
        color: from.color,
        back: from.background,
        extra: from.extra,
        ..Style::DEFAULT
    }
}

fn para(from: &Paragraph) -> Para {
    let format = &from.format;
    let list = format.item.map_or(0, |item| MARKERS.iter().position(|m| *m == item.marker).map_or(1, |at| at as u8 + 1));
    Para {
        align: format.align as u8,
        list,
        list_id: format.item.map_or(0, |i| i.list),
        indent: format.item.map_or(0, |i| i.level.min(8)),
        left: format.left,
        right: format.right,
        first: format.first,
        before: format.before,
        after: format.after,
        line: format.line,
        line_factor: format.line_factor,
        extra: format.extra,
        cell: from.cell,
        ..Para::DEFAULT
    }
}

fn format(from: &Para) -> ParaFormat {
    let item: Option<Item> = from.item();
    // Levels of indent and quotes have no other form in a document.
    let steps = if item.is_some() { 0 } else { from.indent as i32 } * 24 + from.quote as i32 * 14;
    ParaFormat {
        align: [Align::Left, Align::Center, Align::Right, Align::Justify][from.align.min(3) as usize],
        left: from.left + steps * PIXEL,
        right: from.right,
        first: from.first,
        before: from.before,
        after: from.after,
        line: from.line,
        line_factor: from.line_factor,
        item,
        extra: from.extra,
    }
}
