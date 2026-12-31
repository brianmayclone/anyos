//! Lays the text of the `RichTextEditor` out on pages, for printing. The
//! result is a row of records that `libanyui_client::RichPages` reads.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::rich_text_doc::*;
use super::rich_text_editor::{Layout, Line, RichTextEditor};
use crate::theme::scale_i32 as s;

/// Measured in this scale, so that places are exact.
const SCALE: u32 = 300;
const BLACK: u32 = 0xFF00_0000;
const WHITE: u32 = 0xFFFF_FFFF;
const GREY: u32 = 0xFF80_8080;
const LINK: u32 = 0xFF0B_57D0;
/// Pictures have no more pixels than this on an edge.
const EDGE: u32 = 1600;

/// All numbers are little endian, places are hundredths of a logical pixel.
struct Out {
    data: Vec<u8>,
    pages: u32,
}

impl Out {
    fn numbers(&mut self, numbers: &[i32]) {
        for number in numbers {
            self.data.extend_from_slice(&number.to_le_bytes());
        }
    }

    /// Kind and page, then the place of the upper left corner.
    fn head(&mut self, kind: i32, page: u32, x: i32, y: i32) {
        self.pages = self.pages.max(page + 1);
        self.numbers(&[kind, page as i32, exact(x), exact(y)]);
    }

    fn rectangle(&mut self, page: u32, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if w > 0 && h > 0 {
            self.head(2, page, x, y);
            self.numbers(&[exact(w), exact(h), color as i32]);
        }
    }

    fn picture(&mut self, page: u32, x: i32, y: i32, w: i32, h: i32, pixels: &[u32], size: (u32, u32)) {
        self.head(3, page, x, y);
        self.numbers(&[exact(w), exact(h), size.0 as i32, size.1 as i32]);
        for pixel in pixels {
            self.data.extend_from_slice(&pixel.to_le_bytes());
        }
    }
}

fn exact(pixels: i32) -> i32 {
    (pixels as i64 * 10_000 / SCALE as i64) as i32
}

/// The page of each line and how far it moves down, the same for each cell.
struct Places {
    lines: Vec<(u32, i32)>,
    boxes: Vec<(u32, i32)>,
}

impl RichTextEditor {
    /// `width` and `height` of the printed part of a page in logical pixels.
    pub(crate) fn pages(&mut self, width: u32, height: u32) -> Vec<u8> {
        let Some(old) = self.printed.take() else {
            let new = self.make_pages(width.clamp(100, 4000), height.clamp(100, 4000));
            self.printed = Some(new.clone());
            return new;
        };
        old
    }

    fn make_pages(&mut self, width: u32, height: u32) -> Vec<u8> {
        let edge = self.edge() as u32;
        let shown = self.text_base.base.w;
        self.text_base.base.w = width + 2 * edge;
        let out = crate::theme::with_scale(SCALE, || {
            let layout = self.build_layout(s(self.text_base.base.w as i32));
            let places = self.places(&layout, s(height as i32));
            self.print(&layout, &places)
        });
        self.text_base.base.w = shown;
        out
    }

