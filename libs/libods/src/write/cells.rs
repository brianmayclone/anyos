//! One table: columns, rows and cells. Everything that repeats is written once.
use super::{address, chart, condition, extras, formula, styles::Found, text::paragraphs, workbook::Losses};
use crate::formula::from_excel;
use alloc::{borrow::Cow, collections::{BTreeMap, BTreeSet}, format, string::{String, ToString}, vec::Vec};
use libnumfmt::{show, Locale};
use libopc::xml::Writer;
use libsheet::{chart::Chart, place::{COLUMNS, ROWS}, sheet::{Column, Look, Row}, Area, At, Cell, Error as Wrong, Sheet, StyleId, Value, Workbook};

pub struct Table<'a> {
    pub book: &'a Workbook,
    pub sheet: &'a Sheet,
    pub found: &'a mut Found,
    pub looks: &'a mut Vec<Look>,
    pub losses: &'a mut Losses,
    /// Areas with the name of what may be typed there
    pub validated: &'a [(Area, String)],
    pub place: usize,
    /// Charts by the cell in which they begin, with the names of their folders
    pub charts: &'a [(At, usize, &'a Chart)],
}

/// Areas sorted by their first row, of which those that a row meets are at hand.
struct Active<T> {
    waiting: Vec<(Area, T)>,
    now: Vec<(Area, T)>,
}

impl<T> Active<T> {
    fn new(mut all: Vec<(Area, T)>) -> Self {
        all.sort_by_key(|(area, _)| core::cmp::Reverse(area.first.row));
        Active { waiting: all, now: Vec::new() }
    }
    fn go(&mut self, row: u32) {
        self.now.retain(|(area, _)| area.last.row >= row);
        while self.waiting.last().is_some_and(|(area, _)| area.first.row <= row) {
            self.now.extend(self.waiting.pop().filter(|(area, _)| area.last.row >= row));
        }
    }
    fn cuts(&self, cuts: &mut BTreeSet<u32>) {
        for (area, _) in &self.now {
            cuts.extend([area.first.column, area.last.column + 1]);
        }
    }
    fn at(&self, column: u32) -> impl Iterator<Item = &(Area, T)> {
        self.now.iter().filter(move |(area, _)| (area.first.column..=area.last.column).contains(&column))
    }
}

/// Groups and the titles that repeat on every page, around columns or rows.
struct Around {
    group: &'static str,
    titles: &'static str,
    level: u8,
    titled: bool,
}

impl Around {
    fn go(&mut self, out: &mut Writer, level: u8, titled: bool) {
        if self.titled && (level != self.level || !titled) {
            out.end();
            self.titled = false;
        }
        while self.level > level {
            out.end();
            self.level -= 1;
        }
        while self.level < level {
            out.start(self.group);
            self.level += 1;
        }
        if titled && !self.titled {
            out.start(self.titles);
            self.titled = true;
        }
    }
}

fn style_name(style: StyleId) -> String {
    if style.0 == 0 { "Default".into() } else { format!("ce{}", style.0) }
}

