//! Draws the text of the `RichTextEditor`.

use alloc::string::String;

use super::rich_text_doc::*;
use super::rich_text_editor::{Line, RichTextEditor};
use super::rich_text_layout::Face;
use crate::draw::Surface;
use crate::theme::scale_i32 as s;

/// Draws text in a font without a bold or italic cut of its own.
fn draw_face(surface: &Surface, x: i32, y: i32, color: u32, text: &[u8], face: Face, size: u16) {
    if text.is_empty() {
        return;
    }
    let draw = |surface: &Surface, x: i32| {
        crate::draw::draw_text_ex(surface, x, y, color, text, face.font, size);
        if face.thick {
            crate::draw::draw_text_ex(surface, x + 1, y, color, text, face.font, size);
        }
    };
    if !face.sloped {
        return draw(surface, x);
    }
    // Bands of the letters, each a little further to the left than the last.
    let (width, _) = crate::draw::measure_text_ex(text, face.font, size);
    let height = RichTextEditor::line_height_px(size) + 2;
    let base = size as i32;
    let slope = 5;
    let mut top = 0;
    while top < height {
        let shift = (base - top).div_euclid(slope);
        let next = (top + 1..height).find(|at| (base - at).div_euclid(slope) != shift).unwrap_or(height);
        draw(&surface.with_clip(x - base, y + top, width + 2 * base as u32, (next - top) as u32), x + shift);
        top = next;
    }
}

impl RichTextEditor {
    pub(super) fn draw(&self, surface: &Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);
        let tc = crate::theme::colors();
        let bg = if b.color != 0 { b.color } else { tc.input_bg };
        if self.document {
            crate::draw::fill_rect(surface, x, y, w, h, bg);
        } else if !(b.color_set && b.color >> 24 == 0) {
            // A colour without substance leaves only the text.
            let corner = crate::theme::input_corner();
            let palette = crate::controls::chrome::flat_field_palette(bg, b.hovered, self.focused, b.disabled);
            if self.focused && !b.disabled {
                crate::controls::chrome::draw_focus(surface, x, y, w, h, corner, palette);
            }
            crate::controls::chrome::draw_surface(surface, x, y, w, h, corner, palette);
        }

        self.ensure_layout();
        let clipped = surface.with_clip(x + 2, y + 2, w.saturating_sub(4), h.saturating_sub(4));
        let default = if self.text_base.text_style.text_color != 0 { self.text_base.text_style.text_color } else { tc.text };
        let scroll = self.scroll_y.get().clamp(0, self.max_scroll());
        self.scroll_y.set(scroll);
        let layout = self.layout.borrow();
        let view = h as i32;
        let seen = |top: i32, height: i32| top + height >= scroll && top <= scroll + view;

        for cell in layout.boxes.iter().filter(|c| seen(c.y, c.h)) {
            let (left, top) = (x + cell.x, y + cell.y - scroll);
            if cell.fill != 0 {
                crate::draw::fill_rect(&clipped, left, top, cell.w as u32, cell.h as u32, cell.fill);
            }
            let line = if cell.lines { tc.text_secondary } else { tc.separator };
            let (wide, high) = (cell.w as u32 + 1, cell.h as u32 + 1);
            crate::draw::fill_rect(&clipped, left, top, wide, 1, line);
            crate::draw::fill_rect(&clipped, left, top + cell.h, wide, 1, line);
            crate::draw::fill_rect(&clipped, left, top, 1, high, line);
            crate::draw::fill_rect(&clipped, left + cell.w, top, 1, high, line);
        }

