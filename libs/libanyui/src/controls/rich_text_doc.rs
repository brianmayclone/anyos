//! Document model of the `RichTextEditor`: characters with per-character
//! style, per-paragraph attributes, and conversion from/to plain text.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use librtf::{CellPlace, Item, Marker};

use super::rich_text_img::ImageData;

/// Placeholder character of an inline image.
pub const OBJ_CHAR: char = '\u{FFFC}';

pub const F_BOLD: u8 = 1;
pub const F_ITALIC: u8 = 2;
pub const F_UNDER: u8 = 4;
pub const F_STRIKE: u8 = 8;
/// Raised and lowered letters. Only one of them is set.
pub const F_SUPER: u8 = 16;
pub const F_SUB: u8 = 32;

/// A line break inside of a paragraph.
pub const LINE_BREAK: char = librtf::model::LINE_BREAK;

/// Font family indices. Those from `FONT_NAMED` on are in `Doc::fonts`.
pub const FONT_SANS: u16 = 0;
pub const FONT_MONO: u16 = 1;
pub const FONT_NAMED: u16 = 2;

/// Per-character formatting. `size == 0` and `color == 0` mean "default".
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub flags: u8,
    pub font: u16,
    /// Logical pixel size, 0 = editor default.
    pub size: u8,
    /// The size in half points, for documents that give it. 0 = `size` counts.
    pub half_points: u16,
    /// 1-based index into `Doc::links`, 0 = no link.
    pub link: u16,
    /// 1-based index into `Doc::images` (only on `OBJ_CHAR`), 0 = none.
    pub image: u16,
    /// 1-based index into `Doc::objects` (only on `OBJ_CHAR`), 0 = none.
    pub object: u16,
    /// 0xAARRGGBB, 0 = default text color.
    pub color: u32,
    /// The same for the background, 0 = none.
    pub back: u32,
    /// Formatting of the file without a meaning here, see `Doc::source`.
    pub extra: u32,
}

impl Style {
    pub const DEFAULT: Style = Style {
        flags: 0,
        font: 0,
        size: 0,
        half_points: 0,
        link: 0,
        image: 0,
        object: 0,
        color: 0,
        back: 0,
        extra: 0,
    };
}

/// The kinds of lists in the order of `Para::list`, from 1.
pub const MARKERS: [Marker; 6] = [
    Marker::Bullet,
    Marker::Decimal,
    Marker::LowerLetter,
    Marker::UpperLetter,
    Marker::LowerRoman,
    Marker::UpperRoman,
];

/// Per-paragraph formatting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Para {
    /// 0 left, 1 center, 2 right, 3 both edges.
    pub align: u8,
    /// 0 none, 1 bullet, 2 numbered, 3 a, 4 A, 5 i, 6 I.
    pub list: u8,
    /// Quote nesting level.
    pub quote: u8,
    /// Indent level.
    pub indent: u8,
    /// Paragraph belongs to the signature block.
    pub sig: bool,
    /// A list of the file in `Doc::source`, 0 = the neighbouring items.
    pub list_id: i32,
    /// Measures of documents in twips, in addition to `indent`.
    pub left: i32,
    pub right: i32,
    pub first: i32,
    pub before: i32,
    pub after: i32,
    /// See `librtf::ParaFormat::line`.
    pub line: i32,
    pub line_factor: bool,
    pub extra: u32,
    /// The cell of a table, with the row as index into `Doc::rows`.
    pub cell: Option<CellPlace>,
}

impl Para {
    pub const DEFAULT: Para = Para {
        align: 0,
        list: 0,
        quote: 0,
        indent: 0,
        sig: false,
        list_id: 0,
        left: 0,
        right: 0,
        first: 0,
        before: 0,
        after: 0,
        line: 0,
        line_factor: false,
        extra: 0,
        cell: None,
    };

    /// No alignment/list/quote/indent set (the signature flag is ignored).
    pub fn is_plain(&self) -> bool {
        self.align == 0 && self.list == 0 && self.quote == 0 && self.indent == 0 && self.left == 0
    }

    /// Takes the paragraph out of its list, with the indent of the item.
    pub fn leave_list(&mut self) {
        self.list = 0;
        self.list_id = 0;
        self.indent = 0;
        self.left = 0;
        self.first = 0;
    }

