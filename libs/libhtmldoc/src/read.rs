// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! From tags to blocks. Open elements lie on a stack with what held before them.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::{points, POINT};
use libdocument::style::StyleKind;
use libdocument::{
    Align, Block, Border, Cell, Colour, Document, Item, Length, Letters, Look, Loss, Object, Paragraph, Picture, Shift, Span, StyleId, Underline, Upright,
    LINE_BREAK, OBJECT,
};

use crate::css::{self, Rules, Values, DOT};
use crate::lists::{Found, Mark};
use crate::state::{self, Place, Spaces, State};
use crate::table::{self, Making};
use crate::tokens::{Attrs, Token, Tokens};
use crate::{image, Pasted, LONGEST};

/// Elements inside of each other. Deeper ones have no effect.
const DEEPEST: usize = 256;
/// Paragraphs, cells and pieces of text.
const MOST_PARTS: usize = 500_000;
const MOST_PICTURES: usize = 1000;
const LONGEST_LINK: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Letters,
    Block,
    Item,
    Table,
    Rows,
    Row,
    Cell,
}

struct Frame {
    name: String,
    role: Role,
    before: State,
}

/// Where blocks go: the text itself, or a cell.
#[derive(Default)]
struct Room {
    blocks: Vec<Block>,
    open: Option<Paragraph>,
    /// Waits for the first paragraph of the item.
    item: Option<(Item, Length)>,
    /// The next space says nothing.
    spaced: bool,
    /// A space that counts only if more text follows in the line.
    gap: Option<Span>,
    cell: Option<(Cell, [i32; 2], Option<Length>)>,
}

struct Reader<'a> {
    document: &'a mut Document,
    rules: Rules,
    frames: Vec<Frame>,
    state: State,
    rooms: Vec<Room>,
    tables: Vec<Making>,
    lists: Found,
    /// List and level in the words of Word, until its mark is known.
    word: Option<String>,
    mark: String,
    losses: Vec<Loss>,
    /// Open elements beyond the deepest one.
    deeper: usize,
    parts: usize,
    pictures: usize,
    look: (Option<StyleId>, Look),
}

pub fn run(html: &str, document: &mut Document) -> Pasted {
    let mut end = html.len().min(LONGEST);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    let look = (None, document.styles.look(None));
    let mut reader = Reader {
        document,
        rules: Rules::default(),
        frames: Vec::new(),
        state: State::default(),
        rooms: alloc::vec![Room::default()],
        tables: Vec::new(),
        lists: Found::default(),
        word: None,
        mark: String::new(),
        losses: Vec::new(),
        deeper: 0,
        parts: 0,
        pictures: 0,
        look,
    };
    let mut cut = end < html.len();
    for token in Tokens::new(&html[..end]) {
        if reader.parts > MOST_PARTS {
            cut = true;
            break;
        }
        match token {
            Token::Open { name, attrs } => reader.open(name, &attrs),
            Token::Close(name) => reader.close(&name),
            Token::Text(text) => reader.text(&text),
            Token::Rules(text) => reader.rules.add(&text),
        }
    }
    reader.pop_to(0);
    reader.end_paragraph();
    if cut {
        reader.lose("The end of a very long text");
    }
    Pasted { blocks: core::mem::take(&mut reader.rooms[0].blocks), losses: reader.losses }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "menu" | "dir" | "dl" | "dt" | "dd" | "blockquote" | "pre" | "address" | "article"
            | "aside" | "section" | "header" | "footer" | "main" | "nav" | "figure" | "figcaption" | "form" | "fieldset" | "legend" | "center" | "details"
            | "summary" | "caption" | "body" | "html" | "hgroup" | "listing" | "search"
    )
}

fn is_empty(name: &str) -> bool {
    matches!(name, "br" | "hr" | "img" | "col" | "meta" | "link" | "input" | "base" | "wbr" | "area" | "embed" | "source" | "track" | "param" | "basefont" | "bgsound")
}

