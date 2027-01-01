// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reads the text of a file. The state of the formatting follows the groups,
//! tables are in `table.rs`, things inside the text in `inline.rs`.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::codepage;
use crate::model::*;
use crate::prolog;
use crate::token::{Groups, Token, Tokens};
use crate::words;

const LARGEST: usize = 64 << 20;
pub(crate) const MOST_PARAGRAPHS: usize = 200_000;
const MOST_RUNS: usize = 1_000_000;
const MOST_EXTRAS: usize = 50_000;
const LONGEST_EXTRA: usize = 96;
/// Kept words in memory, those of rows and those of `extras` for themselves.
pub(crate) const MOST_STORED: usize = 1_000_000;
/// Kept words that `write` puts out, each time that they are used.
const MOST_WRITTEN: usize = 8_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotRtf,
    TooLarge,
}

pub fn looks_like_rtf(data: &[u8]) -> bool {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    data.trim_ascii_start().starts_with(b"{\\rtf")
}

pub fn read(data: &[u8]) -> Result<Document, Error> {
    read_as(data, false)
}

/// Also takes apart what `read` only keeps or has to drop: styles, sections and
/// bookmarks. Tables of contents and the like become the text that they show.
pub fn read_whole(data: &[u8]) -> Result<Document, Error> {
    read_as(data, true)
}

/// The content of a kept group, such as a header or a note, in the manner of
/// `read_whole`. Fonts, colours and lists are those of `document`.
pub fn read_part(document: &Document, group: &[u8]) -> Result<Document, Error> {
    let groups = Groups::new(group).ok_or(Error::TooLarge)?;
    let mut reader = Reader::new(group, &groups, true);
    reader.document.codepage = document.codepage;
    reader.document.default_font = document.default_font;
    reader.document.fonts = document.fonts.clone();
    reader.document.colors = document.colors.clone();
    reader.document.lists = document.lists.clone();
    reader.document.sheet = document.sheet.clone();
    reader.document.extras = document.extras.clone();
    reader.by_style = document.by_style;
    reader.know_fonts();
    reader.prolog = false;
    reader.run();
    if reader.too_large { Err(Error::TooLarge) } else { Ok(reader.document) }
}

fn read_as(data: &[u8], whole: bool) -> Result<Document, Error> {
    if !looks_like_rtf(data) {
        return Err(Error::NotRtf);
    }
    if data.len() > LARGEST {
        return Err(Error::TooLarge);
    }
    let groups = Groups::new(data).ok_or(Error::TooLarge)?;
    let mut reader = Reader::new(data, &groups, whole);
    // Its name comes only after the styles.
    let head = &data[..data.len().min(4 << 20)];
    let name = b"\\generator LibreOffice";
    reader.by_style = whole && head.windows(name.len()).any(|w| w == name);
    if !groups.sound {
        reader.document.losses.add(Losses::DAMAGED);
    }
    reader.run();
    if reader.too_large { Err(Error::TooLarge) } else { Ok(reader.document) }
}

/// What the words about borders belong to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Target {
    Character,
    Paragraph,
    Row,
    Cell,
}

#[derive(Clone, Copy)]
pub(crate) struct State {
    pub style: Style,
    pub page: u16,
    pub format: ParaFormat,
    pub in_table: bool,
    pub target: Target,
    /// Number and level of a list, `None` without one.
    pub list: Option<i32>,
    pub level: u8,
    /// Marker of a list in the notation before Word 97.
    pub old_list: Option<Marker>,
    pub has_indent: bool,
    /// Characters that follow `\u` for old programs.
    fallback: usize,
}