    pub fn item(&self) -> Option<Item> {
        let marker = MARKERS.get((self.list as usize).checked_sub(1)?)?;
        Some(Item { marker: *marker, level: self.indent, list: self.list_id })
    }
}

#[derive(Clone)]
pub struct Doc {
    pub chars: Vec<char>,
    pub styles: Vec<Style>,
    /// One entry per paragraph (`newlines + 1`).
    pub paras: Vec<Para>,
    pub links: Vec<String>,
    /// Images referenced by `Style::image`.
    pub images: Vec<Rc<ImageData>>,
    /// Images available to `cid:` references on HTML import.
    pub resources: Vec<Rc<ImageData>>,
    /// Names of fonts, from `FONT_NAMED` on.
    pub fonts: Vec<String>,
    /// Things of a document that are shown as a box.
    pub objects: Vec<Rc<librtf::Object>>,
    /// Rows of tables. Their numbers have no order.
    pub rows: Rc<Vec<Rc<librtf::Row>>>,
    /// The document that the text came from, without its paragraphs.
    pub source: Rc<librtf::Document>,
}

impl Doc {
    pub fn new() -> Self {
        Doc {
            chars: Vec::new(),
            styles: Vec::new(),
            paras: alloc::vec![Para::DEFAULT],
            links: Vec::new(),
            images: Vec::new(),
            resources: Vec::new(),
            fonts: Vec::new(),
            objects: Vec::new(),
            rows: Rc::new(Vec::new()),
            source: Rc::new(librtf::Document::default()),
        }
    }

    pub fn clear(&mut self) {
        self.chars.clear();
        self.styles.clear();
        self.paras.clear();
        self.paras.push(Para::DEFAULT);
        self.links.clear();
        self.images.clear();
        self.fonts.clear();
        self.objects.clear();
        self.rows = Rc::new(Vec::new());
        self.source = Rc::new(librtf::Document::default());
    }

    /// Number of the font with this name.
    pub fn font_id(&mut self, name: &str) -> u16 {
        if name.is_empty() {
            return FONT_SANS;
        }
        let at = self.fonts.iter().position(|f| f == name).or_else(|| {
            (self.fonts.len() < 60000).then(|| {
                self.fonts.push(String::from(name));
                self.fonts.len() - 1
            })
        });
        at.map_or(FONT_SANS, |at| at as u16 + FONT_NAMED)
    }

    /// The name of a font of the text. The one of the document for `FONT_SANS`,
    /// which is empty if the document names none.
    pub fn font_name(&self, id: u16) -> &str {
        match id {
            FONT_SANS => {
                let fonts = &self.source.fonts;
                fonts.iter().find(|f| f.number == self.source.default_font).map_or("", |f| f.name.as_str())
            }
            FONT_MONO => "JetBrains Mono",
            _ => self.fonts.get((id - FONT_NAMED) as usize).map_or("", String::as_str),
        }
    }

    pub fn object(&self, id: u16) -> Option<&Rc<librtf::Object>> {
        self.objects.get((id as usize).checked_sub(1)?)
    }

    /// Index of the paragraph containing char position `pos`.
    pub fn para_index(&self, pos: usize) -> usize {
        let pos = pos.min(self.chars.len());
        self.chars[..pos].iter().filter(|&&c| c == '\n').count()
    }

    /// Char range `[start, end)` of paragraph `pi` (without the newline).
    pub fn para_range(&self, pi: usize) -> (usize, usize) {
        let mut start = 0usize;
        let mut idx = 0usize;
        while idx < pi {
            match self.chars[start..].iter().position(|&c| c == '\n') {
                Some(off) => start += off + 1,
                None => return (self.chars.len(), self.chars.len()),
            }
            idx += 1;
        }
        let end = self.chars[start..]
            .iter()
            .position(|&c| c == '\n')
            .map(|off| start + off)
            .unwrap_or(self.chars.len());
        (start, end)
    }

    pub fn link_id(&mut self, url: &str) -> u16 {
        if let Some(i) = self.links.iter().position(|l| l == url) {
            return (i + 1) as u16;
        }
        if self.links.len() >= 60000 {
            return 0;
        }
        self.links.push(String::from(url));
        self.links.len() as u16
    }

    pub fn link_url(&self, id: u16) -> &str {
        if id == 0 {
            return "";
        }
        self.links.get(id as usize - 1).map(|s| s.as_str()).unwrap_or("")
    }

