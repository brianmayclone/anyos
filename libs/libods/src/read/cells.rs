//! One table with its columns, rows and cells.
use super::{chart::Frame, condition::{self, read_formula, split}, extras, styles::Styles, text::Text, units::{date, duration}, workbook::Losses};
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Copies, Error};
use libsheet::{formula::{Body, Expr}, place::{COLUMNS, ROWS}, sheet::Column, Area, At, Error as Wrong, Sheet, SheetId, StyleId, Value, Workbook};

const MOST_CELLS: usize = 8_000_000;
/// More empty cells with a look than this are the rest of a row, not something that somebody made.
const MOST_BLANK: u32 = 2_000;
const MOST_BLANK_CELLS: usize = 500_000;
/// So many rows in one piece can have a height or a look of their own.
const MOST_ROWS: u32 = 100_000;

pub struct Table<'a> {
    pub book: &'a mut Workbook,
    pub id: SheetId,
    pub styles: &'a mut Styles,
    pub losses: &'a mut Losses,
    /// Areas by the name of what may be typed there
    pub validated: &'a mut BTreeMap<(String, SheetId), Vec<Area>>,
    pub cells: &'a mut usize,
    pub copies: &'a mut Copies,
    pub no_results: &'a mut bool,
    pub row: u32,
    pub column: u32,
    pub level: u8,
    pub hidden_group: bool,
    /// Pictures and charts. Where they are can only be told when all rows and columns are known.
    pub frames: Vec<Frame>,
}

/// What a cell element says, before it is known how often it is repeated.
struct Found {
    value: Value,
    formula: Option<String>,
    style: Option<StyleId>,
    text: Text,
    note: Option<(String, String)>,
    array: Option<(u32, u32)>,
    span: (u32, u32),
    validation: Option<String>,
}

fn count(tag: &Tag, name: &str) -> u32 {
    tag.attr("table", name).and_then(|n| n.parse().ok()).unwrap_or(1).max(1)
}