        let selected = self.has_selection().then(|| self.sel_range());
        let mut boxes = layout.boxes.iter().peekable();
        for line in &layout.lines {
            while boxes.peek().is_some_and(|b| b.last <= line.para) {
                boxes.next();
            }
            if !seen(line.y, line.h) {
                continue;
            }
            let fill = boxes.peek().filter(|b| b.first <= line.para && b.fill != 0).map_or(bg, |b| b.fill);
            let top = y + line.y - scroll;
            let attr = self.doc.paras[line.para.min(self.doc.paras.len() - 1)];
            for quote in 0..attr.quote as i32 {
                let left = x + s(self.edge()) + attr.indent as i32 * s(24) + quote * s(14);
                crate::draw::fill_rect(&clipped, left, top, s(2).max(1) as u32, line.h as u32, tc.separator);
            }
            self.draw_backgrounds(&clipped, line, x, top);
            if let Some((from, to)) = selected {
                self.draw_selection(&clipped, line, x, top, from, to, tc.accent & 0x60FFFFFF);
            }
            self.draw_marker(&clipped, line, &attr, x, top, Self::on(default, fill));
            self.draw_line(&clipped, line, x, top, x + w as i32 - s(self.edge()), default, fill);
        }

        if self.focused && !self.read_only && selected.is_none() {
            if let Some(line) = layout.lines.get(self.line_index_of(self.cursor)) {
                let left = self.x_in_line(line, self.cursor);
                let height = Self::line_height_px(self.full_px(&self.cur_style)).min(line.h);
                let top = y + line.y - scroll + line.h - height;
                crate::caret::draw(&clipped, x + left, top, crate::theme::scale(2), height as u32, tc.accent);
            }
        }

