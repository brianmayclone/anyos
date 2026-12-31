//! Lays out the text of the `RichTextEditor`: measures runs, breaks lines and
//! finds the place of a character and the character at a place.

use alloc::string::String;
use alloc::vec::Vec;

use super::rich_text_doc::*;
use super::rich_text_editor::{Layout, Line, RichTextEditor};

impl RichTextEditor {
    // ── Metrics ──────────────────────────────────────────────────────

    /// Perceived brightness (0..255) of an 0xAARRGGBB color.
    pub(super) fn luma(c: u32) -> i32 {
        let (r, g, b) = (((c >> 16) & 0xFF) as i32, ((c >> 8) & 0xFF) as i32, (c & 0xFF) as i32);
        (r * 299 + g * 587 + b * 114) / 1000
    }

    /// False when `fg` would be (nearly) invisible on `bg`, e.g. the black
    /// text of a mail written for a white page shown on the dark editor.
    pub(super) fn legible_on(fg: u32, bg: u32) -> bool {
        (Self::luma(fg) - Self::luma(bg)).abs() >= 64
    }

    pub(super) fn style_px(&self, st: &Style) -> u16 {
        let logical = if st.size == 0 {
            self.base_size()
        } else {
            st.size as u16
        };
        crate::draw::scale_font(logical)
    }

    pub(super) fn style_font(st: &Style) -> u16 {
        if st.font == FONT_MONO {
            4
        } else if st.flags & F_BOLD != 0 {
            1
        } else if st.flags & F_ITALIC != 0 {
            3
        } else {
            0
        }
    }

    /// Physical display size of inline image `id`.
    pub(super) fn img_dims(&self, id: u16) -> (i32, i32) {
        let img = match self.doc.image(id) {
            Some(i) => i,
            None => return (0, 0),
        };
        let max_w = (self.text_base.base.w as i32 - 40).max(40);
        let (mut w, mut h) = (img.dw as i32, img.dh as i32);
        if w > max_w {
            h = (h * max_w / w).max(1);
            w = max_w;
        }
        (crate::theme::scale_i32(w.max(1)), crate::theme::scale_i32(h.max(1)))
    }

    pub(super) fn line_height_px(px: u16) -> i32 {
        px as i32 * 5 / 4 + 1
    }

    /// Pixel width of chars `[a, b)`.
    pub(super) fn measure(&self, a: usize, b: usize) -> i32 {
        let b = b.min(self.doc.chars.len());
        if a >= b {
            return 0;
        }
        let mut total = 0i32;
        let mut i = a;
        let mut buf = String::new();
        while i < b {
            let st = self.doc.styles[i];
            let mut j = i + 1;
            while j < b && self.doc.styles[j] == st {
                j += 1;
            }
            if st.image != 0 {
                total += self.img_dims(st.image).0 * (j - i) as i32;
                i = j;
                continue;
            }
            buf.clear();
            for c in &self.doc.chars[i..j] {
                if *c != OBJ_CHAR {
                    buf.push(*c);
                }
            }
            let (w, _) =
                crate::draw::measure_text_ex(buf.as_bytes(), Self::style_font(&st), self.style_px(&st));
            total += w as i32;
            i = j;
        }
        total
    }

    // ── Layout ───────────────────────────────────────────────────────

    pub(super) fn scale_key() -> u32 {
        crate::theme::scale_i32(1000) as u32
    }

    pub(super) fn ensure_layout(&self) {
        let width = crate::theme::scale_i32(self.text_base.base.w as i32);
        let key = Self::scale_key();
        {
            let l = self.layout.borrow();
            if l.ver == self.ver.get() && l.width == width && l.scale_key == key {
                return;
            }
        }
        let (lines, content_h) = self.build_layout(width);
        let mut l = self.layout.borrow_mut();
        l.ver = self.ver.get();
        l.width = width;
        l.scale_key = key;
        l.lines = lines;
        l.content_h = content_h;
    }

    pub(super) fn para_left(&self, p: &Para) -> i32 {
        let s = crate::theme::scale_i32;
        s(8) + p.indent as i32 * s(24)
            + if p.list != 0 { s(24) } else { 0 }
            + p.quote as i32 * s(14)
    }