    // ── Images ───────────────────────────────────────────────────────

    pub fn image(&self, id: u16) -> Option<&Rc<ImageData>> {
        if id == 0 {
            return None;
        }
        self.images.get(id as usize - 1)
    }

    /// Register `img` (shared, deduplicated by content id); returns its id.
    pub fn import_image(&mut self, img: &Rc<ImageData>) -> u16 {
        if let Some(i) = self.images.iter().position(|x| x.cid == img.cid) {
            return (i + 1) as u16;
        }
        if self.images.len() >= 60000 {
            return 0;
        }
        self.images.push(img.clone());
        self.images.len() as u16
    }

    /// Image ids that are still referenced by the text, in document order.
    pub fn used_images(&self) -> Vec<u16> {
        let mut out: Vec<u16> = Vec::new();
        for (c, st) in self.chars.iter().zip(self.styles.iter()) {
            if *c == OBJ_CHAR && st.image != 0 && !out.contains(&st.image) {
                out.push(st.image);
            }
        }
        out
    }

    /// Copy of the range `[a, b)` as a stand-alone document.
    pub fn slice(&self, a: usize, b: usize) -> Doc {
        let b = b.min(self.chars.len());
        let a = a.min(b);
        let mut d = Doc::new();
        d.chars = self.chars[a..b].to_vec();
        d.styles = self.styles[a..b].to_vec();
        let pa = self.para_index(a);
        let nl = self.chars[a..b].iter().filter(|&&c| c == '\n').count();
        let end = (pa + nl + 1).min(self.paras.len());
        d.paras = self.paras[pa.min(end.saturating_sub(1))..end].to_vec();
        if d.paras.is_empty() {
            d.paras.push(Para::DEFAULT);
        }
        // Whole rows stay a table, a part of a row is text.
        let row = |n: usize| self.paras.get(n).and_then(|p| p.cell).map(|c| c.row);
        let mut n = pa;
        while n < end {
            let same = (n..self.paras.len()).take_while(|k| row(*k) == row(n)).count();
            let begins = if n == pa { a == self.para_range(pa).0 && (n == 0 || row(n - 1) != row(n)) } else { true };
            if !begins || n + same > pa + nl {
                for p in &mut d.paras[n - pa..(n + same).min(end) - pa] {
                    p.cell = None;
                }
            }
            n += same;
        }
        d.rows = self.rows.clone();
        d.links = self.links.clone();
        d.images = self.images.clone();
        d.fonts = self.fonts.clone();
        d.objects = self.objects.clone();
        d.source = self.source.clone();
        d
    }

