//! RichTextEditor: WYSIWYG editor with per-character formatting (bold,
//! italic, underline, strike-through, font family, size, color, links) and
//! per-paragraph formatting (alignment, bullet/numbered lists, quote levels,
//! indentation). Exports to HTML and plain text.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::rich_text_doc::*;
use super::rich_text_layout::CellBox;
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
/// 0 a message, 1 a formatted document, 2 a text file.
pub const PROP_DOCUMENT: u32 = 13;
pub const PROP_BACKGROUND: u32 = 14;
pub const PROP_HALF_POINTS: u32 = 15;
pub const PROP_SUPER: u32 = 16;
pub const PROP_SUB: u32 = 17;
/// Height of the lines in 240ths, 0 = usual.
pub const PROP_LINE: u32 = 18;
/// Space around paragraphs in twips.
pub const PROP_BEFORE: u32 = 19;
pub const PROP_AFTER: u32 = 20;
/// 1 with the caret in a table.
pub const PROP_IN_TABLE: u32 = 21;
/// Words of the text or, with a selection, of that.
pub const PROP_WORDS: u32 = 22;
pub const PROP_LETTERS: u32 = 23;
/// Another number after each change.
pub const PROP_VERSION: u32 = 24;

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
pub const OP_ADD_ROW: u32 = 11;
pub const OP_DELETE_ROW: u32 = 12;
pub const OP_DELETE_TABLE: u32 = 13;
pub const OP_PASTE_PLAIN: u32 = 14;
pub const OP_PAGE_BREAK: u32 = 15;

/// Characters that the undo steps of a document hold together, at least one.
const UNDO_CHARS: usize = 6_000_000;
const MAX_UNDO: usize = 60;
pub(super) const MAX_CHARS: usize = 2_000_000;

/// Pictures in documents become no wider than this.
const PAGE_WIDTH: u32 = 600;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EditKind {
    None,
    Typing,
    Deleting,
}

pub(super) struct Snap {
    doc: Doc,
    cursor: usize,
    anchor: usize,
}

#[derive(Clone)]
pub(super) struct Line {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) para: usize,
    /// Physical pixels, content coordinates.
    pub(super) y: i32,
    pub(super) h: i32,
    pub(super) x: i32,
    /// Where the lines of the paragraph begin without its first indent.
    pub(super) left: i32,
    pub(super) first: bool,
    /// What a list puts in front of the text.
    pub(super) marker: String,
    /// Space to share between the first gaps of a line with straight edges.
    pub(super) stretch: i32,
    pub(super) gaps: i32,
}

pub(super) struct Layout {
    pub(super) ver: u32,
    pub(super) width: i32,
    pub(super) scale_key: u32,
    pub(super) lines: Vec<Line>,
    pub(super) boxes: Vec<CellBox>,
    pub(super) content_h: i32,
}

