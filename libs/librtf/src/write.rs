// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Writes a document. The tables of the file it came from stay in their order,
//! because the kept parts refer to fonts, colours and styles by number. What is
//! new comes behind them.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::list::Counter;
use crate::model::*;
use crate::words;

const HEX: &[u8; 16] = b"0123456789abcdef";
/// Twips of a pixel at 96 dpi.
const PIXEL: u32 = 15;

pub fn write(document: &Document) -> Vec<u8> {
    let mut out = Out::new(document);
    out.head();
    out.body();
    out.data.extend_from_slice(b"}\n");
    out.data
}

/// Only the paragraphs, as the content of a header or a note. All colours have
/// to be in `Document::colors`. The last paragraph of a note stays open.
pub fn write_part(document: &Document, open: bool) -> Vec<u8> {
    let mut out = Out::new(document);
    out.know_colors(&document.colors);
    out.open_end = open;
    out.body();
    out.data
}

/// A text as it stands in a file.
pub fn escaped(text: &str) -> Vec<u8> {
    let document = Document::default();
    let mut out = Out::new(&document);
    out.text(text);
    out.data
}

/// The group of one picture, for programs that keep it without showing it.
pub fn raw_picture(picture: &Picture) -> Vec<u8> {
    let document = Document::default();
    let mut out = Out::new(&document);
    out.picture(picture);
    out.data
}

struct Out<'a> {
    document: &'a Document,
    data: Vec<u8>,
    colors: BTreeMap<u32, usize>,
    lists: OwnLists,
    /// The last paragraph has no end.
    open_end: bool,
}

impl<'a> Out<'a> {
    fn new(document: &'a Document) -> Self {
        Self { document, data: Vec::new(), colors: BTreeMap::new(), lists: OwnLists::new(document), open_end: false }
    }

    fn put(&mut self, text: &str) {
        self.data.extend_from_slice(text.as_bytes());
    }

    fn number(&mut self, word: &str, value: i32) {
        self.put(&format!("\\{word}{value}"));
    }

    fn controls(&mut self, controls: &[Control]) {
        for control in controls {
            match control.value {
                Some(value) => self.number(&control.word, value),
                None => self.put(&format!("\\{}", control.word)),
            }
        }
    }

    // ── Before the text ──────────────────────────────────────────────

    fn head(&mut self) {
        let document = self.document;
        self.put(&format!("{{\\rtf1\\ansi\\ansicpg{}\\deff{}", document.codepage, document.default_font));
        self.put("\n{\\fonttbl");
        if document.fonts.is_empty() {
            self.put(&format!("{{\\f{}\\fswiss\\fcharset0 Arial;}}", document.default_font));
        }
        for font in &document.fonts {
            if font.raw.is_empty() {
                // Tells programs without the font what comes close to it.
                let family = match font.name.as_str() {
                    "Inter" => "swiss",
                    "EB Garamond" => "roman",
                    "JetBrains Mono" => "modern",
                    _ => "nil",
                };
                self.put(&format!("{{\\f{}\\f{family}\\fcharset{} ", font.number, font.charset));
                let name: String = font.name.chars().filter(|c| !matches!(c, ';' | '\\' | '{' | '}')).collect();
                self.text(&name);
                self.put(";}");
            } else {
                self.data.extend_from_slice(&font.raw);
            }
        }
        self.put("}\n");
        self.color_table();
        self.sheet();
        for group in &document.groups {
            self.data.extend_from_slice(group);
            self.put("\n");
        }
        self.list_tables();
        self.controls(&document.settings);
        self.put("\n");
    }

    fn know_colors(&mut self, table: &[u32]) {
        // Number 0 means no colour for the background.
        for (at, color) in table.iter().enumerate().skip(1).filter(|c| *c.1 != 0) {
            self.colors.entry(*color).or_insert(at);
        }
    }

    fn sheet(&mut self) {
        let document = self.document;
        if document.sheet.is_empty() {
            return;
        }
        self.put("{\\stylesheet");
        for style in &document.sheet {
            if style.kind == SheetKind::Paragraph {
                self.put(&format!("{{\\s{}", style.number));
                self.format(&style.format, None);
            } else {
                self.put(&format!("{{\\*\\cs{}\\additive", style.number));
            }
            let look = self.style(&style.style);
            self.put(&look);
            for (word, value) in [("sbasedon", style.based), ("snext", style.next)] {
                if let Some(value) = value {
                    self.number(word, value);
                }
            }
            self.put(" ");
            self.text(&style.name.replace(';', ","));
            self.put(";}\n");
        }
        self.put("}\n");
    }