        let content = layout.content_h;
        if b.hovered && content > view && view > 8 {
            let bar = crate::theme::scale(6);
            let left = x + w as i32 - bar as i32 - s(2);
            let track = view - s(4);
            let thumb = ((view as i64 * track as i64) / content as i64).max(s(20) as i64) as i32;
            let most = (content - view).max(1);
            let top = y + s(2) + ((scroll as i64 * (track - thumb) as i64) / most as i64) as i32;
            crate::draw::fill_rounded_rect(&clipped, left, top, bar, thumb as u32, bar / 2, tc.scrollbar);
        }
    }

    /// `color`, or black or white if it cannot be read on `ground`.
    fn on(color: u32, ground: u32) -> u32 {
        if Self::legible_on(color, ground) {
            color
        } else if Self::luma(ground) > 127 {
            0xFF00_0000
        } else {
            0xFFFF_FFFF
        }
    }

    fn draw_backgrounds(&self, surface: &Surface, line: &Line, x: i32, top: i32) {
        let mut at = line.start;
        while at < line.end {
            let back = self.doc.styles[at].back;
            let end = at + self.doc.styles[at..line.end].iter().take_while(|s| s.back == back).count();
            if back != 0 {
                let (left, right) = (self.x_in_line(line, at), self.x_in_line(line, end));
                crate::draw::fill_rect(surface, x + left, top, (right - left).max(0) as u32, line.h as u32, back);
            }
            at = end;
        }
    }

    fn draw_selection(&self, surface: &Surface, line: &Line, x: i32, top: i32, from: usize, to: usize, color: u32) {
        let start = from.max(line.start);
        let covers_end = to > line.end && from <= line.end;
        if start >= to.min(line.end) && !covers_end {
            return;
        }
        let left = self.x_in_line(line, start.min(line.end));
        let mut right = self.x_in_line(line, to.min(line.end).max(start));
        if covers_end {
            right += s(5);
        }
        if right > left {
            crate::draw::fill_rect(surface, x + left, top, (right - left) as u32, line.h as u32, color);
        }
    }

    /// Where a marker begins and in which size it is drawn.
    pub(super) fn marker_place(&self, line: &Line, attr: &Para) -> (i32, u16) {
        let style = self.doc.styles.get(line.start).copied().unwrap_or(self.cur_style);
        let size = self.full_px(&style);
        let hanging = attr.left > 0 && attr.first < 0 && attr.align == 0;
        if hanging {
            return (line.left + s(attr.first) / super::rich_text_rtf::PIXEL, size);
        }
        let (width, _) = crate::draw::measure_text_ex(line.marker.as_bytes(), 0, size);
        (line.x - s(8) - width as i32, size)
    }

    fn draw_marker(&self, surface: &Surface, line: &Line, attr: &Para, x: i32, top: i32, color: u32) {
        if line.marker.is_empty() {
            return;
        }
        let (left, size) = self.marker_place(line, attr);
        let y = top + (line.h - Self::line_height_px(size)).max(0);
        crate::draw::draw_text_ex(surface, x + left, y, color, line.marker.as_bytes(), 0, size);
    }

    /// `edge` is the right side of the page.
    fn draw_line(&self, surface: &Surface, line: &Line, x: i32, top: i32, edge: i32, default: u32, bg: u32) {
        let tc = crate::theme::colors();
        let mut left = line.x;
        let mut at = line.start;
        let mut text = String::new();
        while at < line.end {
            let style = self.doc.styles[at];
            let mut end = self.run_end(at, line.end);
            if self.doc.chars[at] == '\t' {
                end = at + 1;
            } else if line.stretch > 0 {
                // Words with straight edges are drawn one by one.
                let gap = self.doc.chars[at..end].iter().position(|c| *c == ' ');
                end = gap.map_or(end, |gap| at + gap + 1);
            }
            let ground = if style.back != 0 { style.back } else { bg };
            let color = if style.color != 0 && Self::legible_on(style.color, ground) {
                style.color
            } else {
                Self::on(if style.link != 0 { tc.accent } else { default }, ground)
            };
            if style.image != 0 {
                if let Some(image) = self.doc.image(style.image) {
                    let (width, height) = self.img_dims(style.image);
                    let y = top + line.h - height - s(1);
                    for _ in at..end {
                        image.with_scaled(width as u32, height as u32, |pixels| {
                            crate::draw::blit_argb(surface, x + left, y, width as u32, height as u32, pixels);
                        });
                        left += width;
                    }
                }
                at = end;
                continue;
            }
            if style.object != 0 {
                for _ in at..end {
                    left += self.draw_object(surface, &style, line, x, left, top, edge);
                }
                at = end;
                continue;
            }
            let size = self.style_px(&style);
            let full = self.full_px(&style);
            let mut y = top + line.h - Self::line_height_px(full);
            if style.flags & F_SUB != 0 {
                y += Self::line_height_px(full) - Self::line_height_px(size);
            }
            let width = if self.doc.chars[at] == '\t' {
                self.tab_width(line.para, left - line.left)
            } else {
                self.run_text(at, end, &mut text);
                let face = self.face(&style);
                draw_face(surface, x + left, y, color, text.as_bytes(), face, size);
                let (width, _) = crate::draw::measure_text_ex(text.as_bytes(), face.font, size);
                width as i32 + self.stretched(line, end) - self.stretched(line, at)
            };
            let thick = (size as i32 / 14).max(1) as u32;
            if style.flags & F_UNDER != 0 || style.link != 0 {
                crate::draw::fill_rect(surface, x + left, y + size as i32 + 1, width as u32, thick, color);
            }
            if style.flags & F_STRIKE != 0 {
                crate::draw::fill_rect(surface, x + left, y + size as i32 * 11 / 20, width as u32, thick, color);
            }
            left += width;
            at = end;
        }
    }

    /// Returns the width of the box.
    fn draw_object(&self, surface: &Surface, style: &Style, line: &Line, x: i32, left: i32, top: i32, edge: i32) -> i32 {
        let Some(object) = self.doc.object(style.object) else { return 0 };
        let tc = crate::theme::colors();
        let width = self.object_width(style);
        if object.kind == librtf::ObjectKind::PageBreak {
            // A line from here to the edge of the page, above the text.
            let (dash, gap) = (s(6), s(4));
            let mut at = x + left;
            while at < edge {
                crate::draw::fill_rect(surface, at, top, dash.min(edge - at) as u32, 1, tc.text_secondary);
                at += dash + gap;
            }
        } else if width > 0 {
            let size = self.style_px(style);
            let height = Self::line_height_px(size);
            let y = top + line.h - height;
            crate::draw::draw_rounded_border(surface, x + left + 1, y, width as u32 - 2, height as u32, s(3) as u32, tc.separator);
            let label = Self::object_label(object);
            crate::draw::draw_text_ex(surface, x + left + s(5), y, tc.text_secondary, label.as_bytes(), 0, size);
        }
        width
    }
}