    /// Insert `frag` at `pos`; returns the number of chars inserted.
    pub fn splice_doc(&mut self, pos: usize, frag: &Doc) -> usize {
        let pos = pos.min(self.chars.len());
        if frag.chars.is_empty() {
            return 0;
        }
        let pi = self.para_index(pos);
        let (ps, pe) = self.para_range(pi);
        let table = self.paras[pi].cell.is_none() && frag.paras.iter().any(|p| p.cell.is_some());
        if table && pos != ps && frag.paras[0].cell.is_some() {
            // A table begins on a line of its own.
            self.chars.insert(pos, '\n');
            self.styles.insert(pos, self.styles[pos - 1]);
            self.styles[pos] = Style { link: 0, image: 0, object: 0, ..self.styles[pos] };
            self.paras.insert(pi + 1, self.paras[pi]);
            return 1 + self.splice_doc(pos + 1, frag);
        }
        let cur_blank = ps == pe && self.paras[pi].is_plain();
        // Lists and kept formatting mean nothing in another document.
        let same_source = Rc::ptr_eq(&self.source, &frag.source);
        let own = |mut p: Para| {
            if !same_source {
                p.list_id = 0;
                p.extra = 0;
            }
            p
        };
        let cell = self.paras[pi].cell;
        // The rows are new ones, also beside those they were copied from.
        let mut rows: Vec<(usize, usize)> = Vec::new();
        let mut place = |p: &Para, all: &mut Rc<Vec<Rc<librtf::Row>>>| {
            let old = p.cell.filter(|_| table)?;
            if rows.last().map(|r| r.0) != Some(old.row) {
                rows.push((old.row, all.len()));
                Rc::make_mut(all).push(frag.rows.get(old.row).cloned().unwrap_or_default());
            }
            Some(CellPlace { row: all.len() - 1, column: old.column })
        };
        let before = self.paras[pi];
        let mut styles: Vec<Style> = Vec::with_capacity(frag.styles.len());
        for st in &frag.styles {
            let mut s = *st;
            if s.link != 0 {
                let url = String::from(frag.link_url(s.link));
                s.link = self.link_id(&url);
            }
            if s.image != 0 {
                s.image = match frag.image(s.image) {
                    Some(img) => {
                        let img = img.clone();
                        self.import_image(&img)
                    }
                    None => 0,
                };
            }
            if s.object != 0 {
                let object = frag.object(s.object).filter(|_| self.objects.len() < 60000).cloned();
                s.object = object.map_or(0, |object| {
                    self.objects.push(object);
                    self.objects.len() as u16
                });
            }
            if s.font >= FONT_NAMED || s.font == FONT_SANS && !same_source {
                s.font = self.font_id(frag.font_name(s.font));
            }
            if !same_source {
                s.extra = 0;
            }
            styles.push(s);
        }
        let n = frag.chars.len();
        self.chars.splice(pos..pos, frag.chars.iter().copied());
        self.styles.splice(pos..pos, styles);
        let nl = frag.chars.iter().filter(|&&c| c == '\n').count();
        let sig = self.paras[pi].sig;
        let first = place(&frag.paras[0], &mut self.rows).or(cell);
        if cur_blank && !frag.paras[0].is_plain() || first != cell {
            self.paras[pi] = Para { sig, cell: first, ..own(frag.paras[0]) };
        }
        for k in 1..=nl {
            let p = frag.paras[k.min(frag.paras.len() - 1)];
            let cell = place(&p, &mut self.rows).or(cell);
            self.paras.insert(pi + k, Para { sig, cell, ..own(p) });
        }
        if table && frag.chars.last() == Some(&'\n') {
            // What stood behind the caret goes on as it was.
            self.paras[pi + nl] = before;
        }
        n
    }

    // ── Signature ────────────────────────────────────────────────────

    /// Remove all signature paragraphs.
    pub fn remove_signature(&mut self) {
        let mut pi = self.paras.len();
        while pi > 0 {
            pi -= 1;
            if !self.paras[pi].sig {
                continue;
            }
            let (s, e) = self.para_range(pi);
            if pi + 1 < self.paras.len() {
                self.chars.drain(s..e + 1);
                self.styles.drain(s..e + 1);
                self.paras.remove(pi);
            } else if pi > 0 {
                self.chars.drain(s - 1..e);
                self.styles.drain(s - 1..e);
                self.paras.remove(pi);
            } else {
                self.chars.clear();
                self.styles.clear();
                self.paras[0] = Para::DEFAULT;
            }
        }
    }

    pub fn has_signature(&self) -> bool {
        self.paras.iter().any(|p| p.sig)
    }

    /// Append `sig` as signature block, preceded by the "-- " separator.
    pub fn append_signature(&mut self, sig: &Doc) {
        self.remove_signature();
        let sep = Para {
            sig: true,
            ..Para::DEFAULT
        };
        self.end_para(Style::DEFAULT);
        self.set_last_para(sep);
        for ch in "-- ".chars() {
            self.push(ch, Style::DEFAULT);
        }
        for (i, p) in sig.paras.iter().enumerate() {
            self.end_para(Style::DEFAULT);
            self.set_last_para(Para { sig: true, ..*p });
            let (s, e) = sig.para_range(i);
            for k in s..e {
                let mut st = sig.styles[k];
                if st.link != 0 {
                    let url = String::from(sig.link_url(st.link));
                    st.link = self.link_id(&url);
                }
                if st.image != 0 {
                    st.image = match sig.image(st.image) {
                        Some(img) => {
                            let img = img.clone();
                            self.import_image(&img)
                        }
                        None => 0,
                    };
                }
                self.push(sig.chars[k], st);
            }
        }
    }

    // ── Builders (used by the importers) ────────────────────────────

    /// Append `ch` to the last paragraph.
    pub(super) fn push(&mut self, ch: char, st: Style) {
        self.chars.push(ch);
        self.styles.push(st);
    }

