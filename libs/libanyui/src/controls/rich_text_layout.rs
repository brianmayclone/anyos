//! Lays out the text of the `RichTextEditor`: measures runs, breaks lines,
//! puts the cells of tables beside each other, and finds the place of a
//! character and the character at a place.

use alloc::string::String;
use alloc::vec::Vec;

use librtf::list::Counter;
use librtf::ObjectKind;

use super::rich_text_doc::*;
use super::rich_text_editor::{Layout, Line, RichTextEditor};
use super::rich_text_rtf::PIXEL;

/// Tab stops without a setting of the paragraph, in twips.
const USUAL_STOP: i32 = 720;
/// Letters of the label of an object.
const LABEL: usize = 40;

/// How a run is drawn: a font of the system, and what no font has.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Face {
    pub font: u16,
    /// Drawn twice, one pixel apart.
    pub thick: bool,
    /// Drawn with a slope.
    pub sloped: bool,
}

/// A cell of a table in physical pixels, as `Line`.
#[derive(Clone)]
pub(super) struct CellBox {
    /// The paragraphs of the cell.
    pub first: usize,
    pub last: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub fill: u32,
    /// Without lines the editor shows faint ones, so that the cell is seen.
    pub lines: bool,
}

/// The part of the page that a paragraph fills.
#[derive(Clone, Copy)]
struct Area {
    x: i32,
    w: i32,
}

pub(super) enum Family {
    Sans,
    Mono,
    Serif,
}

/// The font of the system that comes closest to a name.
pub(super) fn family(name: &str) -> Family {
    let name = name.to_ascii_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|p| name.contains(p));
    if has(&["mono", "courier", "consol", "menlo", "monaco", "typewriter", "terminal", "fixedsys"]) {
        Family::Mono
    } else if has(&["sans"]) {
        Family::Sans
    } else if has(&["garamond", "times", "serif", "georgia", "cambria", "roman", "palatino", "bookman", "century",
        "didot", "baskerville", "minion", "constantia", "charter", "book antiqua"]) {
        Family::Serif
    } else {
        Family::Sans
    }
}