pub struct RichTextEditor {
    pub(crate) text_base: TextControlBase,
    pub(super) doc: Doc,
    pub(super) cursor: usize,
    pub(super) anchor: usize,
    pub(super) cur_style: Style,
    pub(crate) focused: bool,
    pub(crate) read_only: bool,
    pub(super) dragging: bool,
    pub(crate) scroll_y: Cell<i32>,
    pub(super) pref_x: Option<i32>,
    pub(super) ver: Cell<u32>,
    pub(super) layout: RefCell<Layout>,
    pub(super) undo: Vec<Snap>,
    pub(super) redo: Vec<Snap>,
    pub(super) last_kind: EditKind,
    /// Edits a file and no message, with its tabs and measures.
    pub(super) document: bool,
    /// Edits a text file, so nothing can be formatted.
    pub(super) plain: bool,
    /// What this editor copied last, as the clipboard has it and in full.
    copied: RefCell<Option<(Vec<u8>, Doc)>>,
    /// The pages between the two calls that ask for size and content.
    pub(super) printed: Option<Vec<u8>>,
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
                boxes: Vec::new(),
                content_h: 0,
            }),
            undo: Vec::new(),
            redo: Vec::new(),
            last_kind: EditKind::None,
            document: false,
            plain: false,
            copied: RefCell::new(None),
            printed: None,
        };
        if !initial.is_empty() {
            ed.doc.set_plain(&String::from_utf8_lossy(&initial));
        }
        ed.text_base.text.clear();
        ed
    }

    pub(super) fn base_size(&self) -> u16 {
        self.text_base.text_style.font_size.max(8)
    }

    pub(super) fn touch(&mut self) {
        self.ver.set(self.ver.get().wrapping_add(1));
        self.text_base.base.mark_dirty();
    }

    // ── Selection helpers ────────────────────────────────────────────

    pub(super) fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    pub(super) fn sel_range(&self) -> (usize, usize) {
        if self.cursor <= self.anchor {
            (self.cursor, self.anchor)
        } else {
            (self.anchor, self.cursor)
        }
    }

    pub(crate) fn selected_text(&self) -> String {
        let (a, b) = self.sel_range();
        self.doc.chars[a..b].iter().filter(|&&c| c != OBJ_CHAR).collect()
    }

    pub(super) fn move_cursor(&mut self, pos: usize, extend: bool) {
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
    pub(super) fn sync_cur_style(&mut self) {
        self.sync_cur_style_inner();
        self.cur_style.image = 0;
        self.cur_style.object = 0;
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

    pub(super) fn snapshot(&mut self, kind: EditKind) {
        if kind != EditKind::None && self.last_kind == kind {
            return;
        }
        self.last_kind = kind;
        if self.doc.chars.len() > 250_000 && !self.document {
            return;
        }
        self.undo.push(Snap {
            doc: self.doc.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        let mut held: usize = self.undo.iter().map(|s| s.doc.chars.len()).sum();
        while self.undo.len() > MAX_UNDO || self.undo.len() > 1 && held > UNDO_CHARS {
            held -= self.undo.remove(0).doc.chars.len();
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

    pub(super) fn after_edit(&mut self) {
        self.touch();
        self.sync_cur_style();
        self.ensure_cursor_visible();
    }

    // ── Editing primitives ───────────────────────────────────────────

    pub(super) fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (a, b) = self.sel_range();
        self.delete_range(a, b);
        self.cursor = a;
        self.anchor = a;
        true
    }

    pub(super) fn insert_at_cursor(&mut self, ch: char) {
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
                '\t' if !self.document => {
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
            Some(mut i) => {
                if self.document && i.dw > PAGE_WIDTH {
                    i.dh = (i.dh * PAGE_WIDTH / i.dw).max(1);
                    i.dw = PAGE_WIDTH;
                }
                Rc::new(i)
            }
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
                p.leave_list();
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
                p.leave_list();
            } else if p.quote > 0 {
                p.quote -= 1;
            } else if p.indent > 0 {
                p.indent -= 1;
            } else if p.left > 0 {
                p.left = (p.left - super::rich_text_format::STEP).max(0);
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
        let part = self.doc.slice(a, b);
        let html = part.to_html_ex(self.base_size(), true);
        if html.len() <= 16 * 1024 * 1024 {
            crate::compositor::clipboard_set_html(html.as_bytes());
        }
        if self.document {
            *self.copied.borrow_mut() = Some((plain.into_bytes(), part));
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
        let plain_only = plain_only || self.plain;
        if !plain_only {
            let clip = crate::compositor::clipboard_get();
            let own = self.copied.borrow().as_ref().filter(|(text, _)| clip.as_deref() == Some(text)).map(|(_, part)| part.clone());
            if let Some(own) = own {
                self.insert_doc(&own);
                return true;
            }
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

    /// Select the next/previous occurrence. `flags`: 1 = match case,
    /// 2 = backwards, 4 = the selection itself counts too.
    pub(crate) fn find(&mut self, text: &str, flags: u32) -> bool {
        let nd = Self::needle(text);
        let (sa, sb) = self.sel_range();
        let back = flags & 2 != 0;
        let from = if back || flags & 4 != 0 { sa } else { sb };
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
        st.object = 0;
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

    /// Text of a file with its tabs and all of its lines.
    pub(crate) fn set_lines(&mut self, text: &str) -> bool {
        if text.chars().take(MAX_CHARS + 1).count() > MAX_CHARS {
            return false;
        }
        self.doc.set_lines(text);
        self.reset_after_load();
        true
    }

    pub(crate) fn lines(&self) -> String {
        self.doc.lines()
    }

    pub(crate) fn set_rtf(&mut self, data: &[u8]) -> Result<librtf::Losses, librtf::Error> {
        let losses = self.doc.set_rtf(data)?;
        self.reset_after_load();
        Ok(losses)
    }

    pub(crate) fn to_rtf(&self) -> Vec<u8> {
        self.doc.to_rtf(self.base_size())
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
            OP_PASTE_PLAIN => self.paste_ex(true) as i32,
            OP_ADD_ROW => self.add_row() as i32,
            OP_DELETE_ROW => self.delete_rows(false) as i32,
            OP_DELETE_TABLE => self.delete_rows(true) as i32,
            OP_PAGE_BREAK => self.insert_page_break() as i32,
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
        self.draw(surface, ax, ay);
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
                    if self.read_only || self.plain {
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
            if self.document && !self.plain && shift {
                self.type_char(LINE_BREAK);
            } else {
                self.enter();
            }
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
            // Tab goes to the next cell of a table and indents list items.
            // Elsewhere it writes a tab or moves the focus.
            if self.in_table() {
                self.next_cell(shift);
                return EventResponse::CHANGED;
            }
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
            if self.document && !shift && !ctrl {
                self.type_char('\t');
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