    fn places(&self, layout: &Layout, height: i32) -> Places {
        let mut out = Places { lines: Vec::new(), boxes: vec![(0, 0); layout.boxes.len()] };
        let mut page = 0;
        let mut top = layout.lines.first().map_or(0, |l| l.y);
        let mut fresh = true;
        let mut at = 0;
        let mut first_box = 0;
        while at < layout.lines.len() {
            let line = &layout.lines[at];
            let row = self.doc.paras[line.para].cell.map(|c| c.row);
            if row.is_none() {
                if line.y + line.h - top > height && !fresh {
                    page += 1;
                    top = line.y;
                }
                out.lines.push((page, -top));
                fresh = false;
                let breaks = (line.start..line.end).any(|n| self.is_page_break(n));
                if breaks && at + 1 < layout.lines.len() {
                    page += 1;
                    top = layout.lines[at + 1].y;
                    fresh = true;
                }
                at += 1;
                continue;
            }
            let end = at + layout.lines[at..].iter().take_while(|l| self.doc.paras[l.para].cell.map(|c| c.row) == row).count();
            let last_para = layout.lines[end - 1].para;
            let boxes = first_box..first_box + layout.boxes[first_box..].iter().take_while(|b| b.first <= last_para).count();
            first_box = boxes.end;
            let (y, h) = layout.boxes[boxes.clone()].first().map_or((line.y, line.h), |b| (b.y, b.h));
            if y + h - top > height && !fresh {
                page += 1;
                top = y;
            }
            if h <= height {
                out.lines.extend((at..end).map(|_| (page, -top)));
                out.boxes[boxes].fill((page, -top));
            } else {
                // A row that is longer than a page goes on, each cell for itself.
                let mut last = 0;
                let mut lowest = 0;
                let mut cell = None;
                let mut shift = 0;
                for line in &layout.lines[at..end] {
                    let place = self.doc.paras[line.para].cell;
                    if place != cell {
                        cell = place;
                        shift = 0;
                    }
                    let y = line.y - top + shift;
                    if y % height + line.h > height && y % height > 0 {
                        shift += height - y % height;
                    }
                    let y = line.y - top + shift;
                    last = last.max(y / height);
                    lowest = lowest.max(y + line.h);
                    out.lines.push((page + (y / height) as u32, y - y / height * height - line.y));
                }
                // Its lines would stand at wrong places.
                out.boxes[boxes].fill((u32::MAX, 0));
                page += last as u32;
                top = y + h - (lowest - last * height).min(height);
            }
            fresh = false;
            at = end;
        }
        out
    }

    fn is_page_break(&self, at: usize) -> bool {
        self.doc.object(self.doc.styles[at].object).is_some_and(|o| o.kind == librtf::ObjectKind::PageBreak)
    }

    fn print(&self, layout: &Layout, places: &Places) -> Vec<u8> {
        let mut out = Out { data: Vec::new(), pages: 1 };
        let edge = s(self.edge());
        let thin = s(1);
        for (cell, (page, down)) in layout.boxes.iter().zip(&places.boxes).filter(|(_, p)| p.0 != u32::MAX) {
            let (x, y) = (cell.x - edge, cell.y + down);
            if cell.fill != 0 {
                out.rectangle(*page, x, y, cell.w, cell.h, cell.fill);
            }
            if cell.lines {
                out.rectangle(*page, x, y, cell.w + thin, thin, BLACK);
                out.rectangle(*page, x, y + cell.h, cell.w + thin, thin, BLACK);
                out.rectangle(*page, x, y, thin, cell.h, BLACK);
                out.rectangle(*page, x + cell.w, y, thin, cell.h, BLACK);
            }
        }
        for (line, (page, down)) in layout.lines.iter().zip(&places.lines) {
            let top = line.y + down;
            let attr = self.doc.paras[line.para];
            for quote in 0..attr.quote as i32 {
                out.rectangle(*page, attr.indent as i32 * s(24) + quote * s(14), top, s(2), line.h, GREY);
            }
            if !line.marker.is_empty() {
                let (x, size) = self.marker_place(line, &attr);
                let face = super::rich_text_layout::Face { font: 0, thick: false, sloped: false };
                let y = top + line.h - Self::line_height_px(size);
                self.print_letters(&mut out, *page, x - edge, y, size, face, BLACK, &line.marker);
            }
            self.print_line(&mut out, *page, line, top, edge);
        }
        let mut data = out.pages.to_le_bytes().to_vec();
        data.append(&mut out.data);
        data
    }