    fn color_table(&mut self) {
        let mut table = self.document.colors.clone();
        if table.is_empty() {
            table.push(0);
        }
        self.know_colors(&table);
        let paragraphs = self.document.paragraphs.iter();
        for style in paragraphs.flat_map(|p| p.runs.iter().map(|r| r.style).chain([p.mark])) {
            for color in [style.color, style.background] {
                if color != 0 && !self.colors.contains_key(&color) {
                    self.colors.insert(color, table.len());
                    table.push(color);
                }
            }
        }
        self.put("{\\colortbl ");
        for color in table {
            if color == 0 {
                self.put(";");
            } else {
                self.put(&format!("\\red{}\\green{}\\blue{};", color >> 16 & 255, color >> 8 & 255, color & 255));
            }
        }
        self.put("}\n");
    }

    fn list_tables(&mut self) {
        let document = self.document;
        if document.raw_overrides.is_empty() && self.lists.lists.is_empty() {
            return;
        }
        let new = core::mem::take(&mut self.lists.lists);
        self.put("{\\*\\listtable");
        self.data.extend_from_slice(&document.raw_lists);
        for list in &new {
            self.put("\n{\\list\\listhybrid");
            for (at, marker) in list.levels.iter().enumerate() {
                let code = match marker.unwrap_or_default() {
                    Marker::Decimal => 0,
                    Marker::UpperRoman => 1,
                    Marker::LowerRoman => 2,
                    Marker::UpperLetter => 3,
                    Marker::LowerLetter => 4,
                    Marker::Bullet => 23,
                };
                self.put(&format!("{{\\listlevel\\levelnfc{code}\\levelnfcn{code}\\leveljc0\\levelfollow0\\levelstartat1"));
                if code == 23 {
                    let sign = [8226, 9702, 9642][at % 3];
                    self.put(&format!("{{\\leveltext\\'01\\u{sign} ?;}}{{\\levelnumbers;}}"));
                } else {
                    self.put(&format!("{{\\leveltext\\'02\\'0{at}.;}}{{\\levelnumbers\\'01;}}"));
                }
                self.put(&format!("\\fi-360\\li{}}}", item_indent(at as u8)));
            }
            self.put(&format!("\\listid{}}}", list.id()));
        }
        self.put("}\n{\\*\\listoverridetable");
        self.data.extend_from_slice(&document.raw_overrides);
        for list in &new {
            self.put(&format!("{{\\listoverride\\listid{}\\listoverridecount0\\ls{}}}", list.id(), list.number));
        }
        self.put("}\n");
        self.lists.lists = new;
    }

    // ── The text ─────────────────────────────────────────────────────

    fn body(&mut self) {
        let document = self.document;
        let mut counter = Counter::default();
        let mut at = 0;
        let ends = document.paragraphs.iter().filter(|p| p.ends_section).count();
        let mut sections = document.sections.iter().filter(|_| ends == document.sections.len());
        while let Some(paragraph) = document.paragraphs.get(at) {
            let row = paragraph.cell.and_then(|c| Some((c.row, document.rows.get(c.row)?)));
            let Some((number, row)) = row else {
                let next = if paragraph.ends_section { sections.next() } else { None };
                let last = self.open_end && at + 1 == document.paragraphs.len();
                // Readers do not count an empty paragraph that only the section ends.
                let empty = paragraph.runs.is_empty();
                let end = if next.is_some() { if empty { "\\par\\sect\n" } else { "\\sect\n" } } else if last { "" } else { "\\par\n" };
                self.paragraph(at, &mut counter, false, end);
                if let Some(section) = next {
                    self.put("\\sectd");
                    self.controls(&section.controls);
                    self.put("\n");
                    section.groups.iter().for_each(|g| self.data.extend_from_slice(g));
                }
                at += 1;
                continue;
            };
            let end = document.paragraphs[at..].iter().position(|p| p.cell.map(|c| c.row) != Some(number));
            let end = end.map_or(document.paragraphs.len(), |n| at + n);
            self.row(row, at, end, &mut counter);
            at = end;
        }
    }

