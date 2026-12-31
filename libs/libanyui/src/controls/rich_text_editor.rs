//! RichTextEditor: WYSIWYG editor with per-character formatting (bold,
//! italic, underline, strike-through, font family, size, color, links) and
//! per-paragraph formatting (alignment, bullet/numbered lists, quote levels,
//! indentation). Exports to HTML and plain text.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::rich_text_doc::*;
use super::rich_text_img::decode_image;
use crate::control::{Control, ControlBase, ControlKind, EventResponse, TextControlBase};

// Property ids for set_prop / get_prop.
pub const PROP_BOLD: u32 = 1;
pub const PROP_ITALIC: u32 = 2;
pub const PROP_UNDERLINE: u32 = 3;
pub const PROP_STRIKE: u32 = 4;
pub const PROP_COLOR: u32 = 5;
pub const PROP_SIZE: u32 = 6;
pub const PROP_FONT: u32 = 7;
pub const PROP_ALIGN: u32 = 8;
pub const PROP_LIST: u32 = 9;
pub const PROP_QUOTE: u32 = 10;
pub const PROP_INDENT: u32 = 11;
pub const PROP_HEIGHT: u32 = 12;

// Edit operations for `edit_op`.
pub const OP_UNDO: u32 = 1;
pub const OP_REDO: u32 = 2;
pub const OP_CLEAR_FORMAT: u32 = 3;
pub const OP_CUT: u32 = 4;
pub const OP_COPY: u32 = 5;
pub const OP_PASTE: u32 = 6;
pub const OP_SELECT_ALL: u32 = 7;
pub const OP_CAN_UNDO: u32 = 8;
pub const OP_CAN_REDO: u32 = 9;
pub const OP_HAS_SELECTION: u32 = 10;

const MAX_UNDO: usize = 60;
const MAX_CHARS: usize = 2_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    None,
    Typing,
    Deleting,
}

struct Snap {
    doc: Doc,
    cursor: usize,
    anchor: usize,
}

#[derive(Clone)]
struct Line {
    start: usize,
    end: usize,
    para: usize,
    /// Physical pixels, content coordinates.
    y: i32,
    h: i32,
    x: i32,
    first: bool,
    num: u32,
}

struct Layout {
    ver: u32,
    width: i32,
    scale_key: u32,
    lines: Vec<Line>,
    content_h: i32,
}

pub struct RichTextEditor {
    pub(crate) text_base: TextControlBase,
    doc: Doc,
    cursor: usize,
    anchor: usize,
    cur_style: Style,
    pub(crate) focused: bool,
    pub(crate) read_only: bool,
    dragging: bool,
    pub(crate) scroll_y: Cell<i32>,
    pref_x: Option<i32>,
    ver: Cell<u32>,
    layout: RefCell<Layout>,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last_kind: EditKind,
}