    fn print_line(&self, out: &mut Out, page: u32, line: &Line, top: i32, edge: i32) {
        let mut at = line.start;
        let mut text = String::new();
        while at < line.end {
            let style = self.doc.styles[at];
            let mut end = self.run_end(at, line.end);
            if self.doc.chars[at] == '\t' || style.image != 0 || style.object != 0 {
                end = at + 1;
            } else if line.stretch > 0 {
                let gap = self.doc.chars[at..end].iter().position(|c| *c == ' ');
                end = gap.map_or(end, |gap| at + gap + 1);
            }
            let x = self.x_in_line(line, at) - edge;
            let width = self.x_in_line(line, end) - edge - x;
            if style.back != 0 {
                out.rectangle(page, x, top, width, line.h, style.back);
            }
            if let Some(image) = self.doc.image(style.image) {
                let (w, h) = self.img_dims(style.image);
                let most = image.pw.max(image.ph).max(1);
                let less = |n: u32| if most > EDGE { (n as u64 * EDGE as u64 / most as u64).max(1) as u32 } else { n };
                let size = (less(image.pw), less(image.ph));
                let y = top + line.h - h - s(1);
                image.with_scaled(size.0, size.1, |pixels| out.picture(page, x, y, w, h, pixels, size));
                at = end;
                continue;
            }
            let ground = if style.back != 0 { style.back } else { WHITE };
            let color = match style.color {
                0 if style.link != 0 => LINK,
                0 => BLACK,
                own if Self::legible_on(own, ground) || style.back != 0 => own,
                _ => BLACK,
            };
            let size = self.style_px(&style);
            let full = self.full_px(&style);
            let mut y = top + line.h - Self::line_height_px(full);
            if style.flags & F_SUB != 0 {
                y += Self::line_height_px(full) - Self::line_height_px(size);
            }
            if let Some(object) = self.doc.object(style.object) {
                if object.kind != librtf::ObjectKind::PageBreak {
                    let face = super::rich_text_layout::Face { font: 0, thick: false, sloped: false };
                    self.print_letters(out, page, x + s(5), y, size, face, color, &Self::object_label(object));
                }
                at = end;
                continue;
            }
            if self.doc.chars[at] != '\t' {
                self.run_text(at, end, &mut text);
                self.print_letters(out, page, x, y, size, self.face(&style), color, &text);
            }
            let thick = (size as i32 / 14).max(1);
            if style.flags & F_UNDER != 0 || style.link != 0 {
                out.rectangle(page, x, y + size as i32 + s(1), width, thick, color);
            }
            if style.flags & F_STRIKE != 0 {
                out.rectangle(page, x, y + size as i32 * 11 / 20, width, thick, color);
            }
            at = end;
        }
    }

    /// `y` is the upper edge of the letters.
    fn print_letters(&self, out: &mut Out, page: u32, x: i32, y: i32, size: u16, face: super::rich_text_layout::Face, color: u32, text: &str) {
        let width = |end: usize| crate::draw::measure_text_ex(text[..end].as_bytes(), face.font, size).0 as i32;
        let flags = face.thick as i32 | (face.sloped as i32) << 1;
        for (at, letter) in text.char_indices().filter(|(_, c)| !c.is_whitespace()) {
            let left = x + if at == 0 { 0 } else { width(at) };
            if (0x1F000..0x20000).contains(&(letter as u32)) {
                // Coloured letters have no outline.
                let (w, h) = (size as u32 * 3 / 2, Self::line_height_px(size) as u32);
                let mut pixels = vec![WHITE; (w * h) as usize];
                let surface = crate::draw::Surface::new(pixels.as_mut_ptr(), w, h);
                let mut bytes = [0; 4];
                crate::draw::draw_text_ex(&surface, 0, 0, color, letter.encode_utf8(&mut bytes).as_bytes(), face.font, size);
                out.picture(page, left, y, w as i32, h as i32, &pixels, (w, h));
                continue;
            }
            out.head(1, page, left, y);
            out.numbers(&[exact(size as i32), face.font as i32, flags, color as i32, letter as i32]);
        }
    }
}