    fn row(&mut self, row: &Row, from: usize, to: usize, counter: &mut Counter) {
        self.put("\\trowd");
        self.controls(&row.controls);
        for cell in &row.cells {
            self.controls(&cell.controls);
            self.number("cellx", cell.right);
        }
        self.put("\n");
        let column = |at: usize| self.document.paragraphs[at].cell.map_or(0, |c| c.column);
        let columns: Vec<usize> = (from..to).map(column).collect();
        for number in 0..row.cells.len().max(1) {
            let last = columns.iter().rposition(|c| *c == number);
            let Some(last) = last else {
                self.put("\\pard\\intbl\\cell\n");
                continue;
            };
            for (n, _) in columns.iter().enumerate().filter(|(_, c)| **c == number) {
                self.paragraph(from + n, counter, true, if n == last { "\\cell\n" } else { "\\par\n" });
            }
        }
        self.put("\\pard\\intbl\\row\n");
    }

    fn paragraph(&mut self, at: usize, counter: &mut Counter, in_table: bool, end: &str) {
        let paragraph = &self.document.paragraphs[at];
        let format = &paragraph.format;
        self.put("\\pard\\plain");
        if in_table {
            self.put("\\intbl");
        }
        self.format(format, self.lists.numbers.get(&at).copied());
        self.put(" ");
        let marker = counter.next(format.item, &self.document.lists);
        if !marker.is_empty() {
            self.put("{\\listtext ");
            self.text(&marker);
            self.put("\\tab}");
        }
        self.runs(&paragraph.runs);
        let mark = self.style(&paragraph.mark);
        if end.is_empty() {
            // Nothing follows that it could apply to by mistake.
            self.put(&mark);
        } else if mark.is_empty() || in_table {
            self.put(end);
        } else {
            self.put(&format!("{{{mark}{}}}\n", end.trim_end()));
        }
    }

    /// `own` is the number of a list that the file does not have yet.
    fn format(&mut self, format: &ParaFormat, own: Option<i32>) {
        self.controls(self.document.extra(format.extra));
        match format.align {
            Align::Left => {}
            Align::Center => self.put("\\qc"),
            Align::Right => self.put("\\qr"),
            Align::Justify => self.put("\\qj"),
        }
        let (mut left, mut first) = (format.left, format.first);
        if let Some(item) = format.item {
            if own.is_some() && left == 0 {
                (left, first) = (item_indent(item.level), -360);
            }
            self.number("ls", own.unwrap_or(item.list));
            self.number("ilvl", item.level as i32);
        }
        let lengths = [("fi", first), ("ri", format.right), ("sb", format.before), ("sa", format.after), ("sl", format.line)];
        if left != 0 || format.item.is_some() {
            self.number("li", left);
        }
        for (word, value) in lengths.into_iter().filter(|l| l.1 != 0) {
            self.number(word, value);
        }
        if format.line != 0 {
            self.number("slmult", format.line_factor as i32);
        }
    }

    fn runs(&mut self, runs: &[Run]) {
        let mut link = 0;
        for run in runs {
            if run.style.link != link {
                if link != 0 {
                    self.put("}}");
                }
                link = run.style.link;
                if link != 0 {
                    self.put("{\\field{\\*\\fldinst{HYPERLINK ");
                    let address = self.document.link(link);
                    let (switch, address) = address.strip_prefix('#').map_or(("", address), |a| ("\\\\l ", a));
                    self.put(switch);
                    let address = address.replace('\\', "\\\\").replace('"', "%22");
                    self.text(&format!("\"{address}\""));
                    self.put("}}{\\fldrslt ");
                }
            }
            let style = self.style(&run.style);
            if !style.is_empty() {
                self.put(&format!("{{{style} "));
            }
            match &run.content {
                Content::Text(text) => self.text(text),
                Content::Picture(picture) => self.picture(picture),
                Content::Object(object) => self.data.extend_from_slice(&object.raw),
            }
            if !style.is_empty() {
                self.put("}");
            }
        }
        if link != 0 {
            self.put("}}");
        }
    }

    fn style(&self, style: &Style) -> String {
        let mut out = String::new();
        let extra = self.document.extra(style.extra);
        let own_line = extra.iter().any(|c| words::underlines(&c.word));
        if let Some(font) = self.document.font(style.font) {
            out += &format!("\\f{}", font.number);
        }
        if style.half_points != 0 {
            out += &format!("\\fs{}", style.half_points);
        }
        for (on, word) in [
            (style.bold, "\\b"),
            (style.italic, "\\i"),
            (style.underline && !own_line, "\\ul"),
            (style.strike, "\\strike"),
            (style.shift == Shift::Super, "\\super"),
            (style.shift == Shift::Sub, "\\sub"),
        ] {
            if on {
                out += word;
            }
        }
        if let Some(color) = self.colors.get(&style.color) {
            out += &format!("\\cf{color}");
        }
        if let Some(color) = self.colors.get(&style.background) {
            out += &format!("\\chcbpat{color}\\highlight{color}");
        }
        for control in extra {
            let hidden = words::underlines(&control.word) && !style.underline || control.word == "striked" && !style.strike;
            if hidden {
                continue;
            }
            out += "\\";
            out += &control.word;
            if let Some(value) = control.value {
                out += &format!("{value}");
            }
        }
        out
    }