    /// Finish the last paragraph (adds a newline) and open a new one.
    pub(super) fn end_para(&mut self, st: Style) {
        self.chars.push('\n');
        self.styles.push(st);
        let last = *self.paras.last().unwrap_or(&Para::DEFAULT);
        self.paras.push(last);
    }

    pub(super) fn set_last_para(&mut self, p: Para) {
        if let Some(l) = self.paras.last_mut() {
            *l = p;
        }
    }

    // ── Plain text ───────────────────────────────────────────────────

    /// Replace the document with plain text. Leading `>` markers of a line
    /// become quote levels.
    pub fn set_plain(&mut self, text: &str) {
        self.clear();
        let mut first = true;
        for raw in text.split('\n') {
            if !first {
                self.end_para(Style::DEFAULT);
            }
            first = false;
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let mut rest = line;
            let mut level = 0u8;
            loop {
                let t = rest.trim_start_matches(' ');
                if let Some(r) = t.strip_prefix('>') {
                    level = level.saturating_add(1);
                    rest = r.strip_prefix(' ').unwrap_or(r);
                } else {
                    break;
                }
            }
            let mut p = Para::DEFAULT;
            p.quote = level.min(6);
            self.set_last_para(p);
            for ch in rest.chars() {
                if ch == '\t' {
                    for _ in 0..4 {
                        self.push(' ', Style::DEFAULT);
                    }
                } else if ch != '\r' {
                    self.push(ch, Style::DEFAULT);
                }
            }
        }
    }

    /// Replaces the text with exactly these lines.
    pub fn set_lines(&mut self, text: &str) {
        self.clear();
        self.chars = text.chars().filter(|c| *c != '\r' && *c != OBJ_CHAR).collect();
        self.styles = alloc::vec![Style::DEFAULT; self.chars.len()];
        let lines = self.chars.iter().filter(|c| **c == '\n').count();
        self.paras = alloc::vec![Para::DEFAULT; lines + 1];
    }

    /// The text with nothing added, for text files.
    pub fn lines(&self) -> String {
        self.chars.iter().filter(|c| **c != OBJ_CHAR).map(|c| if *c == LINE_BREAK { '\n' } else { *c }).collect()
    }

    /// Plain-text rendering. `wrap` > 0 wraps lines at that many columns.
    pub fn to_plain(&self, wrap: usize) -> String {
        let mut out = String::new();
        let mut counter = 0u32;
        let mut prev_list = 0u8;
        for pi in 0..self.paras.len() {
            if pi > 0 {
                out.push('\n');
            }
            let p = self.paras[pi];
            let (s, e) = self.para_range(pi);
            let mut prefix = String::new();
            for _ in 0..p.quote {
                prefix.push_str("> ");
            }
            for _ in 0..p.indent {
                prefix.push_str("  ");
            }
            let mut cont = prefix.clone();
            if p.list == 1 {
                prefix.push_str("* ");
                cont.push_str("  ");
            } else if p.list != 0 {
                counter = if prev_list == p.list { counter + 1 } else { 1 };
                let m = format!("{}. ", librtf::list::number_text(MARKERS[p.list as usize - 1], counter as i32));
                for _ in 0..m.len() {
                    cont.push(' ');
                }
                prefix.push_str(&m);
            }
            prev_list = p.list;
            let text: String = self.chars[s..e].iter().filter(|&&c| c != OBJ_CHAR).collect();
            if wrap == 0 {
                out.push_str(&prefix);
                out.push_str(&text);
                continue;
            }
            // Word wrap.
            let mut line = prefix.clone();
            let mut line_has_word = false;
            let mut first_line = true;
            let words: Vec<&str> = text.split(' ').collect();
            for (wi, word) in words.iter().enumerate() {
                let wl = word.chars().count();
                let cur = line.chars().count();
                if line_has_word && cur + 1 + wl > wrap {
                    if first_line {
                        first_line = false;
                    }
                    out.push_str(&line);
                    out.push('\n');
                    line = cont.clone();
                    line_has_word = false;
                }
                if line_has_word {
                    line.push(' ');
                } else if wi > 0 && word.is_empty() {
                    // keep leading spaces of the paragraph intact
                }
                line.push_str(word);
                if !word.is_empty() || wi == 0 {
                    line_has_word = true;
                }
            }
            let _ = first_line;
            out.push_str(&line);
        }
        out
    }
}