impl Table<'_> {
    fn sheet(&mut self) -> Result<&mut Sheet, Error> {
        self.book.sheet_mut(self.id).ok_or(Error::Damaged)
    }

    /// Everything inside the `table:table` that was just started.
    pub fn read(&mut self, reader: &mut Reader) -> Result<(), Error> {
        let outside = reader.depth() - 1;
        // Groups that are open, with the depth of each
        let mut groups: Vec<(usize, bool)> = Vec::new();
        let mut titles: Option<(usize, bool, u32)> = None;
        while reader.depth() > outside {
            let tag = match reader.next()? {
                Event::Start(tag) => tag,
                Event::Eof => return Err(Error::Damaged),
                _ => {
                    if groups.last().is_some_and(|(depth, _)| *depth > reader.depth()) {
                        groups.pop();
                        self.group(&groups);
                    }
                    if let Some((_, rows, first)) = titles.take_if(|(depth, ..)| *depth > reader.depth()) {
                        let end = if rows { self.row } else { self.column };
                        let paper = &mut self.sheet()?.paper;
                        let place = if rows { &mut paper.repeat_rows } else { &mut paper.repeat_columns };
                        // Groups may cut the titles into pieces.
                        let first = place.filter(|(_, last)| last + 1 == first).map_or(first, |(first, _)| first);
                        *place = (end > first).then(|| (first, end - 1));
                    }
                    continue;
                }
            };
            match tag.key() {
                ("table", "table-column-group" | "table-row-group") => {
                    groups.push((reader.depth(), tag.attr("table", "display") == Some("false")));
                    self.group(&groups);
                }
                ("table", "table-header-rows") => titles = Some((reader.depth(), true, self.row)),
                ("table", "table-header-columns") => titles = Some((reader.depth(), false, self.column)),
                ("table", "table-columns" | "table-rows") => {}
                ("table", "table-column") => self.columns(&tag)?,
                ("table", "table-row") => self.rows(&tag, reader)?,
                ("table", "named-expressions") => extras::names(reader, self.book, Some(self.id))?,
                ("table", "shapes") => {
                    let outside = reader.depth() - 1;
                    while reader.depth() > outside {
                        let Event::Start(tag) = reader.next()? else { continue };
                        self.frame(&tag, reader, None)?;
                    }
                }
                ("calcext", "conditional-formats") => {
                    let outside = reader.depth() - 1;
                    while reader.depth() > outside {
                        let Event::Start(tag) = reader.next()? else { continue };
                        let mut rules = core::mem::take(&mut self.sheet()?.rules);
                        if !condition::rules(&tag, reader, self.book, self.id, self.styles, &mut rules)? {
                            self.losses.add("condition", Some(self.id));
                        }
                        self.sheet()?.rules = rules;
                    }
                }
                ("table", "table-source" | "scenario") | ("office", "dde-source") => {
                    self.losses.add("part", Some(self.id));
                    reader.skip()?;
                }
                _ => reader.skip()?,
            }
        }
        Ok(())
    }

    fn group(&mut self, groups: &[(usize, bool)]) {
        self.level = groups.len().min(7) as u8;
        self.hidden_group = groups.iter().any(|(_, hidden)| *hidden);
    }

    fn columns(&mut self, tag: &Tag) -> Result<(), Error> {
        let first = self.column.min(COLUMNS);
        let end = first.saturating_add(count(tag, "number-columns-repeated")).min(COLUMNS);
        self.column = end;
        let width = tag.attr("table", "style-name").and_then(|name| self.styles.get("table-column", name)).and_then(|own| own.length);
        let style = tag.attr("table", "default-cell-style-name").map(|name| self.styles.cell(name, self.book)).filter(|style| style.0 != 0);
        let hidden = matches!(tag.attr("table", "visibility"), Some("collapse" | "filter")) || self.hidden_group;
        let level = self.level;
        let sheet = self.sheet()?;
        // The many columns behind the used ones show how wide a column usually is.
        if let Some(width) = width.filter(|_| end - first > 1000) {
            sheet.usual_width = width;
        }
        let column = Column { width: width.filter(|w| *w > 0), hidden, style, level };
        if end == COLUMNS && first < end {
            sheet.rest = Some((first, column));
        } else {
            sheet.columns.extend((first..end).map(|at| (at, column.clone())));
        }
        Ok(())
    }

    /// Columns that are as wide as all others say nothing.
    pub fn tidy(&mut self) -> Result<(), Error> {
        let sheet = self.sheet()?;
        let usual = sheet.usual_width;
        let plain = |column: &mut Column| column.width = column.width.filter(|w| *w != usual);
        sheet.columns.values_mut().for_each(plain);
        sheet.columns.retain(|_, column| *column != Column::default());
        if let Some((_, column)) = &mut sheet.rest {
            plain(column);
        }
        sheet.rest.take_if(|(_, column)| *column == Column::default());
        Ok(())
    }

    fn rows(&mut self, tag: &Tag, reader: &mut Reader) -> Result<(), Error> {
        let first = self.row;
        let end = first.saturating_add(count(tag, "number-rows-repeated")).min(ROWS);
        self.row = end;
        let default = tag.attr("table", "default-cell-style-name").map(|name| self.styles.cell(name, self.book));
        let own = tag.attr("table", "style-name").and_then(|name| self.styles.get("table-row", name));
        let height = own.filter(|own| !own.automatic).and_then(|own| own.length).filter(|h| *h > 0);
        // The many rows below the used ones show how high a row usually is.
        if let Some(usual) = own.filter(|own| own.automatic && end == ROWS && end - first > 1000).and_then(|own| own.length).filter(|h| *h > 0) {
            self.sheet()?.usual_height = usual;
        }
        let visibility = tag.attr("table", "visibility");
        let (hidden, filtered) = (visibility == Some("collapse") || self.hidden_group, visibility == Some("filter"));
        let level = self.level;
        if first < end && (height.is_some() || hidden || filtered || level > 0) && end - first <= MOST_ROWS {
            let sheet = self.sheet()?;
            for row in first..end {
                let row = sheet.row_mut(row);
                (row.height, row.hidden, row.filtered, row.level) = (height, hidden, filtered, level);
            }
        }
        let outside = reader.depth() - 1;
        let mut column = 0;
        let mut blank = Vec::new();
        while reader.depth() > outside {
            let Event::Start(tag) = reader.next()? else { continue };
            if !matches!(tag.key(), ("table", "table-cell" | "covered-table-cell")) {
                reader.skip()?;
                continue;
            }
            let last = u32::min(COLUMNS, column + count(&tag, "number-columns-repeated").min(COLUMNS));
            let mut found = self.cell(&tag, reader, At::new(first.min(ROWS - 1), column.min(COLUMNS - 1)))?;
            found.style = found.style.or(default);
            if first < end && column < last {
                let area = Area { first: At::new(first, column), last: At::new(end - 1, last - 1) };
                if self.around(&found, area)? {
                    self.put(&found, area)?;
                } else {
                    blank.push((area, found.style));
                }
            }
            column = last;
        }
        self.blank(&blank)
    }

    fn of_column(&self, column: u32) -> StyleId {
        self.book.sheet(self.id).and_then(|s| s.column(column)).and_then(|c| c.style).unwrap_or_default()
    }

    /// The empty cells of a row, which only have a look. Without one they look like their column.
    fn blank(&mut self, cells: &[(Area, Option<StyleId>)]) -> Result<(), Error> {
        // A long rest shows how the whole row looks.
        let whole = cells.last().filter(|(area, _)| area.columns() > MOST_BLANK && area.last.column == COLUMNS - 1 && area.rows() <= MOST_ROWS);
        let whole = whole.and_then(|(area, style)| style.filter(|style| *style != self.of_column(area.first.column)).map(|style| (*area, style)));
        if let Some((area, style)) = whole {
            let sheet = self.sheet()?;
            (area.first.row..=area.last.row).for_each(|row| sheet.row_mut(row).style = Some(style));
        }
        for (area, style) in cells {
            if style.is_none() && whole.is_none() || whole.is_some_and(|(_, row)| *style == Some(row)) {
                continue;
            }
            let own = |column: u32| style.unwrap_or_else(|| self.of_column(column));
            let usual = |column: u32| whole.map_or_else(|| self.of_column(column), |(_, style)| style);
            let columns: Vec<(u32, StyleId)> = (area.first.column..=area.last.column).map(|column| (column, own(column))).filter(|(column, style)| *style != usual(*column)).collect();
            if columns.is_empty() {
                continue;
            }
            let count = columns.len() * area.rows() as usize;
            if columns.len() > MOST_BLANK as usize || count > MOST_BLANK_CELLS {
                self.losses.add("style", Some(self.id));
                continue;
            }
            self.count(count)?;
            for row in area.first.row..=area.last.row {
                for (column, style) in &columns {
                    self.book.load_value(self.id, At::new(row, *column), Value::Empty, *style);
                }
            }
        }
        Ok(())
    }

    fn count(&mut self, more: usize) -> Result<(), Error> {
        *self.cells = self.cells.saturating_add(more);
        if *self.cells > MOST_CELLS { Err(Error::TooLarge) } else { Ok(()) }
    }

    fn frame(&mut self, tag: &Tag, reader: &mut Reader, cell: Option<At>) -> Result<(), Error> {
        match Frame::read(tag, reader, cell)? {
            Some(frame) if self.frames.len() < 10_000 => self.frames.push(frame),
            _ => self.losses.add("drawing", Some(self.id)),
        }
        Ok(())
    }

    fn cell(&mut self, tag: &Tag, reader: &mut Reader, at: At) -> Result<Found, Error> {
        let mut found = Found {
            value: Value::Empty,
            formula: tag.attr("table", "formula").map(String::from),
            style: tag.attr("table", "style-name").map(|name| self.styles.cell(name, self.book)),
            text: Text::default(),
            note: None,
            array: tag.attr("table", "number-matrix-rows-spanned").map(|_| (count(tag, "number-matrix-rows-spanned"), count(tag, "number-matrix-columns-spanned"))),
            span: (count(tag, "number-rows-spanned"), count(tag, "number-columns-spanned")),
            validation: tag.attr("table", "content-validation-name").map(String::from),
        };
        let outside = reader.depth() - 1;
        while reader.depth() > outside {
            let Event::Start(tag) = reader.next()? else { continue };
            match tag.key() {
                ("text", "p" | "h") => found.text.paragraph(reader)?,
                ("office", "annotation") => found.note = Some(note(reader)?),
                ("table", "detective") => reader.skip()?,
                _ => self.frame(&tag, reader, Some(at))?,
            }
        }
        found.value = self.value(tag, &found.text.all);
        Ok(found)
    }

    fn value(&self, tag: &Tag, text: &str) -> Value {
        let number = || tag.attr("office", "value").and_then(|n| n.trim().parse::<f64>().ok());
        if tag.attr("calcext", "value-type") == Some("error") {
            return Value::Error(error(text));
        }
        let value = match tag.attr("office", "value-type") {
            Some("float" | "percentage" | "currency") => number(),
            Some("date") => tag.attr("office", "date-value").and_then(|text| date(text, self.book.from_1904)),
            Some("time") => tag.attr("office", "time-value").and_then(duration),
            Some("boolean") => return Value::Bool(tag.attr("office", "boolean-value") == Some("true")),
            Some("string") => return Value::text(tag.attr("office", "string-value").unwrap_or(text)),
            _ => None,
        };
        match value {
            Some(number) => Value::number(number),
            None if text.is_empty() => Value::Empty,
            None => Value::text(text),
        }
    }

    /// What belongs to the cell but is kept elsewhere. `true` if there is a value as well.
    fn around(&mut self, found: &Found, area: Area) -> Result<bool, Error> {
        let at = area.first;
        if let Some(name) = &found.validation {
            add_area(self.validated.entry((name.clone(), self.id)).or_default(), area);
        }
        if found.span != (1, 1) {
            let last = At::new(at.row.saturating_add(found.span.0 - 1).min(ROWS - 1), at.column.saturating_add(found.span.1 - 1).min(COLUMNS - 1));
            let merged = &mut self.sheet()?.merged;
            if merged.len() < 65_536 {
                merged.push(Area { first: at, last });
            }
        }
        if let Some(note) = &found.note {
            self.sheet()?.notes.insert(at, note.clone());
        }
        if let Some(link) = &found.text.link {
            // `#Sheet.A1` is `#Sheet!A1` everywhere else.
            let place = link.strip_prefix('#').and_then(|place| crate::formula::to_excel(&alloc::format!("of:=[${}]", place.trim_start_matches('$'))));
            let link = place.map_or_else(|| link.clone(), |place| alloc::format!("#{place}"));
            self.sheet()?.links.insert(at, link);
        }
        Ok(!found.value.is_empty() || found.formula.is_some())
    }

    fn put(&mut self, found: &Found, area: Area) -> Result<(), Error> {
        let at = area.first;
        let style = found.style.unwrap_or_else(|| self.of_column(at.column));
        self.count(usize::try_from(area.count()).unwrap_or(usize::MAX))?;
        if let Some(text) = &found.formula {
            let tree = read_formula(self.book, self.id, text);
            // `=#N/A` is how an error is written that nobody calculates.
            if let (Body::Tree(Expr::Error(error)), None) = (&tree.body, found.array) {
                area.cells().for_each(|cell| self.book.load_value(self.id, cell, Value::Error(*error), style));
                return Ok(());
            }
            // Errors are only written as people see them, in their language.
            *self.no_results |= matches!(found.value, Value::Error(_)) || (found.value.is_empty() && found.text.all.is_empty());
            let mut parts = 0;
            tree.tree().into_iter().for_each(|tree| tree.each(&mut |_| parts += 1));
            self.copies.take((area.count() as usize - 1).saturating_mul(parts))?;
            for cell in area.cells() {
                // A repeated formula is written once and means the same relative cells.
                let mut tree = if cell == at { tree.clone() } else { tree.copied(i64::from(cell.row - at.row), i64::from(cell.column - at.column)) };
                if let Some((rows, columns)) = found.array {
                    let last = cell.moved(i64::from(rows) - 1, i64::from(columns) - 1).unwrap_or(cell);
                    tree.array = Some(Area { first: cell, last });
                }
                self.book.load_tree(self.id, cell, tree, found.value.clone(), style);
            }
            return Ok(());
        }
        let font = &self.book.styles.get(style).font;
        let runs = if matches!(found.value, Value::Text(_)) { found.text.fonts(self.styles, font) } else { Vec::new() };
        self.copies.take((area.count() as usize).saturating_mul(runs.len()))?;
        for cell in area.cells() {
            self.book.load_value(self.id, cell, found.value.clone(), style);
            if !runs.is_empty() {
                self.sheet()?.runs.insert(cell, runs.clone());
            }
        }
        Ok(())
    }

    /// Print area and protection, which stand at the table itself.
    pub fn attributes(&mut self, tag: &Tag) -> Result<(), Error> {
        let area = tag.attr("table", "print-ranges").and_then(|text| condition::address(self.book, self.id, split(text).first()?)).map(|(_, area)| area);
        let sheet = self.sheet()?;
        sheet.protected = tag.attr("table", "protected") == Some("true");
        sheet.paper.area = area.filter(|_| tag.attr("table", "print") != Some("false"));
        Ok(())
    }
}