    fn text(&mut self, text: &str) {
        let mut units = [0u16; 2];
        for letter in text.chars() {
            match letter {
                '\\' | '{' | '}' => {
                    self.data.push(b'\\');
                    self.data.push(letter as u8);
                }
                ' '..='~' => self.data.push(letter as u8),
                '\t' => self.put("\\tab "),
                LINE_BREAK => self.put("\\line "),
                '\u{a0}' => self.put("\\~"),
                '\u{ad}' => self.put("\\-"),
                '\u{2011}' => self.put("\\_"),
                '\0'..='\x1f' => {}
                _ => {
                    for unit in letter.encode_utf16(&mut units) {
                        self.data.extend_from_slice(format!("\\u{}?", *unit as i16).as_bytes());
                    }
                }
            }
        }
    }

    fn picture(&mut self, picture: &Picture) {
        let (width, height) = dimensions(&picture.data).unwrap_or((0, 0));
        self.put(if picture.data.starts_with(b"\xff\xd8") { "{\\pict\\jpegblip" } else { "{\\pict\\pngblip" });
        self.controls(&picture.controls);
        let goal = |set: u32, pixels: u32| if set != 0 { set } else { pixels.saturating_mul(PIXEL) };
        self.put(&format!(
            "\\picw{width}\\pich{height}\\picwgoal{}\\pichgoal{}\n",
            goal(picture.width, width).min(i32::MAX as u32),
            goal(picture.height, height).min(i32::MAX as u32),
        ));
        self.data.reserve(picture.data.len() * 2 + picture.data.len() / 64 + 2);
        for line in picture.data.chunks(64) {
            self.data.extend(line.iter().flat_map(|b| [HEX[*b as usize >> 4], HEX[*b as usize & 15]]));
            self.data.push(b'\n');
        }
        self.put("}");
    }
}

/// Left edge of the text of an item, in twips.
pub fn item_indent(level: u8) -> i32 {
    360 * (level as i32 + 1)
}

/// Width and height of a PNG or JPEG file in pixels.
pub fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.starts_with(b"\x89PNG") {
        let edge = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
        return Some((edge(16)?, edge(20)?));
    }
    let mut at = 2;
    loop {
        let marker = data.get(at..at + 9)?;
        if marker[0] != 0xff {
            return None;
        }
        let pair = |n: usize| (marker[n] as u32) << 8 | marker[n + 1] as u32;
        match marker[1] {
            0xff => at += 1,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return Some((pair(7), pair(5))),
            _ => at += 2 + pair(2) as usize,
        }
    }
}

/// Lists for the items that name none of the file.
struct OwnLists {
    lists: Vec<OwnList>,
    /// The numbers of the lists by paragraph.
    numbers: BTreeMap<usize, i32>,
}

struct OwnList {
    number: i32,
    levels: [Option<Marker>; 9],
}

impl OwnList {
    fn id(&self) -> i32 {
        1_800_000_000i32.saturating_add(self.number)
    }
}

impl OwnLists {
    fn new(document: &Document) -> Self {
        let mut out = Self { lists: Vec::new(), numbers: BTreeMap::new() };
        let mut next = document.lists.iter().map(|l| l.number).max().unwrap_or(0).max(0).saturating_add(1);
        // Where the lists of the current neighbours begin.
        let mut first = 0;
        for (at, paragraph) in document.paragraphs.iter().enumerate() {
            let item = paragraph.format.item.filter(|i| document.lists.iter().all(|l| i.list == 0 || l.number != i.list));
            let Some(item) = item else {
                first = out.lists.len();
                continue;
            };
            let level = item.level.min(8) as usize;
            let fits = |l: &&mut OwnList| l.levels[level].map_or(true, |m| m == item.marker);
            let list = match out.lists[first..].iter_mut().find(fits) {
                Some(list) => list,
                None => {
                    out.lists.push(OwnList { number: next, levels: [None; 9] });
                    next = next.saturating_add(1);
                    out.lists.last_mut().unwrap()
                }
            };
            list.levels[level] = Some(item.marker);
            out.numbers.insert(at, list.number);
        }
        out
    }
}