impl Table<'_> {
    pub fn write(&mut self, out: &mut Writer) {
        let (book, sheet) = (self.book, self.sheet);
        out.start("table:table");
        out.attr("table:name", sheet.name());
        out.attr("table:style-name", &format!("ta{}", self.place));
        if sheet.protected {
            out.attr("table:protected", "true");
        }
        if let Some(area) = sheet.paper.area {
            out.attr("table:print-ranges", &address(book, sheet.id(), area, false));
        }
        self.columns(out);
        self.rows(out);
        extras::names(out, book, Some(sheet.id()));
        if !condition::rules(out, sheet, self.looks, book) {
            self.losses.add("condition", Some(sheet.id()));
        }
        out.end();
    }

    fn columns(&mut self, out: &mut Writer) {
        let sheet = self.sheet;
        let mut cuts: BTreeSet<u32> = sheet.columns.keys().flat_map(|at| [*at, at + 1]).collect();
        cuts.extend(sheet.rest.as_ref().map(|(from, _)| *from));
        cuts.extend(sheet.paper.repeat_columns.iter().flat_map(|(first, last)| [*first, last + 1]));
        cuts.extend([0, COLUMNS]);
        let cuts: Vec<u32> = cuts.into_iter().filter(|cut| *cut <= COLUMNS).collect();
        let mut around = Around { group: "table:table-column-group", titles: "table:table-header-columns", level: 0, titled: false };
        let usual = Column::default();
        let of = |at: u32| (sheet.column(at).unwrap_or(&usual), sheet.paper.repeat_columns.is_some_and(|(first, last)| (first..=last).contains(&at)));
        let mut at = 0;
        while at + 1 < cuts.len() {
            let (column, titled) = of(cuts[at]);
            let mut end = at + 1;
            while end + 1 < cuts.len() && of(cuts[end]) == (column, titled) {
                end += 1;
            }
            around.go(out, column.level.min(7), titled);
            out.start("table:table-column");
            let width = self.found.columns.place(column.width.unwrap_or(sheet.usual_width));
            out.attr("table:style-name", &format!("co{width}"));
            repeat(out, "table:number-columns-repeated", cuts[end] - cuts[at]);
            if column.hidden {
                out.attr("table:visibility", "collapse");
            }
            out.attr("table:default-cell-style-name", &style_name(column.style.unwrap_or_default()));
            out.end();
            at = end;
        }
        around.go(out, 0, false);
    }

    fn rows(&mut self, out: &mut Writer) {
        let sheet = self.sheet;
        let mut merged = Active::new(sheet.merged.iter().filter(|area| area.count() > 1).map(|area| (*area, ())).collect());
        let mut validated = Active::new(self.validated.to_vec());
        // Where a row differs from the one above
        let mut cuts: BTreeSet<u32> = BTreeSet::from([0, ROWS]);
        cuts.extend(sheet.rows().flat_map(|(at, _)| [at, at + 1]));
        cuts.extend(sheet.merged.iter().flat_map(|area| [area.first.row, area.first.row + 1, area.last.row + 1]));
        cuts.extend(self.validated.iter().flat_map(|(area, _)| [area.first.row, area.last.row + 1]));
        cuts.extend(sheet.paper.repeat_rows.iter().flat_map(|(first, last)| [*first, last + 1]));
        cuts.extend(sheet.notes.keys().chain(sheet.links.keys()).chain(self.charts.iter().map(|(at, ..)| at)).flat_map(|at| [at.row, at.row + 1]));
        let cuts: Vec<u32> = cuts.into_iter().filter(|cut| *cut <= ROWS).collect();
        let mut around = Around { group: "table:table-row-group", titles: "table:table-header-rows", level: 0, titled: false };
        let usual = Row::default();
        for pair in cuts.windows(2) {
            let (first, end) = (pair[0], pair[1]);
            let row = sheet.row(first).unwrap_or(&usual);
            around.go(out, row.level.min(7), sheet.paper.repeat_rows.is_some_and(|(from, to)| (from..=to).contains(&first)));
            merged.go(first);
            validated.go(first);
            out.start("table:table-row");
            let height = self.found.rows.place((row.height.unwrap_or(sheet.usual_height), row.height.is_none()));
            out.attr("table:style-name", &format!("ro{height}"));
            repeat(out, "table:number-rows-repeated", end - first);
            if row.hidden || row.filtered {
                out.attr("table:visibility", if row.hidden { "collapse" } else { "filter" });
            }
            self.cells(out, first, row, &merged, &validated);
            out.end();
        }
        around.go(out, 0, false);
    }

    fn cells(&mut self, out: &mut Writer, at: u32, row: &Row, merged: &Active<()>, validated: &Active<String>) {
        let sheet = self.sheet;
        let line = Area { first: At::new(at, 0), last: At::new(at, COLUMNS - 1) };
        let notes: BTreeMap<u32, &(String, String)> = sheet.notes.range(line.first..=line.last).map(|(at, note)| (at.column, note)).collect();
        let links: BTreeMap<u32, &String> = sheet.links.range(line.first..=line.last).map(|(at, link)| (at.column, link)).collect();
        let mut cuts = BTreeSet::from([0, COLUMNS]);
        cuts.extend(row.cells().iter().map(|(column, _)| *column).chain(notes.keys().copied()).chain(links.keys().copied()).flat_map(|c| [c, c + 1]));
        cuts.extend(self.charts.iter().filter(|(place, ..)| place.row == at).flat_map(|(place, ..)| [place.column, place.column + 1]));
        merged.cuts(&mut cuts);
        // The cell in the corner stands alone.
        cuts.extend(merged.now.iter().filter(|(area, _)| area.first.row == at).map(|(area, _)| area.first.column + 1));
        validated.cuts(&mut cuts);
        if row.style.is_some() {
            // Whether a style has to be named depends on the column.
            cuts.extend(sheet.columns.keys().flat_map(|c| [*c, c + 1]).chain(sheet.rest.as_ref().map(|(from, _)| *from)));
        }
        let mut cells = row.cells().iter().peekable();
        let mut from = 0;
        for end in cuts.into_iter().filter(|cut| (1..=COLUMNS).contains(cut)) {
            let cell = cells.next_if(|(column, _)| *column == from).map(|(_, cell)| cell);
            let area = merged.at(from).next().map(|(area, _)| *area);
            let corner = area.filter(|area| area.first == At::new(at, from));
            out.start(if area.is_some() && corner.is_none() { "table:covered-table-cell" } else { "table:table-cell" });
            repeat(out, "table:number-columns-repeated", end - from);
            let of_column = sheet.column(from).and_then(|column| column.style).unwrap_or_default();
            let style = cell.map(|cell| cell.style).or(row.style).unwrap_or(of_column);
            if style != of_column {
                out.attr("table:style-name", &style_name(style));
            }
            let mut names = validated.at(from).map(|(_, name)| name);
            if let Some(name) = names.next() {
                out.attr("table:content-validation-name", name);
                if names.any(|other| other != name) {
                    self.losses.add("validation", Some(sheet.id()));
                }
            }
            if let Some(area) = corner {
                out.attr("table:number-columns-spanned", &area.columns().to_string());
                out.attr("table:number-rows-spanned", &area.rows().to_string());
            }
            self.content(out, At::new(at, from), cell, style, notes.get(&from).copied(), links.get(&from).copied());
            out.end();
            from = end;
        }
    }

    fn content(&mut self, out: &mut Writer, at: At, cell: Option<&Cell>, style: StyleId, note: Option<&(String, String)>, link: Option<&String>) {
        let empty = Value::Empty;
        let value = cell.map_or(&empty, |cell| &cell.value);
        let own = cell.and_then(|cell| cell.formula.as_deref());
        match (own, value) {
            (Some(own), _) => {
                if let Some(area) = own.array {
                    out.attr("table:number-matrix-columns-spanned", &area.columns().to_string());
                    out.attr("table:number-matrix-rows-spanned", &area.rows().to_string());
                }
                out.attr("table:formula", &formula(own, self.book));
            }
            // An error that stands there without a formula
            (None, Value::Error(error)) => out.attr("table:formula", &format!("of:={}", error.code())),
            _ => {}
        }
        let kind = |out: &mut Writer, kind: &str| out.attr("office:value-type", kind);
        let text: Cow<str> = match value {
            Value::Empty => Cow::Borrowed(""),
            Value::Number(number) => {
                let code = &self.book.styles.get(style).format;
                kind(out, if code.ends_with('%') { "percentage" } else { "float" });
                out.attr("office:value", &super::number(*number));
                Cow::Owned(show(*number, code, Locale::of("en"), self.book.from_1904).text)
            }
            Value::Bool(on) => {
                kind(out, "boolean");
                out.attr("office:boolean-value", if *on { "true" } else { "false" });
                Cow::Borrowed(if *on { "TRUE" } else { "FALSE" })
            }
            Value::Text(text) => {
                kind(out, "string");
                if own.is_some() {
                    out.attr("office:string-value", text);
                }
                Cow::Borrowed(text)
            }
            Value::Error(error) => {
                kind(out, "string");
                out.attr("office:string-value", "");
                out.attr("calcext:value-type", "error");
                Cow::Borrowed(if *error == Wrong::Circle { "Err:522" } else { error.code() })
            }
        };
        for (_, number, one) in self.charts.iter().filter(|(place, ..)| *place == at) {
            chart::frame(out, one, *number, self.sheet, self.book);
        }
        if let Some((author, text)) = note {
            out.start("office:annotation");
            if !author.is_empty() {
                out.start("dc:creator");
                out.text(author);
                out.end();
            }
            paragraphs(out, text, &[], None);
            out.end();
        }
        let runs: Vec<(u32, usize)> = match (value, self.sheet.runs.get(&at)) {
            (Value::Text(_), Some(runs)) => runs.iter().map(|(from, font)| (*from, self.found.fonts.place(font.clone()))).collect(),
            _ => Vec::new(),
        };
        let link = link.map(|link| match link.strip_prefix('#').and_then(from_excel) {
            // `#Sheet!A1` is `#Sheet.A1` here.
            Some(place) if place.starts_with("of:=[") => format!("#{}", place[5..].trim_end_matches(']')),
            _ => link.clone(),
        });
        if !value.is_empty() || link.is_some() {
            paragraphs(out, &text, &runs, link.as_deref());
        }
    }
}

fn repeat(out: &mut Writer, name: &str, count: u32) {
    if count > 1 {
        out.attr(name, &count.to_string());
    }
}