impl Reader<'_> {
    fn lose(&mut self, name: &str) {
        let loss = Loss::Other(name.into());
        if !self.losses.contains(&loss) {
            self.losses.push(loss);
        }
    }

    fn room(&mut self) -> &mut Room {
        self.rooms.last_mut().unwrap()
    }

    /// The look of a paragraph with this style.
    fn base(&mut self) -> &Look {
        if self.look.0 != self.state.style {
            self.look = (self.state.style, self.document.styles.look(self.state.style));
        }
        &self.look.1
    }

    // ── Paragraphs ───────────────────────────────────────────────────

    /// Own values without those that the style has as well.
    fn letters(&mut self) -> Letters {
        let mut own = self.state.letters.clone();
        // White letters of a dark page would not be seen on paper.
        if let (Some(Colour::Rgb(rgb)), false) = (own.colour, self.state.painted) {
            let light = [16, 8, 0].iter().all(|shift| rgb >> shift & 0xFF > 200);
            own.colour = own.colour.filter(|_| !light);
        }
        let base = self.base();
        let mut look = base.clone();
        look.put(&own);
        look.beyond(base)
    }

    fn paragraph(&mut self) -> &mut Paragraph {
        if self.room().open.is_none() {
            self.parts += 1;
            if let Some(value) = self.word.take() {
                let mark = Mark::seen(&core::mem::take(&mut self.mark));
                if let Some(within) = self.lists.of_word(&value, mark) {
                    let item = self.lists.item(self.document, within);
                    self.room().item = Some(item);
                }
            }
            let mut new = Paragraph::default();
            new.style = self.state.style;
            new.mark = self.letters();
            let mut own = self.state.para.clone();
            match self.room().item.take() {
                Some((item, _)) => (own.item, own.left, own.first) = (Some(Some(item)), None, None),
                None => own.left = self.state.hang.map(|hang| hang + own.left.unwrap_or(0)).or(own.left),
            }
            let base = self.document.styles.shape(new.style);
            let mut shape = base.clone();
            shape.put(&own);
            new.own = shape.beyond(&base);
            let room = self.room();
            room.open = Some(new);
            room.spaced = true;
        }
        self.room().open.as_mut().unwrap()
    }

    fn end_paragraph(&mut self) {
        // A mark of Word without any text is an empty item.
        if self.word.is_some() && !self.mark.trim().is_empty() {
            self.paragraph();
        }
        self.word = None;
        self.mark.clear();
        self.room().gap = None;
        let Some(mut open) = self.room().open.take() else { return };
        // The last break of a block shows no empty line.
        let end = open.text().len();
        if open.text().ends_with(LINE_BREAK) {
            open.remove(end - LINE_BREAK.len_utf8()..end);
        }
        if open.text() == "\u{a0}" {
            open.remove(0..'\u{a0}'.len_utf8());
        }
        self.room().blocks.push(Block::Paragraph(Rc::new(open)));
    }

    fn fill_gap(&mut self) {
        if let Some(span) = self.room().gap.take() {
            self.paragraph().push(" ", span);
        }
    }

    fn text(&mut self, text: &str) {
        if self.state.hidden {
            return;
        }
        if self.state.mark {
            if self.mark.len() < 64 {
                self.mark.push_str(text);
            }
            return;
        }
        let spaces = self.state.spaces;
        let blank = |c: char| c.is_ascii_whitespace() && (spaces == Spaces::Fold || c != '\n' && spaces == Spaces::Lines);
        // Between blocks such text says nothing.
        if self.room().open.is_none() && text.chars().all(|c| blank(c) || c == '\n' || c == '\r') {
            return;
        }
        let loose = self.state.loose;
        self.paragraph();
        let mut run = String::with_capacity(text.len());
        let mut spaced = self.room().spaced;
        for letter in text.chars() {
            match letter {
                _ if blank(letter) => {
                    if !spaced {
                        run.push(' ');
                    }
                    spaced = true;
                }
                '\n' => {
                    run.push(LINE_BREAK);
                    spaced = spaces == Spaces::Lines;
                }
                '\r' | '\u{feff}' | '\u{200b}' | OBJECT => {}
                _ => {
                    run.push(if letter == '\u{a0}' && loose { ' ' } else { letter });
                    spaced = false;
                }
            }
        }
        if !run.is_empty() {
            self.parts += 1;
            let span = self.span();
            if spaced && run.ends_with(' ') {
                run.pop();
                if !run.is_empty() {
                    self.fill_gap();
                }
                self.room().gap = Some(span.clone());
            } else {
                self.fill_gap();
            }
            self.paragraph().push(&run, span);
        }
        self.room().spaced = spaced;
    }

    fn span(&mut self) -> Span {
        Span { own: Rc::new(self.letters()), link: self.state.link.clone(), ..Default::default() }
    }

    fn object(&mut self, object: Object) {
        self.parts += 1;
        let span = self.span();
        self.fill_gap();
        self.paragraph().push_object(object, span);
        self.room().spaced = false;
    }

    // ── Elements ─────────────────────────────────────────────────────

    /// The nearest open element that `wanted` accepts, without leaving the cell or the table.
    fn nearest(&self, wanted: impl Fn(&Frame) -> bool, stop: impl Fn(&Frame) -> bool) -> Option<usize> {
        for (number, frame) in self.frames.iter().enumerate().rev() {
            if wanted(frame) {
                return Some(number);
            }
            if stop(frame) {
                return None;
            }
        }
        None
    }

    fn end_nearest(&mut self, wanted: impl Fn(&Frame) -> bool, stop: impl Fn(&Frame) -> bool) {
        if let Some(number) = self.nearest(wanted, stop) {
            self.pop_to(number);
        }
    }

    /// End tags that HTML lets people leave out.
    fn end_before(&mut self, name: &str) {
        let walls = |f: &Frame| matches!(f.role, Role::Cell | Role::Table);
        let table = |f: &Frame| f.role == Role::Table;
        match name {
            "td" | "th" => self.end_nearest(|f| f.role == Role::Cell, table),
            "tr" => self.end_nearest(|f| f.role == Role::Row, table),
            "thead" | "tbody" | "tfoot" => self.end_nearest(|f| f.role == Role::Rows, table),
            "li" => self.end_nearest(|f| f.role == Role::Item, |f| walls(f) || matches!(f.name.as_str(), "ul" | "ol" | "menu" | "dir")),
            "dt" | "dd" => self.end_nearest(|f| matches!(f.name.as_str(), "dt" | "dd"), |f| walls(f) || f.name == "dl"),
            "a" => self.end_nearest(|f| f.name == "a", walls),
            _ => {}
        }
        if is_block(name) || matches!(name, "table" | "hr" | "li") {
            self.end_nearest(|f| f.name == "p", walls);
        }
    }

    fn open(&mut self, name: String, attrs: &Attrs) {
        if is_empty(&name) {
            if !self.state.hidden {
                self.end_before(&name);
                self.empty(&name, attrs);
            }
            return;
        }
        if self.frames.len() >= DEEPEST {
            self.deeper += 1;
            return;
        }
        if !self.state.hidden {
            self.end_before(&name);
        }
        let in_table = self.nearest(|f| f.role == Role::Table, |f| f.role == Role::Cell).is_some();
        let role = match name.as_str() {
            _ if self.state.hidden => Role::Letters,
            "table" if self.tables.len() < libdocument::DEEPEST_TABLE => Role::Table,
            "tr" if in_table => Role::Row,
            "td" | "th" if in_table => Role::Cell,
            "thead" | "tbody" | "tfoot" if in_table => Role::Rows,
            "table" | "tr" => Role::Block,
            "li" => Role::Item,
            _ if is_block(&name) => Role::Block,
            _ => Role::Letters,
        };
        if role == Role::Cell && self.nearest(|f| f.role == Role::Row, |f| f.role == Role::Table).is_none() {
            // The row is there in a browser, too.
            self.open(String::from("tr"), &Attrs::default());
        }
        self.frames.push(Frame { name: name.clone(), role, before: self.state.clone() });
        if self.state.hidden {
            return;
        }
        let values = self.rules.of(&name, attrs);
        self.parts += values.len() / 8;
        match role {
            Role::Letters => self.begin_letters(&name, attrs, &values),
            Role::Block | Role::Item => self.begin_block(&name, attrs, &values),
            Role::Table => self.begin_table(attrs, &values),
            Role::Rows => {
                self.state.header = name == "thead";
                self.ground(attrs, &values);
            }
            Role::Row => self.begin_row(attrs, &values),
            Role::Cell => self.begin_cell(&name, attrs, &values),
        }
    }

    fn apply(&mut self, values: &Values, place: Place) {
        let usual = self.base().size;
        self.state.apply(values, place, usual);
    }

    fn begin_letters(&mut self, name: &str, attrs: &Attrs, values: &Values) {
        let letters = &mut self.state.letters;
        match name {
            "b" | "strong" => letters.bold = Some(true),
            "i" | "em" | "cite" | "dfn" | "var" => letters.italic = Some(true),
            "u" | "ins" => letters.underline = Some(Underline::Single),
            "s" | "strike" | "del" => letters.strike = Some(true),
            "sup" => letters.shift = Some(Shift::Super),
            "sub" => letters.shift = Some(Shift::Sub),
            "code" | "tt" | "kbd" | "samp" => letters.font = Some(Rc::from(state::FIXED)),
            "mark" => {
                letters.ground = Some(Colour::Rgb(0xFF_FF00));
                self.state.painted = true;
            }
            "a" => {
                if let Some(link) = attrs.get("href").map(str::trim).filter(|l| leads_out(l)) {
                    self.state.link = Some(Rc::from(link));
                    // The document draws links in its own way.
                    (letters.colour, letters.underline) = (None, None);
                }
            }
            "font" => {
                let colour = attrs.get("color").and_then(|c| css::colour(&c.trim().to_ascii_lowercase()));
                letters.colour = colour.or(letters.colour);
                letters.font = attrs.get("face").and_then(|f| state::family(f)).or(letters.font.take());
                let sizes = [15, 20, 24, 27, 36, 48, 72];
                let size = attrs.number("size").and_then(|n| sizes.get(n.checked_sub(1)? as usize));
                letters.size = size.copied().or(letters.size);
            }
            // Their content is no text.
            "svg" | "math" | "object" | "audio" | "video" | "canvas" | "select" | "datalist" | "template" | "button" | "applet" | "map" | "rp" | "xml" => {
                self.state.hidden = true;
            }
            _ => {}
        }
        if attrs.get("class").is_some_and(|c| c.contains("Apple-converted-space")) {
            self.state.loose = true;
        }
        if let Some(language) = attrs.get("lang").filter(|l| !l.is_empty() && l.len() < 24 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
            self.state.letters.language = Some(Rc::from(language));
        }
        // Tabs of Word are spaces with a note.
        if let Some((_, count)) = values.iter().find(|v| v.0 == "mso-tab-count") {
            let count = css::number(count).map_or(1, |n| (n.0 / 1000).clamp(1, 20));
            let span = self.span();
            self.fill_gap();
            self.paragraph().push(&"\t".repeat(count as usize), span);
            self.room().spaced = false;
            self.state.hidden = true;
        }
        self.apply(values, Place::Letters);
    }

    fn style(&self, key: &str, name: &str) -> Option<StyleId> {
        let styles = &self.document.styles;
        styles.by_key(key, StyleKind::Paragraph).or_else(|| styles.by_name(name).filter(|id| styles.get(*id).is_some_and(|s| s.kind == StyleKind::Paragraph)))
    }

    fn begin_block(&mut self, name: &str, attrs: &Attrs, values: &Values) {
        self.end_paragraph();
        let list = matches!(name, "ul" | "ol" | "menu" | "dir");
        if (list || name == "li") && self.room().item.is_some() {
            // An item that has only a list inside.
            self.paragraph();
            self.end_paragraph();
        }
        self.state.begin_block();
        match name.as_bytes() {
            [b'h', level @ b'1'..=b'6'] => {
                let level = (level - b'0') as usize;
                match self.style(&alloc::format!("Heading{level}"), &alloc::format!("heading {level}")) {
                    Some(style) => self.state.style = Some(style),
                    None => {
                        self.state.letters.bold = Some(true);
                        self.state.letters.size = [36, 28, 24].get(level - 1).copied().or(self.state.letters.size);
                    }
                }
            }
            b"blockquote" => match self.style("Quote", "quote") {
                Some(style) => self.state.style = Some(style),
                None => self.state.para.left = Some(self.state.para.left.unwrap_or(0) + points(24)),
            },
            b"dd" => self.state.para.left = Some(self.state.para.left.unwrap_or(0) + points(24)),
            b"center" => self.state.para.align = Some(Align::Centre),
            b"pre" | b"listing" => {
                self.state.spaces = Spaces::Keep;
                self.state.letters.font = Some(Rc::from(state::FIXED));
            }
            _ => {}
        }
        if let Some(align) = attrs.get("align").and_then(|a| state::align(&a.to_ascii_lowercase())) {
            self.state.para.align = Some(align);
        }
        let mark = || {
            let named = values.iter().rev().find(|v| v.0 == "list-style-type").and_then(|v| Mark::named(&v.1));
            let short = values.iter().rev().find(|v| v.0 == "list-style").and_then(|v| v.1.split(' ').find_map(Mark::named));
            named.or(short).or_else(|| attrs.get("type").and_then(Mark::named))
        };
        if list {
            let usual = if name == "ol" { Mark::NUMBER } else { Mark::DISC };
            let start = attrs.number("start").filter(|_| name == "ol");
            self.state.list = Some(self.lists.open(self.state.list, mark().unwrap_or(usual), start));
            (self.state.para.left, self.state.para.first, self.state.hang) = (None, None, None);
            // The indent of lists belongs to their levels.
            return self.apply(values, Place::Table);
        }
        if name == "li" {
            let mut within = self.state.list.unwrap_or_else(|| self.lists.open(None, Mark::DISC, None));
            within.mark = mark().unwrap_or(within.mark);
            self.state.list = Some(within);
            let item = self.lists.item(self.document, within);
            self.room().item = Some(item);
            self.state.hang = Some(item.1);
        }
        self.apply(values, Place::Block);
        if name == "li" {
            (self.state.para.left, self.state.para.first) = (None, None);
        }
        self.word = values.iter().find(|v| v.0 == "mso-list" && v.1 != "ignore").map(|v| v.1.clone());
    }

    // ── Tables ───────────────────────────────────────────────────────

    fn ground(&mut self, attrs: &Attrs, values: &Values) {
        self.apply(values, Place::Table);
        let named = values.iter().rev().filter(|v| matches!(v.0.as_str(), "background" | "background-color")).find_map(|v| css::ground(&v.1));
        if let Some(ground) = named.or_else(|| css::ground(&attrs.get("bgcolor")?.trim().to_ascii_lowercase())) {
            self.state.cells = ground;
            self.state.painted = ground != Colour::Auto;
        }
        if let Some(align) = attrs.get("align").and_then(|a| state::align(&a.to_ascii_lowercase())) {
            self.state.para.align = Some(align);
        }
    }

    fn begin_table(&mut self, attrs: &Attrs, values: &Values) {
        self.end_paragraph();
        let inherited = core::mem::take(&mut self.state.para);
        self.state.para.line = inherited.line;
        (self.state.list, self.state.hang, self.state.style) = (None, None, None);
        let mut making = Making::default();
        self.ground(attrs, values);
        self.state.para.align = None;
        making.format.align = attrs.get("align").and_then(|a| table::align(&a.to_ascii_lowercase())).unwrap_or(Align::Left);
        let borders = &mut making.format.borders;
        if attrs.get("border").is_some_and(|b| b.trim() != "0") {
            let line = Border { width: DOT, colour: Colour::Auto, gap: 0 };
            making.line = Some(line);
            (borders.top, borders.left, borders.bottom, borders.right) = (line, line, line, line);
        }
        for (name, value) in values {
            state::lines(name, value, 0, &mut |side, line| *[&mut borders.top, &mut borders.right, &mut borders.bottom, &mut borders.left][side] = line);
            match (name.as_str(), value.as_str()) {
                ("margin-left", "auto") if values.iter().any(|v| v.0 == "margin-right" && v.1 == "auto") => making.format.align = Align::Centre,
                ("margin-left", _) => making.format.left = css::length(value, 11 * POINT).unwrap_or(0).clamp(-72 * POINT, 288 * POINT),
                _ => {}
            }
        }
        let whole = |v: &str| css::number(v).filter(|n| n.1 == "%").map(|n| self.width() * n.0.clamp(1000, 100_000) / 100_000);
        let share = values.iter().rev().find(|v| v.0 == "width").and_then(|v| whole(&v.1)).or_else(|| whole(attrs.get("width")?));
        making.width = share.or_else(|| width(attrs, values, "width"));
        if making.format.align == Align::Left && self.nearest(|f| f.name == "center", |f| f.role == Role::Cell).is_some() {
            making.format.align = Align::Centre;
        }
        if let Some(padding) = attrs.number("cellpadding") {
            making.format.padding = [Length::from(padding.min(100)) * DOT; 4];
        }
        self.tables.push(making);
    }

    fn begin_row(&mut self, attrs: &Attrs, values: &Values) {
        self.ground(attrs, values);
        let height = width(attrs, values, "height").unwrap_or(0).clamp(0, 1000 * POINT);
        let header = self.state.header;
        if let Some(making) = self.tables.last_mut() {
            making.begin_row(header, height);
        }
    }

    fn begin_cell(&mut self, name: &str, attrs: &Attrs, values: &Values) {
        self.parts += 1;
        if name == "th" {
            self.state.letters.bold = Some(true);
            self.state.para.align = Some(Align::Centre);
        }
        self.ground(attrs, values);
        // Text without a paragraph has no room around it.
        (self.state.para.before, self.state.para.after) = (Some(0), Some(0));
        let mut cell = Cell { blocks: Vec::new(), ground: self.state.cells, ..Default::default() };
        let em = 11 * POINT;
        let mut padding = [None; 4];
        for (name, value) in values {
            state::lines(name, value, em, &mut |side, line| *[&mut cell.top, &mut cell.right, &mut cell.bottom, &mut cell.left][side] = Some(line));
            match name.strip_prefix("padding") {
                Some("") => padding = css::sides(value, em),
                Some("-top") => padding[0] = css::length(value, em),
                Some("-right") => padding[1] = css::length(value, em),
                Some("-bottom") => padding[2] = css::length(value, em),
                Some("-left") => padding[3] = css::length(value, em),
                _ => {}
            }
        }
        if padding.iter().any(Option::is_some) {
            let [top, right, bottom, left] = padding.map(|p| p.unwrap_or(0).clamp(0, 72 * POINT));
            cell.padding = Some([top, left, bottom, right]);
        }
        let upright = values.iter().rev().find(|v| v.0 == "vertical-align").map(|v| v.1.as_str()).or(attrs.get("valign"));
        cell.upright = match upright {
            Some("middle") => Upright::Middle,
            Some("bottom") => Upright::Bottom,
            _ => Upright::Top,
        };
        // That was for the cell, not for its letters.
        self.state.letters.shift = None;
        let spans = [attrs.number("colspan").unwrap_or(1), attrs.number("rowspan").unwrap_or(1)];
        self.rooms.push(Room { cell: Some((cell, spans, width(attrs, values, "width"))), ..Default::default() });
    }

    // ── Elements without content ─────────────────────────────────────

    fn empty(&mut self, name: &str, attrs: &Attrs) {
        match name {
            "br" => {
                if attrs.get("class").is_some_and(|c| c.contains("Apple-interchange-newline")) {
                    return;
                }
                let values = self.rules.of(name, attrs);
                if values.iter().any(|v| matches!(v.0.as_str(), "page-break-before" | "break-before") && matches!(v.1.as_str(), "always" | "page")) {
                    return self.object(Object::PageBreak);
                }
                self.room().gap = None;
                self.parts += 1;
                let span = self.span();
                self.paragraph().push("\u{2028}", span);
                self.room().spaced = true;
            }
            "hr" => {
                self.end_paragraph();
                let before = self.state.clone();
                self.state.begin_block();
                let line = Border { width: DOT, colour: Colour::Rgb(0x80_8080), gap: 0 };
                self.state.para.borders = Some(libdocument::Borders { bottom: line, ..Default::default() });
                self.paragraph();
                self.end_paragraph();
                self.state = before;
            }
            "col" => {
                let values = self.rules.of(name, attrs);
                let width = width(attrs, &values, "width");
                if let Some(making) = self.tables.last_mut() {
                    making.name_column(width, attrs.number("span").unwrap_or(1) as usize);
                }
            }
            "img" => self.picture(attrs),
            _ => {}
        }
    }

    fn picture(&mut self, attrs: &Attrs) {
        let values = self.rules.of("img", attrs);
        let [across, down] = ["width", "height"].map(|n| width(attrs, &values, n));
        let source = attrs.get("src").unwrap_or("");
        let found = if self.pictures < MOST_PICTURES { image::from_address(source) } else { None };
        let Some(image) = found else {
            // Dots of one point only count readers.
            if [across, down].iter().flatten().any(|n| *n <= 2 * DOT) {
                return;
            }
            self.lose("Pictures that are not part of the copy");
            return self.text(attrs.get("alt").unwrap_or(""));
        };
        self.pictures += 1;
        let own = image.size.map(|n| n * DOT);
        let share = |length: Length, by: usize, of: usize| libdocument::length::part(length, image.size[by], image.size[of]);
        let [mut width, mut height] = match (across, down) {
            (Some(width), Some(height)) => [width, height],
            (Some(width), None) => [width, share(width, 1, 0)],
            (None, Some(height)) => [share(height, 0, 1), height],
            _ => own,
        };
        let room = self.width();
        if width > room {
            height = libdocument::length::part(height, room, width);
            width = room;
        }
        let media = self.document.add_media(image.kind, image.data);
        let about = String::from(attrs.get("alt").unwrap_or(""));
        self.object(Object::Picture(Rc::new(Picture { media, width: width.max(1), height: height.max(1), about, ..Default::default() })));
    }

    /// Of the text on the page.
    fn width(&self) -> Length {
        let page = &self.document.section.page;
        (page.width - page.left - page.right - page.gutter).max(36 * POINT) / (1 + self.tables.len() as Length)
    }

    // ── Ends ─────────────────────────────────────────────────────────

    fn close(&mut self, name: &str) {
        if is_empty(name) {
            return;
        }
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let found = match name {
            "table" => self.nearest(|f| f.name == name, |_| false),
            "td" | "th" | "tr" | "thead" | "tbody" | "tfoot" => self.nearest(|f| f.name == name, |f| f.role == Role::Table),
            _ if is_block(name) || name == "li" => self.nearest(|f| f.name == name, |f| matches!(f.role, Role::Cell | Role::Table)),
            // Letters do not end the block that they began in.
            _ => self.nearest(|f| f.name == name, |f| f.role != Role::Letters),
        };
        if let Some(number) = found {
            self.pop_to(number);
        }
    }

    fn pop_to(&mut self, number: usize) {
        while self.frames.len() > number {
            let frame = self.frames.pop().unwrap();
            match frame.role {
                Role::Letters | Role::Rows => {}
                Role::Block => self.end_paragraph(),
                Role::Item => {
                    if self.room().item.is_some() {
                        self.paragraph();
                    }
                    self.end_paragraph();
                }
                Role::Cell => self.end_cell(),
                Role::Row => {
                    if let Some(making) = self.tables.last_mut() {
                        self.parts += making.end_row();
                    }
                }
                Role::Table => {
                    self.end_paragraph();
                    let made = self.tables.pop().and_then(|making| making.finish(self.width()));
                    self.room().blocks.extend(made.map(|t| Block::Table(Rc::new(t))));
                }
            }
            self.state = frame.before;
        }
    }

    fn end_cell(&mut self) {
        self.end_paragraph();
        let Some(room) = self.rooms.pop() else { return };
        let Some((mut cell, [columns, rows], width)) = room.cell else { return };
        cell.blocks = room.blocks;
        if cell.blocks.is_empty() {
            cell.blocks.push(table::blank());
        }
        if let Some(making) = self.tables.last_mut() {
            making.cell(cell, columns, rows, width);
        }
    }
}

/// Of a table, a column, a cell or a picture. Numbers without a unit are dots.
fn width(attrs: &Attrs, values: &Values, name: &str) -> Option<Length> {
    let styled = values.iter().rev().find(|v| v.0 == name).and_then(|v| css::length(&v.1, 11 * POINT));
    let plain = || attrs.get(name).filter(|v| !v.contains('%')).and_then(|_| attrs.number(name)).map(|n| Length::from(n) * DOT);
    styled.or_else(plain).filter(|w| *w > 0).map(|w| w.min(libdocument::length::LARGEST))
}

fn leads_out(link: &str) -> bool {
    let kind = link.split_once(':').map_or("", |l| l.0);
    link.len() <= LONGEST_LINK && !link.contains(char::is_control) && ["http", "https", "mailto", "tel", "ftp"].iter().any(|k| kind.eq_ignore_ascii_case(k))
}