/// Characters of symbol fonts as ones that the fonts of the system have.
pub(super) fn shown(letter: char) -> char {
    match letter as u32 {
        0xF000..=0xF0FF => librtf::list::shown_bullet(letter),
        _ => letter,
    }
}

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

    /// Size of the letters without the change of raised and lowered ones.
    pub(super) fn full_px(&self, st: &Style) -> u16 {
        if st.half_points != 0 {
            // A half point is two thirds of a logical pixel.
            let hundredths = (st.half_points as u32).clamp(8, 1200) * 200 / 3;
            return (hundredths * crate::theme::scale_factor() / 10_000).max(1) as u16;
        }
        let logical = if st.size == 0 {
            self.base_size()
        } else {
            st.size as u16
        };
        crate::draw::scale_font(logical)
    }

    pub(super) fn style_px(&self, st: &Style) -> u16 {
        let full = self.full_px(st);
        if st.flags & (F_SUPER | F_SUB) != 0 { (full * 2 / 3).max(1) } else { full }
    }

    pub(super) fn face(&self, st: &Style) -> Face {
        let (bold, italic) = (st.flags & F_BOLD != 0, st.flags & F_ITALIC != 0);
        let family = if st.font == FONT_MONO || self.plain { Family::Mono } else { family(self.doc.font_name(st.font)) };
        match family {
            Family::Sans if italic => Face { font: 3, thick: bold, sloped: false },
            Family::Sans => Face { font: bold as u16, thick: false, sloped: false },
            Family::Mono => Face { font: 4, thick: bold, sloped: italic },
            Family::Serif => Face { font: 7, thick: bold, sloped: italic },
        }
    }

    /// Physical display size of inline image `id`.
    pub(super) fn img_dims(&self, id: u16) -> (i32, i32) {
        let img = match self.doc.image(id) {
            Some(i) => i,
            None => return (0, 0),
        };
        let edges = if self.document { 2 * self.edge() } else { 40 };
        let max_w = (self.text_base.base.w as i32 - edges).max(40);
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

    /// What the box of an object says.
    pub(super) fn object_label(object: &librtf::Object) -> String {
        let mut label: String = object.label.chars().take(LABEL).map(|c| if c.is_control() { ' ' } else { c }).collect();
        if object.label.chars().nth(LABEL).is_some() {
            label.push('\u{2026}');
        }
        // Marks for an index are as invisible as in other programs.
        if label.is_empty() && !matches!(object.kind, ObjectKind::Field | ObjectKind::PageBreak) {
            label.push('\u{2026}');
        }
        label
    }

    pub(super) fn object_width(&self, st: &Style) -> i32 {
        let Some(object) = self.doc.object(st.object) else { return 0 };
        if object.kind == ObjectKind::PageBreak {
            return 0;
        }
        let label = Self::object_label(object);
        if label.is_empty() {
            return 0;
        }
        let (w, _) = crate::draw::measure_text_ex(label.as_bytes(), 0, self.style_px(st));
        w as i32 + crate::theme::scale_i32(10)
    }

    /// Distance to the next tab stop, both in physical pixels from the edge
    /// where the text of the paragraph begins.
    pub(super) fn tab_width(&self, para: usize, x: i32) -> i32 {
        let twip = |x: i32| crate::theme::scale_i32(x) / PIXEL;
        let p = self.doc.paras.get(para).copied().unwrap_or(Para::DEFAULT);
        let own = self.doc.source.extra(p.extra).iter().filter(|c| c.word == "tx");
        let stops = own.filter_map(|c| c.value).chain((p.first < 0 && p.left > 0).then_some(p.left));
        // The first line of a hanging indent goes on where the others begin.
        let next = stops.map(|stop| twip(stop - p.left)).filter(|stop| *stop > x + 1).min();
        let step = twip(USUAL_STOP).max(1);
        next.unwrap_or_else(|| (x + 1).div_euclid(step) * step + step) - x
    }

    /// Pixel width of the chars `[a, b)` of a paragraph if they begin at `x`.
    pub(super) fn measure(&self, para: usize, x: i32, a: usize, b: usize) -> i32 {
        let b = b.min(self.doc.chars.len());
        if a >= b {
            return 0;
        }
        let mut total = 0i32;
        let mut i = a;
        let mut buf = String::new();
        while i < b {
            let st = self.doc.styles[i];
            if self.doc.chars[i] == '\t' {
                total += self.tab_width(para, x + total);
                i += 1;
                continue;
            }
            let j = self.run_end(i, b);
            if st.image != 0 {
                total += self.img_dims(st.image).0 * (j - i) as i32;
            } else if st.object != 0 {
                total += self.object_width(&st) * (j - i) as i32;
            } else {
                self.run_text(i, j, &mut buf);
                let (w, _) = crate::draw::measure_text_ex(buf.as_bytes(), self.face(&st).font, self.style_px(&st));
                total += w as i32;
            }
            i = j;
        }
        total
    }

    /// End of the letters that are drawn at once.
    pub(super) fn run_end(&self, start: usize, limit: usize) -> usize {
        let st = self.doc.styles[start];
        let mut end = start + 1;
        while end < limit && self.doc.styles[end] == st && self.doc.chars[end] != '\t' {
            end += 1;
        }
        end
    }

    pub(super) fn run_text(&self, a: usize, b: usize, out: &mut String) {
        out.clear();
        out.extend(self.doc.chars[a..b].iter().filter(|c| !matches!(**c, OBJ_CHAR | LINE_BREAK | '\u{ad}')).map(|c| shown(*c)));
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
        let mut new = self.build_layout(width);
        new.ver = self.ver.get();
        *self.layout.borrow_mut() = new;
    }

    /// Space around the text in logical pixels.
    pub(super) fn edge(&self) -> i32 {
        if self.document { 28 } else { 8 }
    }

    pub(super) fn para_left(&self, p: &Para) -> i32 {
        let s = crate::theme::scale_i32;
        // Items without measures of their own stand behind their marker.
        let item = if p.list == 0 {
            p.indent as i32 * 24
        } else if p.left == 0 {
            (p.indent as i32 + 1) * 24
        } else {
            0
        };
        s(item) + s(p.left.max(0)) / PIXEL + p.quote as i32 * s(14)
    }

    pub(super) fn build_layout(&self, width: i32) -> Layout {
        let s = crate::theme::scale_i32;
        let edge = s(self.edge());
        let mut out = Layout {
            ver: 0,
            width,
            scale_key: Self::scale_key(),
            lines: Vec::new(),
            boxes: Vec::new(),
            content_h: 0,
        };
        let mut y = s(self.edge().max(6));
        let area = Area { x: edge, w: width - 2 * edge - if self.document { 0 } else { s(12) } };
        let mut counter = Counter::default();
        let mut start = 0usize;
        let mut pi = 0;
        while pi < self.doc.paras.len() {
            let Some(cell) = self.doc.paras[pi].cell else {
                y = self.layout_paragraph(&mut out, pi, &mut start, y, area, &mut counter);
                pi += 1;
                continue;
            };
            let same = |p: &Para| p.cell.map(|c| c.row) == Some(cell.row);
            let end = pi + self.doc.paras[pi..].iter().take_while(|p| same(p)).count();
            y = self.layout_row(&mut out, pi, end, &mut start, y, area, &mut counter);
            pi = end;
        }
        out.content_h = y + s(self.edge().max(6));
        out
    }

    /// The paragraphs `[pi, end)` are one row. Returns its lower edge.
    fn layout_row(&self, out: &mut Layout, pi: usize, end: usize, start: &mut usize, y: i32, area: Area, counter: &mut Counter) -> i32 {
        let s = crate::theme::scale_i32;
        let number = self.doc.paras[pi].cell.map_or(0, |c| c.row);
        let empty = librtf::Row::default();
        let row = self.doc.rows.get(number).map_or(&empty, |r| &**r);
        let value = |word: &str| row.controls.iter().rev().find(|c| c.word == word).and_then(|c| c.value).unwrap_or(0);
        let from = value("trleft");
        let whole = row.cells.last().map_or(1, |c| c.right - from).max(1);
        let pixels = |twips: i32| {
            // A table that is wider than the window is drawn narrower.
            let real = s(twips) / PIXEL;
            if s(whole) / PIXEL > area.w { (twips as i64 * area.w as i64 / whole as i64) as i32 } else { real }
        };
        let (pad_x, pad_y) = (s(6), s(3));
        let first_box = out.boxes.len();
        let mut lower = y;
        let mut at = pi;
        while at < end {
            let column = self.doc.paras[at].cell.map_or(0, |c| c.column);
            let last = at + self.doc.paras[at..end].iter().take_while(|p| p.cell.map(|c| c.column) == Some(column)).count();
            let edge = |n: usize| row.cells.get(n).map_or((n as i32 + 1) * 2000, |c| c.right - from);
            let left = pixels(if column == 0 { 0 } else { edge(column - 1) });
            let right = pixels(edge(column)).max(left + s(12));
            let inner = Area { x: area.x + left + pad_x, w: (right - left - 2 * pad_x).max(s(8)) };
            let mut below = y + pad_y;
            for para in at..last {
                below = self.layout_paragraph(out, para, start, below, inner, counter);
            }
            lower = lower.max(below + pad_y);
            let controls = row.cells.get(column).map_or(&[][..], |c| c.controls.as_slice());
            let fill = controls.iter().find(|c| c.word == "clcbpat").and_then(|c| c.value);
            out.boxes.push(CellBox {
                first: at,
                last,
                x: area.x + left,
                y,
                w: right - left,
                h: 0,
                fill: fill.and_then(|n| self.doc.source.colors.get(n.max(0) as usize)).copied().unwrap_or(0),
                lines: controls.iter().any(|c| c.word == "brdrs"),
            });
            at = last;
        }
        for cell in &mut out.boxes[first_box..] {
            cell.h = lower - y;
        }
        lower
    }

    /// Adds the lines of a paragraph and returns where the next one begins.
    fn layout_paragraph(&self, out: &mut Layout, pi: usize, start: &mut usize, y: i32, area: Area, counter: &mut Counter) -> i32 {
        let s = crate::theme::scale_i32;
        let ps = *start;
        let rest = &self.doc.chars[ps.min(self.doc.chars.len())..];
        let pe = ps + rest.iter().position(|&c| c == '\n').unwrap_or(rest.len());
        *start = pe + 1;
        let attr = self.doc.paras[pi];
        let marker = counter.next(attr.item(), &self.doc.source.lists);
        let left = area.x + self.para_left(&attr);
        let avail = (area.x + area.w - left - s(attr.right.max(0)) / PIXEL).max(s(40).min(area.w));
        let first_x = if attr.list != 0 { 0 } else { s(attr.first) / PIXEL };
        let first_x = first_x.clamp(area.x - left, avail / 2);
        let spaced = |h: i32| match (attr.line, attr.line_factor) {
            (0, _) => h,
            (line, true) => (h as i64 * line.clamp(60, 2400) as i64 / 240) as i32,
            (line, false) if line < 0 => (s(-line) / PIXEL).max(1),
            (line, false) => h.max(s(line) / PIXEL),
        };
        let mut y = y + s(attr.before) / PIXEL;
        let line = |start, end, y, h, x, marker| Line { start, end, para: pi, y, h, x, left, first: start == ps, marker, stretch: 0, gaps: 0 };
        if ps == pe {
            // Empty paragraph: height from the newline's style (or the
            // insertion style for the last paragraph).
            let st = if pe < self.doc.styles.len() { self.doc.styles[pe] } else { self.cur_style };
            let h = spaced(Self::line_height_px(self.full_px(&st)));
            let x = left + first_x + match attr.align {
                1 => (avail - first_x) / 2,
                2 => avail - first_x,
                _ => 0,
            };
            out.lines.push(line(ps, pe, y, h, x, marker));
            return y + h + s(attr.after) / PIXEL;
        }
        let mut marker = marker;
        let mut line_start = ps;
        while line_start < pe {
            let indent = if line_start == ps { first_x } else { 0 };
            let room = avail - indent;
            let line_end = self.break_line(pi, line_start, pe, indent, avail);
            // Visible width without trailing spaces (for alignment).
            let mut vis_end = line_end;
            while vis_end > line_start && matches!(self.doc.chars[vis_end - 1], ' ' | LINE_BREAK) {
                vis_end -= 1;
            }
            let mut max_px = 0u16;
            let mut img_h = 0i32;
            for st in &self.doc.styles[line_start..line_end] {
                max_px = max_px.max(self.full_px(st));
                if st.image != 0 {
                    img_h = img_h.max(self.img_dims(st.image).1 + s(2));
                }
            }
            let h = spaced(Self::line_height_px(max_px)).max(img_h);
            let mut new = line(line_start, line_end, y, h, left + indent, core::mem::take(&mut marker));
            if attr.align != 0 {
                let free = (room - self.measure(pi, indent, line_start, vis_end)).max(0);
                match attr.align {
                    1 => new.x += free / 2,
                    2 => new.x += free,
                    _ if line_end < pe && self.doc.chars[line_end - 1] != LINE_BREAK => {
                        let text = &self.doc.chars[line_start..vis_end];
                        if !text.contains(&'\t') {
                            new.gaps = text.iter().filter(|c| **c == ' ').count() as i32;
                            new.stretch = if new.gaps > 0 { free } else { 0 };
                        }
                    }
                    _ => {}
                }
            }
            out.lines.push(new);
            y += h;
            line_start = line_end;
        }
        // A break at the very end opens an empty line.
        if self.doc.chars[pe - 1] == LINE_BREAK {
            let h = spaced(Self::line_height_px(self.full_px(&self.doc.styles[pe - 1])));
            out.lines.push(line(pe, pe, y, h, left, String::new()));
            y += h;
        }
        y + s(attr.after) / PIXEL
    }

    /// Greedy word wrap: end (exclusive) of the visual line starting at `start`.
    fn break_line(&self, para: usize, start: usize, pe: usize, x: i32, avail: i32) -> usize {
        let chars = &self.doc.chars;
        let mut j = start;
        let mut w = x;
        loop {
            if j >= pe {
                return pe;
            }
            let mut t = j;
            // A part that is too wide is enough. A word can be as long as a file.
            let (mut next, mut too_wide) = (j + 64, false);
            while t < pe && !matches!(chars[t], ' ' | '\t' | LINE_BREAK) {
                if t == next {
                    too_wide = w + self.measure(para, w, j, t) > avail;
                    if too_wide {
                        break;
                    }
                    next = t + (t - j);
                }
                t += 1;
            }
            let word = t;
            while !too_wide && t < pe && chars[t] == ' ' {
                t += 1;
            }
            // Spaces at the end of a line may stand beyond the edge.
            let mut tw = if too_wide { 0 } else { self.measure(para, w, j, word) };
            let fits = !too_wide && w + tw <= avail;
            if fits && word < pe && chars[word] == LINE_BREAK {
                return word + 1;
            }
            if fits && word < pe && chars[word] == '\t' {
                t = word + 1;
                let tab = self.tab_width(para, w + tw);
                if w + tw + tab > avail && word > start {
                    return word.max(j);
                }
            }
            if fits {
                tw = if t > word { self.measure(para, w, j, t) } else { tw };
                w += tw;
                j = t;
                continue;
            }
            if j == start {
                // Single token wider than the line: break inside it.
                let mut k = j + 1;
                while k < word && x + self.measure(para, x, j, k + 1) <= avail {
                    k += 1;
                }
                return k;
            }
            return j;
        }
    }

    pub(super) fn line_index_of(&self, pos: usize) -> usize {
        let l = self.layout.borrow();
        l.lines.partition_point(|line| line.start <= pos).saturating_sub(1)
    }

    /// Additional space of a line with two straight edges, before `pos`.
    pub(super) fn stretched(&self, line: &Line, pos: usize) -> i32 {
        if line.stretch == 0 {
            return 0;
        }
        let gaps = self.doc.chars[line.start..pos].iter().filter(|c| **c == ' ').count() as i32;
        line.stretch * gaps.min(line.gaps) / line.gaps
    }

    pub(super) fn x_in_line(&self, line: &Line, pos: usize) -> i32 {
        let pos = pos.clamp(line.start, line.end);
        line.x + self.measure(line.para, line.x - line.left, line.start, pos) + self.stretched(line, pos)
    }

    pub(super) fn pos_in_line(&self, line: &Line, px: i32) -> usize {
        if px <= line.x {
            return line.start;
        }
        let mut prev = line.x;
        for k in line.start + 1..=line.end {
            let x = self.x_in_line(line, k);
            if px < x {
                return if px < (prev + x) / 2 { k - 1 } else { k };
            }
            prev = x;
        }
        // Soft-wrapped line: don't place the caret after the trailing break.
        let l = self.layout.borrow();
        let next = l.lines.partition_point(|x| x.start < line.end);
        let goes_on = l.lines.get(next).is_some_and(|n| n.start == line.end && n.para == line.para);
        if goes_on && line.end > line.start {
            line.end - 1
        } else {
            line.end
        }
    }

    pub(super) fn hit_test(&self, lx: i32, ly: i32) -> usize {
        self.ensure_layout();
        self.hit_at(crate::theme::scale_i32(lx), crate::theme::scale_i32(ly) + self.scroll_y.get())
    }

    /// The same in physical pixels of the whole text.
    pub(super) fn hit_at(&self, phys_x: i32, phys_y: i32) -> usize {
        let l = self.layout.borrow();
        if l.lines.is_empty() {
            return 0;
        }
        // Only the lines of the cell under the pointer, or of its row.
        let row = l.boxes.iter().filter(|b| phys_y >= b.y && phys_y < b.y + b.h);
        let cell = row.min_by_key(|b| if phys_x < b.x { b.x - phys_x } else { (phys_x - b.x - b.w).max(0) });
        let paras = cell.map_or(0..usize::MAX, |b| b.first..b.last);
        let from = l.lines.partition_point(|line| line.para < paras.start);
        let to = l.lines.partition_point(|line| line.para < paras.end);
        let lines = &l.lines[from..to.max(from + 1).min(l.lines.len())];
        let line = lines.iter().find(|line| phys_y < line.y + line.h).or(lines.last()).cloned();
        drop(l);
        line.map_or(0, |line| self.pos_in_line(&line, phys_x))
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
        // With the edge of a cell around the line.
        let room = crate::theme::scale_i32(8);
        let view = crate::theme::scale_i32(self.text_base.base.h as i32);
        let mut sc = self.scroll_y.get();
        if y < sc {
            sc = y - room;
        } else if y + h > sc + view {
            sc = y + h - view + room;
        }
        self.scroll_y.set(sc.clamp(0, self.max_scroll()));
    }
}