/// True if clipboard text is clearly an HTML document or fragment.
fn looks_like_html(s: &str) -> bool {
    let t = s.trim();
    if !t.starts_with('<') || !t.ends_with('>') {
        return false;
    }
    let head: String = t.chars().take(40).collect::<String>().to_ascii_lowercase();
    if head.starts_with("<!doctype html")
        || head.starts_with("<html")
        || head.starts_with("<!--startfragment")
        || head.starts_with("<body")
        || head.starts_with("<meta")
    {
        return true;
    }
    let low = t.to_ascii_lowercase();
    ["</p>", "</div>", "</span>", "</b>", "</a>", "</li>", "</td>", "<br>", "<br/>", "<img "]
        .iter()
        .any(|m| low.contains(m))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl RichTextEditor {
    pub fn new(mut text_base: TextControlBase) -> Self {
        if text_base.text_style.font_size == 0 || text_base.text_style.font_size == 13 {
            text_base.text_style.font_size = 14;
        }
        let initial: Vec<u8> = text_base.text.clone();
        let mut ed = Self {
            text_base,
            doc: Doc::new(),
            cursor: 0,
            anchor: 0,
            cur_style: Style::DEFAULT,
            focused: false,
            read_only: false,
            dragging: false,
            scroll_y: Cell::new(0),
            pref_x: None,
            ver: Cell::new(1),
            layout: RefCell::new(Layout {
                ver: 0,
                width: 0,
                scale_key: 0,
                lines: Vec::new(),
                content_h: 0,
            }),
            undo: Vec::new(),
            redo: Vec::new(),
            last_kind: EditKind::None,
        };
        if !initial.is_empty() {
            ed.doc.set_plain(&String::from_utf8_lossy(&initial));
        }
        ed.text_base.text.clear();
        ed
    }

    fn base_size(&self) -> u16 {
        self.text_base.text_style.font_size.max(8)
    }

    fn touch(&mut self) {
        self.ver.set(self.ver.get().wrapping_add(1));
        self.text_base.base.mark_dirty();
    }

    // ── Metrics ──────────────────────────────────────────────────────

    /// Perceived brightness (0..255) of an 0xAARRGGBB color.
    fn luma(c: u32) -> i32 {
        let (r, g, b) = (((c >> 16) & 0xFF) as i32, ((c >> 8) & 0xFF) as i32, (c & 0xFF) as i32);
        (r * 299 + g * 587 + b * 114) / 1000
    }

    /// False when `fg` would be (nearly) invisible on `bg`, e.g. the black
    /// text of a mail written for a white page shown on the dark editor.
    fn legible_on(fg: u32, bg: u32) -> bool {
        (Self::luma(fg) - Self::luma(bg)).abs() >= 64
    }

    fn style_px(&self, st: &Style) -> u16 {
        let logical = if st.size == 0 {
            self.base_size()
        } else {
            st.size as u16
        };
        crate::draw::scale_font(logical)
    }

    fn style_font(st: &Style) -> u16 {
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
    fn img_dims(&self, id: u16) -> (i32, i32) {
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

    fn line_height_px(px: u16) -> i32 {
        px as i32 * 5 / 4 + 1
    }

    /// Pixel width of chars `[a, b)`.
    fn measure(&self, a: usize, b: usize) -> i32 {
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

    fn scale_key() -> u32 {
        crate::theme::scale_i32(1000) as u32
    }

    fn ensure_layout(&self) {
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

    fn para_left(&self, p: &Para) -> i32 {
        let s = crate::theme::scale_i32;
        s(8) + p.indent as i32 * s(24)
            + if p.list != 0 { s(24) } else { 0 }
            + p.quote as i32 * s(14)
    }

    fn build_layout(&self, width: i32) -> (Vec<Line>, i32) {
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
    fn break_line(&self, start: usize, pe: usize, avail: i32) -> usize {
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

    fn line_index_of(&self, pos: usize) -> usize {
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

    fn x_in_line(&self, line: &Line, pos: usize) -> i32 {
        line.x + self.measure(line.start, pos.clamp(line.start, line.end))
    }

    fn pos_in_line(&self, line: &Line, px: i32) -> usize {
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

    fn hit_test(&self, lx: i32, ly: i32) -> usize {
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

    fn max_scroll(&self) -> i32 {
        self.ensure_layout();
        let view = crate::theme::scale_i32(self.text_base.base.h as i32);
        (self.layout.borrow().content_h - view).max(0)
    }

    fn ensure_cursor_visible(&self) {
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

    // ── Selection helpers ────────────────────────────────────────────

    fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    fn sel_range(&self) -> (usize, usize) {
        if self.cursor <= self.anchor {
            (self.cursor, self.anchor)
        } else {
            (self.anchor, self.cursor)
        }
    }

    fn selected_text(&self) -> String {
        let (a, b) = self.sel_range();
        self.doc.chars[a..b].iter().filter(|&&c| c != OBJ_CHAR).collect()
    }

    fn move_cursor(&mut self, pos: usize, extend: bool) {
        self.cursor = pos.min(self.doc.chars.len());
        if !extend {
            self.anchor = self.cursor;
        }
        self.sync_cur_style();
        self.last_kind = EditKind::None;
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
    }

    /// The insertion style follows the character before the caret.
    fn sync_cur_style(&mut self) {
        self.sync_cur_style_inner();
        self.cur_style.image = 0;
    }

    fn sync_cur_style_inner(&mut self) {
        if self.has_selection() {
            let (a, _) = self.sel_range();
            if a < self.doc.styles.len() {
                self.cur_style = self.doc.styles[a];
            }
            return;
        }
        let c = self.cursor;
        if c > 0 && self.doc.chars[c - 1] != '\n' {
            self.cur_style = self.doc.styles[c - 1];
        } else if c < self.doc.chars.len() && self.doc.chars[c] != '\n' {
            self.cur_style = self.doc.styles[c];
        } else if c > 0 || c < self.doc.styles.len() {
            // Empty paragraph: keep its newline style.
            let st = if c < self.doc.styles.len() {
                self.doc.styles[c]
            } else {
                self.doc.styles[c - 1]
            };
            self.cur_style = st;
        }
    }

    // ── Undo / redo ──────────────────────────────────────────────────

    fn snapshot(&mut self, kind: EditKind) {
        if kind != EditKind::None && self.last_kind == kind {
            return;
        }
        self.last_kind = kind;
        if self.doc.chars.len() > 250_000 {
            return;
        }
        self.undo.push(Snap {
            doc: self.doc.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn do_undo(&mut self) -> bool {
        if let Some(s) = self.undo.pop() {
            let cur = Snap {
                doc: core::mem::replace(&mut self.doc, s.doc),
                cursor: self.cursor,
                anchor: self.anchor,
            };
            self.redo.push(cur);
            self.cursor = s.cursor.min(self.doc.chars.len());
            self.anchor = s.anchor.min(self.doc.chars.len());
            self.last_kind = EditKind::None;
            self.after_edit();
            return true;
        }
        false
    }

    fn do_redo(&mut self) -> bool {
        if let Some(s) = self.redo.pop() {
            let cur = Snap {
                doc: core::mem::replace(&mut self.doc, s.doc),
                cursor: self.cursor,
                anchor: self.anchor,
            };
            self.undo.push(cur);
            self.cursor = s.cursor.min(self.doc.chars.len());
            self.anchor = s.anchor.min(self.doc.chars.len());
            self.last_kind = EditKind::None;
            self.after_edit();
            return true;
        }
        false
    }

    fn after_edit(&mut self) {
        self.touch();
        self.sync_cur_style();
        self.ensure_cursor_visible();
    }

    // ── Editing primitives ───────────────────────────────────────────

    fn delete_range(&mut self, a: usize, b: usize) {
        let b = b.min(self.doc.chars.len());
        if a >= b {
            return;
        }
        let nl = self.doc.chars[a..b].iter().filter(|&&c| c == '\n').count();
        let pa = self.doc.para_index(a);
        self.doc.chars.drain(a..b);
        self.doc.styles.drain(a..b);
        if nl > 0 {
            let from = (pa + 1).min(self.doc.paras.len());
            let to = (pa + 1 + nl).min(self.doc.paras.len());
            self.doc.paras.drain(from..to);
        }
        if self.doc.paras.is_empty() {
            self.doc.paras.push(Para::DEFAULT);
        }
    }

    fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (a, b) = self.sel_range();
        self.delete_range(a, b);
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn insert_at_cursor(&mut self, ch: char) {
        if self.doc.chars.len() >= MAX_CHARS {
            return;
        }
        let pos = self.cursor;
        if ch == '\n' {
            let pi = self.doc.para_index(pos);
            let attr = self.doc.paras[pi];
            self.doc.chars.insert(pos, '\n');
            self.doc.styles.insert(pos, self.cur_style);
            self.doc.paras.insert(pi + 1, attr);
        } else {
            self.doc.chars.insert(pos, ch);
            self.doc.styles.insert(pos, self.cur_style);
        }
        self.cursor = pos + 1;
        self.anchor = self.cursor;
    }

    /// Insert plain text (with `\n`) at the caret, replacing the selection.
    pub(crate) fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.snapshot(EditKind::None);
        self.delete_selection();
        for ch in text.chars() {
            match ch {
                '\r' => {}
                '\t' => {
                    for _ in 0..4 {
                        self.insert_at_cursor(' ');
                    }
                }
                OBJ_CHAR => {}
                c => self.insert_at_cursor(c),
            }
        }
        self.pref_x = None;
        self.after_edit();
    }

    /// Insert a rich fragment (copied from an editor or parsed from HTML).
    fn insert_doc(&mut self, frag: &Doc) {
        if frag.chars.is_empty() || self.doc.chars.len() + frag.chars.len() >= MAX_CHARS {
            return;
        }
        self.snapshot(EditKind::None);
        self.delete_selection();
        let n = self.doc.splice_doc(self.cursor, frag);
        self.cursor += n;
        self.anchor = self.cursor;
        self.pref_x = None;
        self.after_edit();
    }

    /// Insert an inline image from an encoded PNG/JPEG/GIF file.
    pub(crate) fn insert_image(&mut self, data: &[u8]) -> bool {
        if self.read_only || data.len() > 12 * 1024 * 1024 {
            return false;
        }
        let img = match decode_image(data.to_vec(), None) {
            Some(i) => Rc::new(i),
            None => return false,
        };
        self.snapshot(EditKind::None);
        self.delete_selection();
        let id = self.doc.import_image(&img);
        if id == 0 {
            return false;
        }
        let pos = self.cursor;
        self.doc.chars.insert(pos, OBJ_CHAR);
        self.doc.styles.insert(pos, Style { image: id, ..Style::DEFAULT });
        self.cursor = pos + 1;
        self.anchor = self.cursor;
        self.pref_x = None;
        self.after_edit();
        true
    }

    /// Make an image available to `cid:` references of later `set_html` calls.
    pub(crate) fn add_resource(&mut self, cid: &str, data: &[u8]) -> bool {
        match decode_image(data.to_vec(), Some(cid)) {
            Some(img) => {
                self.doc.resources.retain(|r| r.cid != img.cid);
                self.doc.resources.push(Rc::new(img));
                true
            }
            None => false,
        }
    }

    /// Images still used by the text: `(content id, mime, data)`.
    pub(crate) fn used_image(&self, n: usize) -> Option<Rc<crate::controls::rich_text_img::ImageData>> {
        let ids = self.doc.used_images();
        let id = *ids.get(n)?;
        self.doc.image(id).cloned()
    }

    pub(crate) fn used_image_count(&self) -> usize {
        self.doc.used_images().len()
    }

    fn type_char(&mut self, ch: char) {
        if ch == OBJ_CHAR {
            return;
        }
        self.snapshot(EditKind::Typing);
        self.delete_selection();
        self.insert_at_cursor(ch);
        self.pref_x = None;
        self.after_edit();
    }

    fn enter(&mut self) {
        let pi = self.doc.para_index(self.cursor);
        let attr = self.doc.paras[pi];
        let (ps, pe) = self.doc.para_range(pi);
        // Enter on an empty list/quote paragraph leaves the list/quote.
        if !self.has_selection() && ps == pe && (attr.list != 0 || attr.quote != 0) {
            self.snapshot(EditKind::None);
            let p = &mut self.doc.paras[pi];
            if p.list != 0 {
                p.list = 0;
                p.indent = 0;
            } else {
                p.quote -= 1;
            }
            self.after_edit();
            return;
        }
        self.snapshot(EditKind::None);
        self.delete_selection();
        self.insert_at_cursor('\n');
        self.pref_x = None;
        self.after_edit();
    }

    fn backspace(&mut self) {
        if self.has_selection() {
            self.snapshot(EditKind::None);
            self.delete_selection();
            self.after_edit();
            return;
        }
        let pi = self.doc.para_index(self.cursor);
        let (ps, _) = self.doc.para_range(pi);
        if self.cursor == ps && !self.doc.paras[pi].is_plain() {
            self.snapshot(EditKind::None);
            let p = &mut self.doc.paras[pi];
            if p.list != 0 {
                p.list = 0;
                p.indent = 0;
            } else if p.quote > 0 {
                p.quote -= 1;
            } else if p.indent > 0 {
                p.indent -= 1;
            } else {
                p.align = 0;
            }
            self.after_edit();
            return;
        }
        if self.cursor == 0 {
            return;
        }
        self.snapshot(EditKind::Deleting);
        let c = self.cursor;
        self.delete_range(c - 1, c);
        self.cursor = c - 1;
        self.anchor = self.cursor;
        self.pref_x = None;
        self.after_edit();
    }

    fn delete_forward(&mut self) {
        if self.has_selection() {
            self.snapshot(EditKind::None);
            self.delete_selection();
            self.after_edit();
            return;
        }
        if self.cursor >= self.doc.chars.len() {
            return;
        }
        self.snapshot(EditKind::Deleting);
        let c = self.cursor;
        self.delete_range(c, c + 1);
        self.pref_x = None;
        self.after_edit();
    }

    fn word_left(&self, pos: usize) -> usize {
        let ch = &self.doc.chars;
        let mut i = pos;
        while i > 0 && !is_word(ch[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(ch[i - 1]) {
            i -= 1;
        }
        i
    }

    fn word_right(&self, pos: usize) -> usize {
        let ch = &self.doc.chars;
        let mut i = pos;
        while i < ch.len() && is_word(ch[i]) {
            i += 1;
        }
        while i < ch.len() && !is_word(ch[i]) {
            i += 1;
        }
        i
    }

    // ── Formatting ───────────────────────────────────────────────────

    fn para_span(&self) -> (usize, usize) {
        let (a, b) = self.sel_range();
        let pa = self.doc.para_index(a);
        let mut pb = self.doc.para_index(b);
        if b > a && b > 0 && self.doc.chars[b - 1] == '\n' && pb > pa {
            pb -= 1;
        }
        (pa, pb)
    }

    pub(crate) fn set_prop(&mut self, prop: u32, val: u32) {
        match prop {
            PROP_BOLD | PROP_ITALIC | PROP_UNDERLINE | PROP_STRIKE | PROP_COLOR | PROP_SIZE
            | PROP_FONT => {
                self.snapshot(EditKind::None);
                let apply = |st: &mut Style| match prop {
                    PROP_BOLD => set_flag(st, F_BOLD, val != 0),
                    PROP_ITALIC => set_flag(st, F_ITALIC, val != 0),
                    PROP_UNDERLINE => set_flag(st, F_UNDER, val != 0),
                    PROP_STRIKE => set_flag(st, F_STRIKE, val != 0),
                    PROP_COLOR => st.color = val,
                    PROP_SIZE => st.size = val.min(200) as u8,
                    _ => st.font = if val == 1 { FONT_MONO } else { FONT_SANS },
                };
                if self.has_selection() {
                    let (a, b) = self.sel_range();
                    for st in &mut self.doc.styles[a..b] {
                        apply(st);
                    }
                }
                apply(&mut self.cur_style);
                // Newline styles define the height of empty paragraphs.
                self.touch();
                self.ensure_cursor_visible();
            }
            PROP_ALIGN | PROP_LIST | PROP_QUOTE | PROP_INDENT => {
                self.snapshot(EditKind::None);
                let (pa, pb) = self.para_span();
                for pi in pa..=pb.min(self.doc.paras.len() - 1) {
                    let p = &mut self.doc.paras[pi];
                    match prop {
                        PROP_ALIGN => p.align = val.min(2) as u8,
                        PROP_LIST => {
                            p.list = val.min(2) as u8;
                            if val == 0 {
                                p.indent = 0;
                            }
                        }
                        PROP_QUOTE => p.quote = val.min(6) as u8,
                        _ => p.indent = val.min(6) as u8,
                    }
                }
                self.touch();
                self.ensure_cursor_visible();
            }
            _ => {}
        }
    }

    pub(crate) fn get_prop(&self, prop: u32) -> i32 {
        match prop {
            PROP_BOLD | PROP_ITALIC | PROP_UNDERLINE | PROP_STRIKE => {
                let flag = match prop {
                    PROP_BOLD => F_BOLD,
                    PROP_ITALIC => F_ITALIC,
                    PROP_UNDERLINE => F_UNDER,
                    _ => F_STRIKE,
                };
                if self.has_selection() {
                    let (a, b) = self.sel_range();
                    let all = self.doc.styles[a..b]
                        .iter()
                        .zip(self.doc.chars[a..b].iter())
                        .filter(|(_, c)| **c != '\n')
                        .all(|(s, _)| s.flags & flag != 0);
                    all as i32
                } else {
                    (self.cur_style.flags & flag != 0) as i32
                }
            }
            PROP_COLOR => self.probe_style().color as i32,
            PROP_SIZE => {
                let s = self.probe_style().size;
                if s == 0 {
                    self.base_size() as i32
                } else {
                    s as i32
                }
            }
            PROP_FONT => self.probe_style().font as i32,
            PROP_ALIGN | PROP_LIST | PROP_QUOTE | PROP_INDENT => {
                let (pa, _) = self.para_span();
                let p = self.doc.paras[pa.min(self.doc.paras.len() - 1)];
                (match prop {
                    PROP_ALIGN => p.align,
                    PROP_LIST => p.list,
                    PROP_QUOTE => p.quote,
                    _ => p.indent,
                }) as i32
            }
            PROP_HEIGHT => {
                self.ensure_layout();
                let scale = crate::theme::scale_i32(100).max(1);
                (self.layout.borrow().content_h * 100 + scale - 1) / scale
            }
            _ => 0,
        }
    }

    fn probe_style(&self) -> Style {
        if self.has_selection() {
            let (a, _) = self.sel_range();
            self.doc.styles[a]
        } else {
            self.cur_style
        }
    }

    /// Link URL at the caret / selection start.
    pub(crate) fn link_at_cursor(&self) -> String {
        let st = if self.has_selection() {
            let (a, _) = self.sel_range();
            self.doc.styles.get(a).copied()
        } else if self.cursor > 0 {
            self.doc.styles.get(self.cursor - 1).copied()
        } else {
            None
        };
        match st {
            Some(s) => String::from(self.doc.link_url(s.link)),
            None => String::new(),
        }
    }

    /// Make the selection a link (empty `url` removes it). Without a
    /// selection the URL is inserted as linked text.
    pub(crate) fn set_link(&mut self, url: &str) {
        self.snapshot(EditKind::None);
        if !self.has_selection() {
            if url.is_empty() {
                // Remove the link from the whole linked run around the caret.
                let c = self.cursor;
                if c > 0 && self.doc.styles[c - 1].link != 0 {
                    let id = self.doc.styles[c - 1].link;
                    let mut a = c;
                    while a > 0 && self.doc.styles[a - 1].link == id {
                        a -= 1;
                    }
                    let mut b = c;
                    while b < self.doc.styles.len() && self.doc.styles[b].link == id {
                        b += 1;
                    }
                    for st in &mut self.doc.styles[a..b] {
                        st.link = 0;
                    }
                }
                self.cur_style.link = 0;
                self.touch();
                return;
            }
            let id = self.doc.link_id(url);
            let saved = self.cur_style;
            self.cur_style.link = id;
            for ch in url.chars() {
                self.insert_at_cursor(ch);
            }
            self.cur_style = saved;
            self.after_edit();
            return;
        }
        let id = if url.is_empty() { 0 } else { self.doc.link_id(url) };
        let (a, b) = self.sel_range();
        for st in &mut self.doc.styles[a..b] {
            st.link = id;
        }
        self.cur_style.link = id;
        self.touch();
    }

    pub(crate) fn clear_format(&mut self) {
        self.snapshot(EditKind::None);
        if self.has_selection() {
            let (a, b) = self.sel_range();
            for st in &mut self.doc.styles[a..b] {
                *st = Style {
                    image: st.image,
                    ..Style::DEFAULT
                };
            }
        }
        self.cur_style = Style::DEFAULT;
        let (pa, pb) = self.para_span();
        if self.has_selection() {
            for pi in pa..=pb.min(self.doc.paras.len() - 1) {
                let sig = self.doc.paras[pi].sig;
                self.doc.paras[pi] = Para { sig, ..Para::DEFAULT };
            }
        }
        self.touch();
    }

    // ── Clipboard ────────────────────────────────────────────────────

    fn copy(&self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (a, b) = self.sel_range();
        let mut plain = self.selected_text();
        if plain.is_empty() {
            // Only images selected: the text item must not be empty.
            plain.push(' ');
        }
        crate::compositor::clipboard_set(plain.as_bytes());
        // The formatted version (images as data: URIs) travels as the HTML
        // companion of the text, so other editors can paste it formatted.
        let html = self.doc.slice(a, b).to_html_ex(self.base_size(), true);
        if html.len() <= 16 * 1024 * 1024 {
            crate::compositor::clipboard_set_html(html.as_bytes());
        }
        true
    }

    fn cut(&mut self) -> bool {
        if self.read_only || !self.has_selection() {
            return false;
        }
        self.copy();
        self.snapshot(EditKind::None);
        self.delete_selection();
        self.after_edit();
        true
    }

    /// Paste: the HTML companion of the clipboard text if there is one,
    /// parsed HTML if the text itself is an HTML document, otherwise plain
    /// text (`plain_only` forces the latter).
    fn paste_ex(&mut self, plain_only: bool) -> bool {
        if self.read_only {
            return false;
        }
        if !plain_only {
            if let Some(h) = crate::compositor::clipboard_get_html() {
                let mut frag = Doc::new();
                frag.set_html(&String::from_utf8_lossy(&h));
                if !frag.chars.is_empty() {
                    self.insert_doc(&frag);
                    return true;
                }
            }
        }
        let s = match crate::compositor::clipboard_get() {
            Some(clip) => String::from_utf8_lossy(&clip).into_owned(),
            None => String::new(),
        };
        if !plain_only && looks_like_html(&s) {
            let mut frag = Doc::new();
            frag.set_html(&s);
            if !frag.chars.is_empty() {
                self.insert_doc(&frag);
                return true;
            }
        }
        if !s.is_empty() {
            self.insert_text(&s);
            return true;
        }
        false
    }

    fn paste(&mut self) -> bool {
        self.paste_ex(false)
    }

    // ── Find / replace ───────────────────────────────────────────────

    fn fold(c: char, case: bool) -> char {
        if case {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    }

    fn match_at(&self, nd: &[char], pos: usize, case: bool) -> bool {
        if pos + nd.len() > self.doc.chars.len() {
            return false;
        }
        nd.iter()
            .enumerate()
            .all(|(k, &c)| Self::fold(self.doc.chars[pos + k], case) == Self::fold(c, case))
    }

    fn needle(text: &str) -> Vec<char> {
        text.chars().filter(|&c| c != '\n' && c != '\r').collect()
    }

    /// First match at or after `from` (forward) or ending at/before `end`
    /// (backward), wrapping around the document.
    fn find_pos(&self, nd: &[char], from: usize, back: bool, case: bool) -> Option<usize> {
        let n = self.doc.chars.len();
        let l = nd.len();
        if l == 0 || l > n {
            return None;
        }
        if !back {
            let from = from.min(n - l + 1);
            for p in (from..=n - l).chain(0..from) {
                if self.match_at(nd, p, case) {
                    return Some(p);
                }
            }
            return None;
        }
        let upper = if from >= l { Some((from - l).min(n - l)) } else { None };
        if let Some(u) = upper {
            for p in (0..=u).rev() {
                if self.match_at(nd, p, case) {
                    return Some(p);
                }
            }
        }
        let lo = upper.map(|u| u + 1).unwrap_or(0);
        for p in (lo..=n - l).rev() {
            if self.match_at(nd, p, case) {
                return Some(p);
            }
        }
        None
    }

    /// Select the next/previous occurrence. `flags`: 1 = match case, 2 = backwards.
    pub(crate) fn find(&mut self, text: &str, flags: u32) -> bool {
        let nd = Self::needle(text);
        let (sa, sb) = self.sel_range();
        let back = flags & 2 != 0;
        let from = if back { sa } else { sb };
        match self.find_pos(&nd, from, back, flags & 1 != 0) {
            Some(p) => {
                self.anchor = p;
                self.cursor = p + nd.len();
                self.last_kind = EditKind::None;
                self.pref_x = None;
                self.sync_cur_style();
                self.ensure_cursor_visible();
                self.text_base.base.mark_dirty();
                true
            }
            None => false,
        }
    }

    pub(crate) fn count_matches(&self, text: &str, flags: u32) -> usize {
        let nd = Self::needle(text);
        let case = flags & 1 != 0;
        let n = self.doc.chars.len();
        if nd.is_empty() || nd.len() > n {
            return 0;
        }
        let mut count = 0;
        let mut p = 0;
        while p + nd.len() <= n {
            if self.match_at(&nd, p, case) {
                count += 1;
                p += nd.len();
            } else {
                p += 1;
            }
        }
        count
    }

    fn replace_range(&mut self, a: usize, b: usize, repl: &[char]) {
        let mut st = self.doc.styles[a];
        st.image = 0;
        self.doc.chars.splice(a..b, repl.iter().copied());
        self.doc.styles.splice(a..b, core::iter::repeat(st).take(repl.len()));
    }

    /// Replace the current match (and select the next one), or all matches.
    /// Returns the number of replacements.
    pub(crate) fn replace(&mut self, text: &str, with: &str, flags: u32, all: bool) -> usize {
        if self.read_only {
            return 0;
        }
        let nd = Self::needle(text);
        if nd.is_empty() {
            return 0;
        }
        let repl = Self::needle(with);
        let case = flags & 1 != 0;
        if all {
            let mut count = 0usize;
            let mut p = 0usize;
            let mut first = true;
            while p + nd.len() <= self.doc.chars.len() {
                if self.match_at(&nd, p, case) {
                    if first {
                        self.snapshot(EditKind::None);
                        first = false;
                    }
                    self.replace_range(p, p + nd.len(), &repl);
                    p += repl.len();
                    count += 1;
                } else {
                    p += 1;
                }
            }
            if count > 0 {
                let n = self.doc.chars.len();
                self.cursor = self.cursor.min(n);
                self.anchor = self.cursor;
                self.after_edit();
            }
            return count;
        }
        let (a, b) = self.sel_range();
        let mut done = 0;
        if b - a == nd.len() && self.match_at(&nd, a, case) {
            self.snapshot(EditKind::None);
            self.replace_range(a, b, &repl);
            self.cursor = a + repl.len();
            self.anchor = self.cursor;
            self.touch();
            done = 1;
        }
        self.find(text, flags & 1);
        done
    }

    // ── Public document API ──────────────────────────────────────────

    pub(crate) fn set_plain(&mut self, text: &str) {
        self.doc.set_plain(text);
        self.reset_after_load();
    }

    pub(crate) fn set_html(&mut self, html: &str) {
        self.doc.set_html(html);
        self.reset_after_load();
    }

    fn reset_after_load(&mut self) {
        self.cursor = 0;
        self.anchor = 0;
        self.cur_style = Style::DEFAULT;
        self.undo.clear();
        self.redo.clear();
        self.last_kind = EditKind::None;
        self.scroll_y.set(0);
        self.touch();
        self.sync_cur_style();
    }

    pub(crate) fn to_html(&self) -> String {
        self.doc.to_html(self.base_size())
    }

    /// HTML with images embedded as `data:` URIs (drafts, signatures).
    pub(crate) fn to_html_embedded(&self) -> String {
        self.doc.to_html_ex(self.base_size(), true)
    }

    pub(crate) fn to_plain(&self, wrap: usize) -> String {
        self.doc.to_plain(wrap)
    }

    pub(crate) fn set_cursor_to_start(&mut self) {
        self.move_cursor(0, false);
    }

    pub(crate) fn set_cursor_to_end(&mut self) {
        let n = self.doc.chars.len();
        self.move_cursor(n, false);
    }

    pub(crate) fn edit_op(&mut self, op: u32) -> i32 {
        match op {
            OP_UNDO => self.do_undo() as i32,
            OP_REDO => self.do_redo() as i32,
            OP_CLEAR_FORMAT => {
                self.clear_format();
                1
            }
            OP_CUT => self.cut() as i32,
            OP_COPY => self.copy() as i32,
            OP_PASTE => self.paste() as i32,
            OP_SELECT_ALL => {
                self.anchor = 0;
                self.cursor = self.doc.chars.len();
                self.text_base.base.mark_dirty();
                1
            }
            OP_CAN_UNDO => !self.undo.is_empty() as i32,
            OP_CAN_REDO => !self.redo.is_empty() as i32,
            OP_HAS_SELECTION => self.has_selection() as i32,
            _ => 0,
        }
    }

    /// Replace the signature block (empty `sig` removes it). `is_html`
    /// selects how `sig` is parsed.
    pub(crate) fn set_signature(&mut self, sig: &str, is_html: bool) {
        self.snapshot(EditKind::None);
        if sig.trim().is_empty() {
            self.doc.remove_signature();
        } else {
            let mut sd = Doc::new();
            if is_html {
                sd.set_html(sig);
            } else {
                sd.set_plain(sig);
            }
            self.doc.append_signature(&sd);
        }
        self.cursor = self.cursor.min(self.doc.chars.len());
        self.anchor = self.anchor.min(self.doc.chars.len());
        self.after_edit();
    }

    pub(crate) fn has_signature(&self) -> bool {
        self.doc.has_signature()
    }

    pub(crate) fn char_count(&self) -> usize {
        self.doc.chars.len()
    }

    fn vertical_move(&mut self, dir: i32, extend: bool) {
        self.ensure_layout();
        let idx = self.line_index_of(self.cursor);
        let (cur_line, target) = {
            let l = self.layout.borrow();
            let t = idx as i32 + dir;
            if t < 0 || t as usize >= l.lines.len() {
                (l.lines.get(idx).cloned(), None)
            } else {
                (l.lines.get(idx).cloned(), Some(l.lines[t as usize].clone()))
            }
        };
        let cur_line = match cur_line {
            Some(l) => l,
            None => return,
        };
        let px = match self.pref_x {
            Some(x) => x,
            None => self.x_in_line(&cur_line, self.cursor),
        };
        match target {
            Some(t) => {
                let pos = self.pos_in_line(&t, px);
                self.move_cursor(pos, extend);
                self.pref_x = Some(px);
            }
            None => {
                let pos = if dir < 0 { 0 } else { self.doc.chars.len() };
                self.move_cursor(pos, extend);
            }
        }
    }
}

fn set_flag(st: &mut Style, flag: u8, on: bool) {
    if on {
        st.flags |= flag;
    } else {
        st.flags &= !flag;
    }
}

impl Control for RichTextEditor {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::RichTextEditor
    }

    fn set_text(&mut self, t: &[u8]) {
        let s = String::from_utf8_lossy(t).into_owned();
        self.set_plain(&s);
    }

    fn set_font_size(&mut self, size: u16) {
        self.text_base.text_style.font_size = size;
        self.touch();
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);
        let tc = crate::theme::colors();
        let bg = if b.color != 0 { b.color } else { tc.input_bg };
        let corner = crate::theme::input_corner();
        let palette =
            crate::controls::chrome::flat_field_palette(bg, b.hovered, self.focused, b.disabled);
        // A colour without substance leaves only the text.
        if !(b.color_set && b.color >> 24 == 0) {
            if self.focused && !b.disabled {
                crate::controls::chrome::draw_focus(surface, x, y, w, h, corner, palette);
            }
            crate::controls::chrome::draw_surface(surface, x, y, w, h, corner, palette);
        }

        self.ensure_layout();
        let clipped = surface.with_clip(x + 2, y + 2, w.saturating_sub(4), h.saturating_sub(4));
        let default_color = if self.text_base.text_style.text_color != 0 {
            self.text_base.text_style.text_color
        } else {
            tc.text
        };
        let sc = self.scroll_y.get().clamp(0, self.max_scroll());
        self.scroll_y.set(sc);
        let layout = self.layout.borrow();
        let sel = if self.has_selection() {
            Some(self.sel_range())
        } else {
            None
        };
        let s = crate::theme::scale_i32;
        let view_h = h as i32;

        for line in layout.lines.iter() {
            let ly = y + line.y - sc;
            if ly + line.h < y || ly > y + view_h {
                continue;
            }
            let attr = self.doc.paras[line.para.min(self.doc.paras.len() - 1)];

            // Quote bars.
            for q in 0..attr.quote as i32 {
                crate::draw::fill_rect(
                    &clipped,
                    x + s(8) + attr.indent as i32 * s(24) + q * s(14),
                    ly,
                    s(2).max(1) as u32,
                    line.h as u32,
                    tc.separator,
                );
            }

            // Selection background.
            if let Some((sa, sb)) = sel {
                let a = sa.max(line.start);
                let bnd = sb.min(line.end);
                let covers_nl = sb > line.end && sa <= line.end;
                if a < bnd || (covers_nl && sa <= line.end) {
                    let x1 = self.x_in_line(line, a.min(line.end));
                    let mut x2 = self.x_in_line(line, bnd.max(a));
                    if covers_nl {
                        x2 += s(5);
                    }
                    if x2 > x1 {
                        crate::draw::fill_rect(
                            &clipped,
                            x + x1,
                            ly,
                            (x2 - x1) as u32,
                            line.h as u32,
                            tc.accent & 0x60FFFFFF,
                        );
                    }
                }
            }

            // List marker.
            if line.first && attr.list != 0 {
                let marker: String = if attr.list == 1 {
                    String::from("\u{2022}")
                } else {
                    alloc::format!("{}.", line.num)
                };
                let px = crate::draw::scale_font(self.base_size());
                let (mw, _) = crate::draw::measure_text_ex(marker.as_bytes(), 0, px);
                crate::draw::draw_text_ex(
                    &clipped,
                    x + line.x - s(8) - mw as i32 - if attr.align != 0 { 0 } else { 0 },
                    ly + (line.h - Self::line_height_px(px)).max(0),
                    default_color,
                    marker.as_bytes(),
                    0,
                    px,
                );
            }

            // Runs.
            let mut cx = line.x;
            let mut i = line.start;
            let mut buf = String::new();
            while i < line.end {
                let st = self.doc.styles[i];
                let mut j = i + 1;
                while j < line.end && self.doc.styles[j] == st {
                    j += 1;
                }
                if st.image != 0 {
                    if let Some(img) = self.doc.image(st.image) {
                        let (iw, ih) = self.img_dims(st.image);
                        for _ in i..j {
                            let iy = ly + line.h - ih - s(1);
                            img.with_scaled(iw as u32, ih as u32, |px| {
                                crate::draw::blit_argb(&clipped, x + cx, iy, iw as u32, ih as u32, px);
                            });
                            cx += iw;
                        }
                    }
                    i = j;
                    continue;
                }
                buf.clear();
                for c in &self.doc.chars[i..j] {
                    if *c != OBJ_CHAR {
                        buf.push(*c);
                    }
                }
                let px = self.style_px(&st);
                let fid = Self::style_font(&st);
                let (rw, _) = crate::draw::measure_text_ex(buf.as_bytes(), fid, px);
                let ry = ly + (line.h - Self::line_height_px(px));
                let color = if st.color != 0 && Self::legible_on(st.color, bg) {
                    st.color
                } else if st.link != 0 {
                    tc.accent
                } else {
                    default_color
                };
                crate::draw::draw_text_ex(&clipped, x + cx, ry, color, buf.as_bytes(), fid, px);
                let thick = (px as i32 / 14).max(1) as u32;
                if st.flags & F_UNDER != 0 || st.link != 0 {
                    crate::draw::fill_rect(&clipped, x + cx, ry + px as i32 + 1, rw, thick, color);
                }
                if st.flags & F_STRIKE != 0 {
                    crate::draw::fill_rect(
                        &clipped,
                        x + cx,
                        ry + px as i32 * 11 / 20,
                        rw,
                        thick,
                        color,
                    );
                }
                cx += rw as i32;
                i = j;
            }
        }

        // Caret.
        if self.focused && !self.read_only && !self.has_selection() {
            let idx = self.line_index_of(self.cursor);
            if let Some(line) = layout.lines.get(idx) {
                let cx = self.x_in_line(line, self.cursor);
                let st = self.cur_style;
                let px = self.style_px(&st);
                let ch = Self::line_height_px(px).min(line.h);
                let cy = y + line.y - sc + (line.h - ch);
                crate::caret::draw(&clipped, x + cx, cy, crate::theme::scale(2), ch as u32, tc.accent);
            }
        }

        // Scrollbar.
        let content_h = layout.content_h;
        if b.hovered && content_h > view_h && view_h > 8 {
            let bar_w = crate::theme::scale(6);
            let bar_x = x + w as i32 - bar_w as i32 - s(2);
            let track_y = y + s(2);
            let track_h = view_h - s(4);
            let thumb_h = ((view_h as i64 * track_h as i64) / content_h as i64)
                .max(s(20) as i64) as i32;
            let max_scroll = (content_h - view_h).max(1);
            let thumb_y = track_y + ((sc as i64 * (track_h - thumb_h) as i64) / max_scroll as i64) as i32;
            crate::draw::fill_rounded_rect(
                &clipped, bar_x, thumb_y, bar_w, thumb_h as u32, bar_w / 2, tc.scrollbar,
            );
        }
    }

    fn is_interactive(&self) -> bool {
        true
    }
    fn has_caret(&self) -> bool {
        !self.read_only
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        let pos = self.hit_test(lx, ly);
        self.dragging = true;
        self.pref_x = None;
        self.move_cursor(pos, false);
        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        if !self.dragging {
            return EventResponse::IGNORED;
        }
        let pos = self.hit_test(lx, ly);
        self.cursor = pos;
        self.last_kind = EditKind::None;
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_mouse_up(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.dragging = false;
        self.sync_cur_style();
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        EventResponse::CONSUMED
    }

    fn handle_double_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        let pos = self.hit_test(lx, ly);
        let n = self.doc.chars.len();
        if n == 0 {
            return EventResponse::CONSUMED;
        }
        let p = pos.min(n - 1);
        let (mut a, mut b) = (p, p);
        if is_word(self.doc.chars[p]) {
            while a > 0 && is_word(self.doc.chars[a - 1]) {
                a -= 1;
            }
            while b < n && is_word(self.doc.chars[b]) {
                b += 1;
            }
        } else {
            b = (p + 1).min(n);
        }
        self.anchor = a;
        self.cursor = b;
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_triple_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        let pos = self.hit_test(lx, ly);
        let pi = self.doc.para_index(pos);
        let (a, b) = self.doc.para_range(pi);
        self.anchor = a;
        self.cursor = b;
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_key_down(&mut self, keycode: u32, char_code: u32, modifiers: u32) -> EventResponse {
        use crate::control::*;
        let shift = modifiers & MOD_SHIFT != 0;
        let ctrl = modifiers & MOD_CTRL != 0;
        const MOD_ALT: u32 = 4;
        let ch_lower = if (b'A' as u32..=b'Z' as u32).contains(&char_code) {
            char_code + 32
        } else {
            char_code
        };

        if ctrl && modifiers & MOD_ALT == 0 {
            match ch_lower {
                x if x == b'a' as u32 => {
                    self.edit_op(OP_SELECT_ALL);
                    return EventResponse::CONSUMED;
                }
                x if x == b'c' as u32 => {
                    self.copy();
                    return EventResponse::CONSUMED;
                }
                x if x == b'x' as u32 => {
                    return if self.cut() {
                        EventResponse::CHANGED
                    } else {
                        EventResponse::CONSUMED
                    };
                }
                x if x == b'v' as u32 => {
                    return if self.paste_ex(shift) {
                        EventResponse::CHANGED
                    } else {
                        EventResponse::CONSUMED
                    };
                }
                x if x == b'z' as u32 => {
                    let ok = if shift { self.do_redo() } else { self.do_undo() };
                    return if ok { EventResponse::CHANGED } else { EventResponse::CONSUMED };
                }
                x if x == b'y' as u32 => {
                    let ok = self.do_redo();
                    return if ok { EventResponse::CHANGED } else { EventResponse::CONSUMED };
                }
                x if x == b'b' as u32 || x == b'i' as u32 || x == b'u' as u32 => {
                    if self.read_only {
                        return EventResponse::CONSUMED;
                    }
                    let prop = if x == b'b' as u32 {
                        PROP_BOLD
                    } else if x == b'i' as u32 {
                        PROP_ITALIC
                    } else {
                        PROP_UNDERLINE
                    };
                    let on = self.get_prop(prop) == 0;
                    self.set_prop(prop, on as u32);
                    return EventResponse::CHANGED;
                }
                _ => {}
            }
        }

        // Navigation keys.
        match keycode {
            KEY_LEFT => {
                let target = if ctrl {
                    self.word_left(self.cursor)
                } else if !shift && self.has_selection() {
                    self.sel_range().0
                } else {
                    self.cursor.saturating_sub(1)
                };
                self.pref_x = None;
                self.move_cursor(target, shift);
                return EventResponse::CONSUMED;
            }
            KEY_RIGHT => {
                let target = if ctrl {
                    self.word_right(self.cursor)
                } else if !shift && self.has_selection() {
                    self.sel_range().1
                } else {
                    (self.cursor + 1).min(self.doc.chars.len())
                };
                self.pref_x = None;
                self.move_cursor(target, shift);
                return EventResponse::CONSUMED;
            }
            // Without a caret, the arrows move the text.
            KEY_UP | KEY_DOWN if self.read_only && !shift => {
                let step = crate::theme::scale_i32(if keycode == KEY_UP { -40 } else { 40 });
                self.scroll_y
                    .set((self.scroll_y.get() + step).clamp(0, self.max_scroll()));
                self.text_base.base.mark_dirty();
                return EventResponse::CONSUMED;
            }
            KEY_UP => {
                self.vertical_move(-1, shift);
                return EventResponse::CONSUMED;
            }
            KEY_DOWN => {
                self.vertical_move(1, shift);
                return EventResponse::CONSUMED;
            }
            KEY_PAGE_UP | KEY_PAGE_DOWN => {
                let view = crate::theme::scale_i32(self.text_base.base.h as i32);
                let d = if keycode == KEY_PAGE_UP { -view } else { view };
                self.scroll_y
                    .set((self.scroll_y.get() + d).clamp(0, self.max_scroll()));
                self.text_base.base.mark_dirty();
                return EventResponse::CONSUMED;
            }
            KEY_HOME | KEY_END => {
                self.ensure_layout();
                let idx = self.line_index_of(self.cursor);
                let line = self.layout.borrow().lines.get(idx).cloned();
                if let Some(line) = line {
                    let target = if ctrl {
                        if keycode == KEY_HOME {
                            0
                        } else {
                            self.doc.chars.len()
                        }
                    } else if keycode == KEY_HOME {
                        line.start
                    } else if self
                        .layout
                        .borrow()
                        .lines
                        .get(idx + 1)
                        .map(|n| n.para == line.para)
                        .unwrap_or(false)
                    {
                        line.end.saturating_sub(1).max(line.start)
                    } else {
                        line.end
                    };
                    self.pref_x = None;
                    self.move_cursor(target, shift);
                }
                return EventResponse::CONSUMED;
            }
            _ => {}
        }

        // Tab goes on to the next control, Escape belongs to the window.
        if self.read_only {
            return if keycode == KEY_ENTER { EventResponse::CONSUMED } else { EventResponse::IGNORED };
        }

        if keycode == KEY_ENTER {
            if modifiers == MOD_CTRL && self.get_event_callback(EVENT_SUBMIT).is_some() {
                return EventResponse::SUBMIT;
            }
            self.enter();
            return EventResponse::CHANGED;
        }
        if keycode == KEY_BACKSPACE {
            self.backspace();
            return EventResponse::CHANGED;
        }
        if keycode == KEY_DELETE {
            self.delete_forward();
            return EventResponse::CHANGED;
        }
        if keycode == KEY_TAB {
            // Tab indents list items; elsewhere it moves focus.
            let (pa, _) = self.para_span();
            let p = self.doc.paras[pa.min(self.doc.paras.len() - 1)];
            if p.list != 0 {
                let ind = if shift {
                    p.indent.saturating_sub(1)
                } else {
                    (p.indent + 1).min(6)
                };
                self.set_prop(PROP_INDENT, ind as u32);
                return EventResponse::CHANGED;
            }
            return EventResponse::IGNORED;
        }

        // Shortcuts that are not ours bubble to the window.
        if ctrl && modifiers & MOD_ALT == 0 && char_code != 0 {
            return EventResponse::IGNORED;
        }

        if char_code >= 0x20 && char_code != 0x7F {
            if let Some(c) = char::from_u32(char_code) {
                if !c.is_control() {
                    self.type_char(c);
                    return EventResponse::CHANGED;
                }
            }
        }
        EventResponse::IGNORED
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let step = crate::theme::scale_i32(40);
        let max = self.max_scroll();
        if max == 0 && self.scroll_y.get() == 0 {
            // Leave the wheel to a view around this one.
            return EventResponse::IGNORED;
        }
        self.scroll_y.set((self.scroll_y.get() - delta * step).clamp(0, max));
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_focus(&mut self) {
        self.focused = true;
        self.text_base.base.focused = true;
        self.text_base.base.mark_dirty();
    }

    fn handle_blur(&mut self) {
        self.focused = false;
        self.text_base.base.focused = false;
        self.dragging = false;
        self.text_base.base.mark_dirty();
    }
}