pub(crate) struct Reader<'a> {
    pub data: &'a [u8],
    pub groups: &'a Groups,
    pub document: Document,
    /// See `read_whole`.
    pub whole: bool,
    pub state: State,
    stack: Vec<State>,
    text: String,
    text_style: Style,
    pub runs: Vec<Run>,
    run_count: usize,
    extras: BTreeMap<Vec<Control>, u32>,
    links: BTreeMap<String, u32>,
    pub fonts: BTreeMap<i32, (u16, u16)>,
    /// The words before the first paragraph describe the document.
    prolog: bool,
    skip: usize,
    high: Option<u16>,
    /// A group that is read in another form.
    pub ignored: Option<usize>,
    pub table: crate::table::Building,
    pub note: Vec<u8>,
    /// Applies to the group that opens next.
    pub pending_link: Option<u32>,
    /// The program that wrote the file names styles instead of repeating them.
    pub by_style: bool,
    sections: usize,
    new_page: bool,
    pub too_large: bool,
    /// Words in the descriptions of rows.
    pub stored: usize,
    written: usize,
    extra_words: usize,
    /// What a word made of a list, so that a repeated one costs nothing.
    steps: BTreeMap<(u32, Target, Control), u32>,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8], groups: &'a Groups, whole: bool) -> Self {
        let state = State {
            style: Style::default(),
            page: 1252,
            format: ParaFormat::default(),
            in_table: false,
            target: Target::Paragraph,
            list: None,
            level: 0,
            old_list: None,
            has_indent: false,
            fallback: 1,
        };
        Self {
            data,
            groups,
            document: Document::default(),
            whole,
            state,
            stack: Vec::new(),
            text: String::new(),
            text_style: Style::default(),
            runs: Vec::new(),
            run_count: 0,
            extras: BTreeMap::new(),
            links: BTreeMap::new(),
            fonts: BTreeMap::new(),
            prolog: true,
            skip: 0,
            high: None,
            ignored: None,
            table: Default::default(),
            note: Vec::new(),
            pending_link: None,
            by_style: false,
            sections: 0,
            new_page: false,
            too_large: false,
            stored: 0,
            written: 0,
            extra_words: 0,
            steps: BTreeMap::new(),
        }
    }

    fn run(&mut self) {
        let start = self.data.iter().position(|b| *b == b'{').unwrap_or(0);
        let mut tokens = Tokens::new(self.data, start + 1, self.groups.end(start));
        let mut list_tables = (None, None);
        while let Some(token) = tokens.next() {
            if self.too_large {
                return;
            }
            match token {
                Token::Open => {
                    self.skip = 0;
                    let open = tokens.at - 1;
                    let end = self.groups.end(open);
                    if self.ignored == Some(open) || self.group(open, end, &mut list_tables) {
                        tokens.at = end.saturating_add(1).max(tokens.at);
                    } else {
                        self.stack.push(self.state);
                        if let Some(link) = self.pending_link.take() {
                            self.state.style.link = link;
                        }
                    }
                }
                Token::Close => {
                    self.skip = 0;
                    if let Some(state) = self.stack.pop() {
                        self.state = state;
                    }
                }
                Token::Text(bytes) => self.bytes(bytes),
                Token::Binary(_) => self.skip = self.skip.saturating_sub(1),
                _ if self.skip > 0 => self.skip -= 1,
                Token::Hex(byte) => self.byte(byte),
                Token::Symbol(sign) => self.symbol(sign),
                Token::Word(word, value) => self.word(word, value),
            }
        }
        self.finish();
        self.document.by_style = self.by_style;
        if list_tables.1.is_some() {
            self.document.lists = prolog::lists(self.data, self.groups, list_tables.0, list_tables.1);
        }
        self.resolve_lists();
        let inside = |open: usize| {
            let first = open + 1;
            self.data[first..self.groups.end(open).max(first)].to_vec()
        };
        let rest = |open: Option<usize>, word: &str| {
            let inner = open.map(inside).unwrap_or_default();
            let at = inner.windows(word.len()).position(|w| w == word.as_bytes());
            at.map_or(Vec::new(), |at| inner[at + word.len()..].to_vec())
        };
        self.document.raw_lists = rest(list_tables.0, "\\listtable");
        self.document.raw_overrides = rest(list_tables.1, "\\listoverridetable");
    }

    /// Takes a group that is no plain text. False if its content is read like
    /// everything around it.
    fn group(&mut self, open: usize, end: usize, lists: &mut (Option<usize>, Option<usize>)) -> bool {
        let (word, optional) = prolog::destination(self.data, open, end);
        let raw = self.raw(open, end);
        match word {
            "fonttbl" => {
                prolog::fonts(self.data, self.groups, open, &mut self.document);
                self.know_fonts();
            }
            "colortbl" => self.document.colors = prolog::colors(self.data, end, open),
            "listtable" => lists.0 = raw.map(|_| open),
            "listoverridetable" => lists.1 = raw.map(|_| open),
            "header" | "headerl" | "headerr" | "headerf" | "footer" | "footerl" | "footerr" | "footerf" => {
                if let Some(section) = self.document.sections.last_mut().filter(|s| s.groups.len() < 16) {
                    section.groups.extend(raw.map(<[u8]>::to_vec));
                } else if self.sections == 0 && self.document.groups.len() < 4096 {
                    self.document.groups.extend(raw.map(<[u8]>::to_vec));
                } else {
                    self.document.losses.add(Losses::SECTIONS);
                }
            }
            "generator" => {}
            "stylesheet" if self.whole => self.sheet(open),
            "stylesheet" | "info" | "background" => {
                self.document.groups.extend(raw.map(<[u8]>::to_vec));
            }
            "ud" | "shppict" => return false,
            "upr" => {
                // Two versions of the same text, the second one in Unicode.
                self.ignored = prolog::children(self.data, self.groups, open).first().map(|child| child.0);
                return false;
            }
            _ => {
                if let Some(done) = self.inline(word, open, end) {
                    return done;
                }
                if words::idle_group(word) && !(self.prolog && optional) {
                    return true;
                }
                if !optional {
                    return false;
                }
                if self.prolog && self.document.groups.len() < 4096 {
                    self.document.groups.extend(raw.map(<[u8]>::to_vec));
                } else if !words::idle_group(word) {
                    self.document.losses.add(Losses::OTHER);
                }
            }
        }
        true
    }

    /// A group with its braces. Nothing if the file ends inside of it, as it
    /// would swallow what is written behind it.
    pub fn raw(&self, open: usize, end: usize) -> Option<&'a [u8]> {
        self.data.get(open..end.checked_add(1)?)
    }

    fn know_fonts(&mut self) {
        for (at, font) in self.document.fonts.iter().enumerate() {
            let page = codepage::of_charset(font.charset).unwrap_or(self.document.codepage);
            self.fonts.insert(font.number, (at as u16 + 1, page));
        }
        self.reset_style();
    }

    pub fn reset_style(&mut self) {
        self.state.style = Style { link: self.state.style.link, ..Style::default() };
        self.state.page = match self.fonts.get(&self.document.default_font) {
            Some((_, page)) => *page,
            None => self.document.codepage,
        };
    }

    // ── Text ─────────────────────────────────────────────────────────

    fn bytes(&mut self, bytes: &[u8]) {
        let skipped = self.skip.min(bytes.len());
        self.skip -= skipped;
        for byte in &bytes[skipped..] {
            self.byte(*byte);
        }
    }

    fn byte(&mut self, byte: u8) {
        match byte {
            b'\t' => return self.letter('\t'),
            b'\r' | b'\n' => return self.end_paragraph(),
            0..=31 => return,
            _ => {}
        }
        let page = self.state.page;
        if page == codepage::SYMBOL {
            return self.letter(if byte == b' ' { ' ' } else { char::from_u32(0xF000 + byte as u32).unwrap_or('?') });
        }
        if byte >= 128 && !codepage::known(page) {
            self.document.losses.add(Losses::ENCODING);
            return self.letter('\u{fffd}');
        }
        self.letter(codepage::decode(page, byte));
    }

    fn unicode(&mut self, value: i32) {
        self.skip = self.state.fallback;
        let unit = value as u16;
        match unit {
            0xD800..=0xDBFF => self.high = Some(unit),
            0xDC00..=0xDFFF => {
                let Some(high) = self.high.take() else { return };
                let code = 0x10000 + ((high as u32 - 0xD800) << 10) + (unit as u32 - 0xDC00);
                self.letter(char::from_u32(code).unwrap_or('\u{fffd}'));
            }
            // This one stands for things in the text of editors.
            0..=31 | 0xFFFC => {}
            _ => self.letter(char::from_u32(unit as u32).unwrap_or('\u{fffd}')),
        }
    }

    fn letter(&mut self, letter: char) {
        self.begin_text();
        if self.text_style != self.state.style {
            self.flush();
            self.text_style = self.state.style;
        }
        self.text.push(letter);
    }

    fn begin_text(&mut self) {
        self.prolog = false;
        if core::mem::take(&mut self.new_page) {
            self.object(page_break());
        }
    }

    pub fn flush(&mut self) {
        if !self.text.is_empty() {
            let content = Content::Text(core::mem::take(&mut self.text));
            self.push_run(Run { style: self.text_style, content });
        }
    }

    /// Counts kept words that are written. False if they become too many.
    pub fn spend(&mut self, words: usize) -> bool {
        self.written += words;
        self.too_large |= self.written > MOST_WRITTEN;
        !self.too_large
    }

    fn push_run(&mut self, run: Run) {
        self.spend(self.document.extra(run.style.extra).len());
        self.run_count += 1;
        self.too_large |= self.run_count > MOST_RUNS;
        self.runs.push(run);
    }

    /// Puts something that is no text at the current place.
    pub fn insert(&mut self, content: Content) {
        self.begin_text();
        self.flush();
        self.push_run(Run { style: self.state.style, content });
    }

    pub fn object(&mut self, object: Object) {
        self.insert(Content::Object(object));
    }

    pub fn pending(&self) -> bool {
        !self.text.is_empty() || !self.runs.is_empty()
    }

    // ── Paragraphs ───────────────────────────────────────────────────

    pub fn end_paragraph(&mut self) {
        self.begin_text();
        self.close_paragraph(false);
    }

    /// The format of the paragraph with its place in a list.
    pub fn listed_format(&self) -> ParaFormat {
        let item = match (self.state.list, self.state.old_list) {
            (Some(list), _) if list > 0 => Some(Item { marker: Marker::Bullet, level: self.state.level, list }),
            (_, Some(marker)) => Some(Item { marker, level: 0, list: 0 }),
            _ => None,
        };
        ParaFormat { item, ..self.state.format }
    }

    /// Finishes the paragraph, in a table if it belongs to one.
    pub fn close_paragraph(&mut self, cell_ends: bool) {
        self.flush();
        let state = self.state;
        let in_table = state.in_table || cell_ends || self.table.column > 0;
        if !in_table {
            self.finish_row();
        }
        let mut format = self.listed_format();
        if format.item.is_some() && !state.has_indent {
            // Taken from the list as soon as that is known.
            format.left = i32::MIN;
        }
        let cell = in_table.then(|| self.table.place(self.document.paragraphs.len()));
        self.document.paragraphs.push(Paragraph {
            format,
            runs: core::mem::take(&mut self.runs),
            mark: Style { link: 0, ..state.style },
            cell,
            ends_section: false,
        });
        self.too_large |= self.document.paragraphs.len() > MOST_PARAGRAPHS;
        self.spend(self.document.extra(self.state.format.extra).len());
    }

    fn finish(&mut self) {
        self.new_page = false;
        if self.pending() {
            self.close_paragraph(false);
        }
        self.finish_row();
        // A table needs a paragraph behind it, and so does an empty file.
        if self.document.paragraphs.last().map_or(true, |p| p.cell.is_some() || p.ends_section) {
            self.document.paragraphs.push(Paragraph::default());
        }
    }

    fn resolve_lists(&mut self) {
        let lists = &self.document.lists;
        for paragraph in &mut self.document.paragraphs {
            let format = &mut paragraph.format;
            let Some(item) = &mut format.item else { continue };
            let level = lists.iter().find(|l| l.number == item.list).and_then(|l| l.levels.get(item.level as usize));
            if format.left == i32::MIN {
                (format.left, format.first) = level.map_or((0, 0), |l| (l.left, l.first));
            }
            match level {
                Some(level) => item.marker = level.marker,
                None => item.list = 0,
            }
        }
    }

    // ── Words ────────────────────────────────────────────────────────

    fn symbol(&mut self, sign: u8) {
        match sign {
            b'\\' | b'{' | b'}' => self.letter(sign as char),
            b'~' => self.letter('\u{a0}'),
            b'-' => self.letter('\u{ad}'),
            b'_' => self.letter('\u{2011}'),
            b'\t' => self.letter('\t'),
            b'\r' | b'\n' => self.end_paragraph(),
            _ => {}
        }
    }

    pub fn word(&mut self, word: &str, value: Option<i32>) {
        let on = value != Some(0);
        let number = value.unwrap_or(0);
        if let Some(letter) = words::character(word) {
            return self.letter(letter);
        }
        let named = word == "s" && self.by_style;
        if !named && (self.table_word(word, value) || self.style_word(word, value) || self.paragraph_word(word, value)) {
            return;
        }
        match word {
            "s" if self.by_style => self.take_style(number),
            "u" => self.unicode(number),
            "uc" => self.state.fallback = number.clamp(0, 64) as usize,
            "par" => self.end_paragraph(),
            "page" | "column" => {
                let mut object = page_break();
                if word == "column" {
                    object.raw = b"\\column ".to_vec();
                }
                self.object(object);
            }
            "sect" => {
                if self.pending() {
                    self.close_paragraph(false);
                }
                self.sections += 1;
                if self.whole {
                    self.begin_section();
                } else {
                    self.new_page = true;
                }
            }
            "sectd" if self.sections > 0 => {
                if let Some(section) = self.document.sections.last_mut() {
                    section.controls.clear();
                }
            }
            _ if self.whole && self.sections > 0 && words::describes_section(word) => {
                if let Some(section) = self.document.sections.last_mut().filter(|s| s.controls.len() < 64) {
                    section.controls.push(Control::new(word, value));
                }
            }
            "sbknone" if self.sections > 0 => self.new_page = false,
            "rtf" | "ansi" => {}
            "ansicpg" if codepage::known(number as u16) => self.set_page(number as u16),
            "ansicpg" => self.set_page(if number == 0 || number == 65001 { 1252 } else { number as u16 }),
            "pc" => self.set_page(437),
            "pca" => self.set_page(850),
            "deff" => self.document.default_font = number,
            _ if words::computed(word) => {
                let mut raw = alloc::vec![b'\\'];
                raw.extend_from_slice(word.as_bytes());
                raw.push(b' ');
                self.object(Object { kind: ObjectKind::Field, label: String::from("#"), raw });
            }
            _ if words::changes_section(word) && self.sections > 0 => {
                if !(matches!(word, "headery" | "footery") || !on) && !self.known_setting(word, value) {
                    self.document.losses.add(Losses::SECTIONS);
                }
            }
            _ => {
                let early = self.document.paragraphs.is_empty() && !self.pending();
                let setting = self.prolog && self.stack.is_empty() || early && words::changes_section(word);
                if setting && self.document.settings.len() < 512 {
                    self.document.settings.push(Control::new(word, value));
                }
            }
        }
    }

    fn known_setting(&self, word: &str, value: Option<i32>) -> bool {
        self.document.settings.iter().any(|c| c.word == word && c.value == value)
    }

    fn set_page(&mut self, page: u16) {
        self.document.codepage = page;
        self.state.page = page;
    }

    fn style_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let on = value != Some(0);
        let number = value.unwrap_or(0);
        let color = self.document.colors.get(number.max(0) as usize).copied().unwrap_or(0);
        let style = &mut self.state.style;
        match word {
            "plain" => {
                self.prolog = false;
                self.reset_style();
            }
            "b" => style.bold = on,
            "i" => style.italic = on,
            "strike" => style.strike = on,
            "striked" => {
                style.strike = on;
                self.keep_character(word, value);
            }
            "super" => style.shift = if on { Shift::Super } else { Shift::None },
            "sub" => style.shift = if on { Shift::Sub } else { Shift::None },
            "nosupersub" => style.shift = Shift::None,
            "fs" => style.half_points = number.clamp(0, 3276) as u16,
            "cf" => style.color = color,
            "highlight" | "chcbpat" | "cb" => style.background = color,
            "f" => {
                let fallback = (0, self.document.codepage);
                let (font, page) = self.fonts.get(&number).copied().unwrap_or(fallback);
                style.font = font;
                self.state.page = page;
            }
            "ulnone" => {
                style.underline = false;
                self.forget(words::underlines);
            }
            _ if words::underlines(word) => {
                style.underline = on;
                self.forget(words::underlines);
                if on && word != "ul" {
                    self.keep_character(word, value);
                }
            }
            _ if words::keeps_character(word) => {
                if word == "chbrdr" {
                    self.state.target = Target::Character;
                }
                self.keep_character(word, value);
            }
            _ => return false,
        }
        true
    }

    fn paragraph_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or(0).clamp(-31680, 31680);
        let state = &mut self.state;
        let format = &mut state.format;
        match word {
            "pard" => {
                self.prolog = false;
                *format = ParaFormat::default();
                state.in_table = false;
                state.list = None;
                state.level = 0;
                state.old_list = None;
                state.has_indent = false;
                state.target = Target::Paragraph;
            }
            "ql" => format.align = Align::Left,
            "qc" => format.align = Align::Center,
            "qr" => format.align = Align::Right,
            "qj" | "qd" => format.align = Align::Justify,
            "li" => {
                format.left = number;
                state.has_indent = true;
            }
            "fi" => format.first = number,
            "ri" => format.right = number,
            "sb" => format.before = number.max(0),
            "sa" => format.after = number.max(0),
            // This value stands for the usual height.
            "sl" => format.line = if value == Some(1000) { 0 } else { number },
            "slmult" => format.line_factor = number == 1,
            "ls" => state.list = Some(number),
            "ilvl" => state.level = number.clamp(0, 8) as u8,
            "intbl" => state.in_table = true,
            _ if words::borders(word) => {
                if words::keeps_paragraph(word) {
                    state.target = Target::Paragraph;
                }
                let control = Control::new(word, value);
                match state.target {
                    Target::Paragraph => self.keep_paragraph(control),
                    Target::Character => self.keep_character(word, value),
                    Target::Row | Target::Cell => self.table.keep(control, state.target),
                }
            }
            _ if words::keeps_paragraph(word) => self.keep_paragraph(Control::new(word, value)),
            _ => return false,
        }
        true
    }

    // ── Kept words ───────────────────────────────────────────────────

    fn keep_character(&mut self, word: &str, value: Option<i32>) {
        let control = Control::new(word, value);
        let idle = value == Some(0) || word == "charscalex" && value == Some(100);
        let step = (self.state.style.extra, Target::Character, control.clone());
        self.state.style.extra = self.step(step, |list| {
            if !words::borders(word) {
                list.retain(|c| c.word != word);
            }
            if !idle {
                list.push(control);
            }
        });
    }

    fn forget(&mut self, which: fn(&str) -> bool) {
        if self.state.style.extra != 0 {
            self.state.style.extra = self.changed(self.state.style.extra, |list| list.retain(|c| !which(&c.word)));
        }
    }

    pub fn keep_paragraph(&mut self, control: Control) {
        let step = (self.state.format.extra, Target::Paragraph, control.clone());
        self.state.format.extra = self.step(step, |list| {
            if !words::repeats(&control.word) {
                list.retain(|c| c.word != control.word);
            }
            if control.value != Some(0) || matches!(control.word.as_str(), "outlinelevel" | "tx" | "brdrcf") {
                list.push(control);
            }
        });
    }

    fn step(&mut self, step: (u32, Target, Control), change: impl FnOnce(&mut Vec<Control>)) -> u32 {
        if let Some(known) = self.steps.get(&step) {
            return *known;
        }
        let new = self.changed(step.0, change);
        if self.steps.len() < MOST_EXTRAS {
            self.steps.insert(step, new);
        }
        new
    }

    fn changed(&mut self, number: u32, change: impl FnOnce(&mut Vec<Control>)) -> u32 {
        // Before anything is copied, as each word comes here.
        let full = self.document.extras.len() >= MOST_EXTRAS || self.extra_words >= MOST_STORED;
        if full || self.document.extra(number).len() >= LONGEST_EXTRA {
            self.document.losses.add(Losses::OTHER);
            return number;
        }
        let mut list = self.document.extra(number).to_vec();
        change(&mut list);
        if list.is_empty() {
            return 0;
        }
        if let Some(known) = self.extras.get(&list) {
            return *known;
        }
        self.extra_words += list.len();
        self.document.extras.push(list.clone());
        let new = self.document.extras.len() as u32;
        self.extras.insert(list, new);
        new
    }

    pub fn link(&mut self, address: String) -> u32 {
        if let Some(known) = self.links.get(&address) {
            return *known;
        }
        self.document.links.push(address.clone());
        let new = self.document.links.len() as u32;
        self.links.insert(address, new);
        new
    }
}

fn page_break() -> Object {
    Object { kind: ObjectKind::PageBreak, label: String::new(), raw: b"\\page ".to_vec() }
}