    pub(super) fn build_layout(&self, width: i32) -> (Vec<Line>, i32) {
        let s = crate::theme::scale_i32;
        let pad_y = s(6);
        let scroll_room = s(12);
        let mut lines: Vec<Line> = Vec::new();
        let mut y = pad_y;
        let mut num = 0u32;
        let mut prev_list = 0u8;
        let mut prev_indent = 0u8;
        let n_para = self.doc.paras.len();
        let mut ps = 0usize;
        for pi in 0..n_para {
            let pe = self.doc.chars[ps..]
                .iter()
                .position(|&c| c == '\n')
                .map(|o| ps + o)
                .unwrap_or(self.doc.chars.len());
            let attr = self.doc.paras[pi];
            if attr.list == 2 {
                num = if prev_list == 2 && prev_indent == attr.indent {
                    num + 1
                } else {
                    1
                };
            }
            prev_list = attr.list;
            prev_indent = attr.indent;
            let left = self.para_left(&attr);
            let avail = (width - left - s(8) - scroll_room).max(s(40));

            if ps == pe {
                // Empty paragraph: height from the newline's style (or the
                // insertion style for the last paragraph).
                let st = if pe < self.doc.styles.len() {
                    self.doc.styles[pe]
                } else {
                    self.cur_style
                };
                let h = Self::line_height_px(self.style_px(&st));
                lines.push(Line {
                    start: ps,
                    end: pe,
                    para: pi,
                    y,
                    h,
                    x: left,
                    first: true,
                    num,
                });
                y += h;
            } else {
                let mut line_start = ps;
                let mut first = true;
                while line_start < pe {
                    let line_end = self.break_line(line_start, pe, avail);
                    // Visible width without trailing spaces (for alignment).
                    let mut vis_end = line_end;
                    while vis_end > line_start && self.doc.chars[vis_end - 1] == ' ' {
                        vis_end -= 1;
                    }
                    let mut max_px = 0u16;
                    let mut img_h = 0i32;
                    for st in &self.doc.styles[line_start..line_end] {
                        max_px = max_px.max(self.style_px(st));
                        if st.image != 0 {
                            img_h = img_h.max(self.img_dims(st.image).1 + s(2));
                        }
                    }
                    let h = Self::line_height_px(max_px).max(img_h);
                    let mut x = left;
                    if attr.align != 0 {
                        let vw = self.measure(line_start, vis_end);
                        x += if attr.align == 1 {
                            ((avail - vw) / 2).max(0)
                        } else {
                            (avail - vw).max(0)
                        };
                    }
                    lines.push(Line {
                        start: line_start,
                        end: line_end,
                        para: pi,
                        y,
                        h,
                        x,
                        first,
                        num,
                    });
                    y += h;
                    first = false;
                    line_start = line_end;
                }
            }
            ps = pe + 1;
        }
        (lines, y + pad_y)
    }

    /// Greedy word wrap: end (exclusive) of the visual line starting at `start`.
    pub(super) fn break_line(&self, start: usize, pe: usize, avail: i32) -> usize {
        let chars = &self.doc.chars;
        let mut j = start;
        let mut w = 0i32;
        loop {
            if j >= pe {
                return pe;
            }
            let mut t = j;
            while t < pe && chars[t] != ' ' {
                t += 1;
            }
            while t < pe && chars[t] == ' ' {
                t += 1;
            }
            let tw = self.measure(j, t);
            if w + tw <= avail {
                w += tw;
                j = t;
                continue;
            }
            if j == start {
                // Single token wider than the line: break inside it.
                let mut k = j + 1;
                while k < t && self.measure(j, k + 1) <= avail {
                    k += 1;
                }
                return k;
            }
            return j;
        }
    }

    pub(super) fn line_index_of(&self, pos: usize) -> usize {
        let l = self.layout.borrow();
        let mut idx = 0usize;
        for (i, line) in l.lines.iter().enumerate() {
            if line.start <= pos {
                idx = i;
            } else {
                break;
            }
        }
        idx
    }

    pub(super) fn x_in_line(&self, line: &Line, pos: usize) -> i32 {
        line.x + self.measure(line.start, pos.clamp(line.start, line.end))
    }

    pub(super) fn pos_in_line(&self, line: &Line, px: i32) -> usize {
        let rel = px - line.x;
        if rel <= 0 {
            return line.start;
        }
        let mut prev = 0i32;
        for k in line.start + 1..=line.end {
            let w = self.measure(line.start, k);
            if rel < w {
                return if rel < (prev + w) / 2 { k - 1 } else { k };
            }
            prev = w;
        }
        // Soft-wrapped line: don't place the caret after the trailing break.
        let l = self.layout.borrow();
        let is_last_of_para = l
            .lines
            .iter()
            .find(|x| x.start == line.end)
            .map(|nx| nx.para != line.para)
            .unwrap_or(true);
        if !is_last_of_para && line.end > line.start {
            line.end - 1
        } else {
            line.end
        }
    }

    pub(super) fn hit_test(&self, lx: i32, ly: i32) -> usize {
        self.ensure_layout();
        let phys_x = crate::theme::scale_i32(lx);
        let phys_y = crate::theme::scale_i32(ly) + self.scroll_y.get();
        let l = self.layout.borrow();
        if l.lines.is_empty() {
            return 0;
        }
        let mut found = l.lines.len() - 1;
        for (i, line) in l.lines.iter().enumerate() {
            if phys_y < line.y + line.h {
                found = i;
                break;
            }
        }
        let line = l.lines[found].clone();
        drop(l);
        self.pos_in_line(&line, phys_x)
    }

    pub(super) fn max_scroll(&self) -> i32 {
        self.ensure_layout();
        let view = crate::theme::scale_i32(self.text_base.base.h as i32);
        (self.layout.borrow().content_h - view).max(0)
    }

    pub(super) fn ensure_cursor_visible(&self) {
        self.ensure_layout();
        let idx = self.line_index_of(self.cursor);
        let (y, h) = {
            let l = self.layout.borrow();
            match l.lines.get(idx) {
                Some(line) => (line.y, line.h),
                None => return,
            }
        };
        let view = crate::theme::scale_i32(self.text_base.base.h as i32);
        let mut sc = self.scroll_y.get();
        if y < sc {
            sc = y - crate::theme::scale_i32(4);
        } else if y + h > sc + view {
            sc = y + h - view + crate::theme::scale_i32(4);
        }
        self.scroll_y.set(sc.clamp(0, self.max_scroll()));
    }
}