fn error(text: &str) -> Wrong {
    match text.trim() {
        "Err:503" => Wrong::Num,
        "Err:522" | "Err:523" => Wrong::Circle,
        "#NV" | "#N/D" | "#N/B" => Wrong::NotAvailable,
        "#BEZUG!" | "#REF" | "#RIF!" | "#VERW!" => Wrong::Ref,
        "#ZAHL!" | "#NOMBRE!" | "#NUM" | "#GETAL!" => Wrong::Num,
        "#NOM?" | "#NOME?" | "#NAAM?" => Wrong::Name,
        text => Wrong::from_code(text).unwrap_or(Wrong::Value),
    }
}

/// Adds an area and joins it with the one above when both have the same columns.
fn add_area(areas: &mut Vec<Area>, area: Area) {
    let fits = |a: &&mut Area| a.last.row + 1 == area.first.row && a.first.column == area.first.column && a.last.column == area.last.column;
    if let Some(above) = areas.iter_mut().rev().take(64).find(fits) {
        above.last.row = area.last.row;
    } else if areas.len() < 65_536 {
        areas.push(area);
    }
}

fn note(reader: &mut Reader) -> Result<(String, String), Error> {
    let mut author = String::new();
    let mut text = Text::default();
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key() {
            ("dc", "creator") => author = reader.text()?,
            ("text", "p") => text.paragraph(reader)?,
            ("text", "list" | "list-item") => {}
            _ => reader.skip()?,
        }
    }
    Ok((author, text.all))
}
