//! Typing, clearing and the look of cells, widths and heights.
use super::{Document, Refused};
use crate::{formula::{self, names, Expr, Formula, Grammar, Operator, Wrong}, place::{Area, At, COLUMNS, ROWS}, sheet::{Cell, Column, Sheet, SheetId}, style::{Style, StyleId}, value::{Error, Value}, workbook::Workbook};
use alloc::{boxed::Box, collections::BTreeMap, string::String, sync::Arc, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clear {
    Contents,
    Looks,
    All,
}

/// What a typed text is.
pub(crate) enum Meaning {
    Empty,
    Number(f64, Option<String>),
    Bool(bool),
    Error(Error),
    Formula(Formula),
    Text,
}

pub(crate) fn meaning(book: &Workbook, sheet: SheetId, text: &str, grammar: Grammar) -> Result<Meaning, Wrong> {
    if text.is_empty() {
        return Ok(Meaning::Empty);
    }
    if let Some(rest) = text.strip_prefix('=').filter(|r| !r.trim().is_empty()) {
        return formula::read(book, sheet, rest, grammar).map(Meaning::Formula);
    }
    if let Some(input) = libnumfmt::input::read(text, book.locale, libm::floor(book.now) as i64) {
        // Workbooks that count from 1904 have other numbers for days
        let is_day = input.format.as_deref().is_some_and(|f| f.contains('y') || f.contains("mmm") || f.contains('d'));
        let number = if is_day && book.from_1904 { input.number - 1462.0 } else { input.number };
        if number >= 0.0 || !is_day {
            return Ok(Meaning::Number(number, input.format));
        }
    }
    let word = text.trim();
    if let Some(value) = names::boolean(&word.to_uppercase(), grammar.words) {
        return Ok(Meaning::Bool(value));
    }
    if word.starts_with('#') {
        if let Ok(formula) = formula::read(book, sheet, word, grammar) {
            if let Some(Expr::Error(error)) = formula.tree() {
                return Ok(Meaning::Error(*error));
            }
        }
    }
    // `+A1` and `-A1` are formulas for people who come from a calculator
    if text.starts_with(['+', '-']) && text.len() > 1 {
        if let Ok(formula) = formula::read(book, sheet, text, grammar) {
            let mut names = false;
            formula.tree().into_iter().for_each(|t| t.each(&mut |e| names |= matches!(e, Expr::Name(..) | Expr::Unknown(..))));
            if !names {
                return Ok(Meaning::Formula(formula));
            }
        }
    }
    Ok(Meaning::Text)
}

/// The format that a new formula gets from its function or from the first cell it reads.
fn format_of(book: &Workbook, sheet: SheetId, tree: &Expr) -> Option<Arc<str>> {
    let with_format = |f: &str| Some(Arc::from(f)).filter(|_| f != "General" && f != "@");
    match tree {
        Expr::Cell(id, point) => with_format(&book.styles.get(book.sheet(id.unwrap_or(sheet))?.style(point.at)).format),
        Expr::Area(id, one, _) => with_format(&book.styles.get(book.sheet(id.unwrap_or(sheet))?.style(one.at)).format),
        Expr::Minus(one) | Expr::Plus(one) | Expr::Paren(one) => format_of(book, sheet, one),
        Expr::Two(operator @ (Operator::Add | Operator::Subtract), one, other) => {
            let (first, second) = (format_of(book, sheet, one), format_of(book, sheet, other));
            let is_date = |f: &Option<Arc<str>>| f.as_ref().is_some_and(|f| libnumfmt::code::is_date(f));
            // Days between two dates are a number
            if is_date(&first) && is_date(&second) && *operator == Operator::Subtract { None } else { first.or(second) }
        }
        Expr::Call(function, list) => match function.definition().english {
            "TODAY" | "DATE" | "EDATE" | "EOMONTH" | "WORKDAY" | "WORKDAY.INTL" | "DATEVALUE" => Some(Arc::from("m/d/yyyy")),
            "NOW" => Some(Arc::from("m/d/yyyy h:mm")),
            "TIME" | "TIMEVALUE" => Some(Arc::from("h:mm")),
            "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "SUBTOTAL" => format_of(book, sheet, list.last()?),
            "PMT" | "PV" | "FV" | "NPV" | "IPMT" | "PPMT" => with_format(book.locale.currency_format()),
            _ => None,
        },
        _ => None,
    }
}

impl Document {
    /// The text to change in a cell.
    pub fn typed(&self, sheet: SheetId, at: At, grammar: Grammar) -> String {
        self.book.sheet(sheet).map_or(String::new(), |s| crate::show::typed(&self.book, s, at, grammar))
    }

    /// Takes over what was typed. Only a formula can be wrong.
    pub fn type_in(&mut self, sheet: SheetId, at: At, text: &str, grammar: Grammar) -> Result<(), Wrong> {
        if !at.inside() || self.cuts(sheet, Area::cell(at), false) {
            return Err(Wrong { at: 0 });
        }
        self.write(sheet, at, text, grammar)?;
        self.finish(sheet, Area::cell(at), &[(sheet, Area::cell(at))]);
        Ok(())
    }

    /// The same without calculating.
    pub(super) fn write(&mut self, id: SheetId, at: At, text: &str, grammar: Grammar) -> Result<(), Wrong> {
        let Some(sheet) = self.book.sheet(id) else { return Err(Wrong { at: 0 }) };
        let mut style = sheet.style(at);
        let format = self.book.styles.get(style).format.clone();
        let mut cell = Cell::default();
        let mut wanted: Option<Arc<str>> = None;
        let meaning = match text.strip_prefix('\'') {
            Some(_) => Meaning::Text,
            None if *format == *"@" && !text.is_empty() => Meaning::Text,
            None => meaning(&self.book, id, text, grammar)?,
        };
        match meaning {
            Meaning::Empty => {}
            Meaning::Number(number, input) => {
                let percent = format.contains('%') && input.is_none() && libm::fabs(number) >= 1.0;
                cell.value = Value::Number(if percent { number / 100.0 } else { number });
                wanted = input.map(Arc::from);
            }
            Meaning::Bool(value) => cell.value = Value::Bool(value),
            Meaning::Error(error) => cell.value = Value::Error(error),
            Meaning::Text => cell.value = Value::text(text.strip_prefix('\'').unwrap_or(text)),
            Meaning::Formula(mut formula) => {
                wanted = formula.tree().and_then(|t| format_of(&self.book, id, t));
                if formula.wants_array() {
                    formula.array = Some(Area::cell(at));
                }
                cell.formula = Some(Box::new(formula));
            }
        }
        if let Some(wanted) = wanted.filter(|_| *format == *"General") {
            style = self.book.styles.changed(style, |s| s.format = wanted);
        }
        cell.style = style;
        let blank = cell.is_blank() && self.book.sheet(id).is_some_and(|s| s.cell(at).is_none());
        if self.book.sheet(id).is_some_and(|s| s.runs.contains_key(&at)) {
            self.keep_frame(id);
            self.book.sheet_mut(id).into_iter().for_each(|s| {
                s.runs.remove(&at);
            });
        }
        if !blank {
            self.put((id, at), Some(cell));
        }
        Ok(())
    }

    /// Cells of an array formula stay unless the whole formula is inside.
    pub fn clear(&mut self, sheet: SheetId, areas: &[Area], what: Clear) {
        let Some(s) = self.book.sheet(sheet) else { return };
        let held: Vec<Area> = self.book.links.arrays.iter().filter(|((id, _), a)| *id == sheet && a.count() > 1 && !areas.iter().any(|area| area.covers(a))).map(|a| *a.1).collect();
        let mut old: BTreeMap<At, Cell> = BTreeMap::new();
        for area in areas {
            old.extend(s.cells(*area).filter(|(at, _)| what == Clear::Looks || !held.iter().any(|h| h.contains(*at))).map(|(at, c)| (at, c.clone())));
        }
        let inside = |at: &At| areas.iter().any(|a| a.contains(*at));
        let more = s.runs.keys().any(inside) || what != Clear::Contents && (s.links.keys().any(inside) || s.notes.keys().any(inside)) || what != Clear::Contents && areas.iter().any(|a| a.whole_columns() || a.whole_rows());
        if more {
            self.keep_frame(sheet);
            if let Some(s) = self.book.sheet_mut(sheet) {
                s.runs.retain(|at, _| !inside(at));
                if what == Clear::All {
                    s.links.retain(|at, _| !inside(at));
                    s.notes.retain(|at, _| !inside(at));
                }
            }
            if what != Clear::Contents {
                self.style_lines(sheet, areas, &mut |_, _| None);
            }
        }
        let mut changed = Vec::new();
        for (at, mut cell) in old {
            let new = match what {
                Clear::Contents => {
                    let style = cell.style;
                    let plain = style == StyleId(0);
                    (cell.value, cell.formula) = (Value::Empty, None);
                    (!plain).then_some(cell)
                }
                Clear::Looks => {
                    cell.style = StyleId(0);
                    (!cell.is_blank()).then_some(cell)
                }
                Clear::All => None,
            };
            self.put((sheet, at), new);
            if what != Clear::Looks {
                changed.push((sheet, Area::cell(at)));
            }
        }
        let shown = areas.iter().copied().reduce(|a, b| a.with(&b)).unwrap_or(Area::cell(At::new(0, 0)));
        self.finish(sheet, shown, &changed);
    }

    /// Changes the look. Whole columns and rows also change the cells that are typed later.
    pub fn restyle(&mut self, sheet: SheetId, areas: &[Area], change: &mut dyn FnMut(&mut Style)) {
        let mut known: BTreeMap<StyleId, StyleId> = BTreeMap::new();
        let mut new = |book: &mut Workbook, old: StyleId| *known.entry(old).or_insert_with(|| book.styles.changed(old, &mut *change));
        if areas.iter().any(|a| a.whole_columns() || a.whole_rows()) {
            self.keep_frame(sheet);
            self.style_lines(sheet, areas, &mut |book, old| Some(new(book, old)));
        }
        let mut done: Vec<Area> = Vec::new();
        for area in areas {
            let whole = area.whole_columns() || area.whole_rows();
            let Some(s) = self.book.sheet(sheet) else { return };
            let mut places: Vec<At> = s.cells(*area).map(|c| c.0).collect();
            if !whole {
                places = area.cells().collect();
            } else if area.whole_columns() && !area.whole_rows() {
                // Rows with a look of their own go before the column
                let styled: Vec<u32> = s.rows().filter(|r| r.1.style.is_some()).map(|r| r.0).collect();
                places.extend(styled.into_iter().flat_map(|row| (area.first.column..=area.last.column).map(move |c| At::new(row, c))));
                places.sort_unstable();
                places.dedup();
            }
            for at in places {
                if done.iter().any(|d| d.contains(at)) {
                    continue;
                }
                let Some(s) = self.book.sheet(sheet) else { return };
                let mut cell = s.cell(at).cloned().unwrap_or_default();
                // The line has the new look already
                let old = if s.cell(at).is_some() { cell.style } else { s.style(at) };
                cell.style = new(&mut self.book, old);
                self.put((sheet, at), Some(cell));
            }
            done.push(*area);
        }
        let shown = areas.iter().copied().reduce(|a, b| a.with(&b)).unwrap_or(Area::cell(At::new(0, 0)));
        // Another format can mean other numbers
        let changed: Vec<(SheetId, Area)> = if self.book.as_shown { areas.iter().map(|a| (sheet, *a)).collect() } else { Vec::new() };
        self.finish(sheet, shown, &changed);
    }

    /// Changes the look that whole columns and rows give to cells that do not exist.
    fn style_lines(&mut self, id: SheetId, areas: &[Area], new: &mut dyn FnMut(&mut Workbook, StyleId) -> Option<StyleId>) {
        for area in areas {
            let Some(place) = self.book.sheets.iter().position(|s| s.id() == id) else { return };
            if area.whole_columns() {
                let mut columns = core::mem::take(&mut self.book.sheets[place].columns);
                let mut rest = self.book.sheets[place].rest.take();
                let book = &mut self.book;
                for_columns(&mut columns, &mut rest, area.first.column, area.last.column, &mut |c| c.style = new(book, c.style.unwrap_or_default()).filter(|s| *s != StyleId(0)));
                let sheet = &mut self.book.sheets[place];
                (sheet.columns, sheet.rest) = (columns, rest);
                if area.whole_rows() {
                    let rows: Vec<(u32, StyleId)> = sheet.rows().filter_map(|(n, r)| Some((n, r.style?))).collect();
                    for (row, old) in rows {
                        let style = new(&mut self.book, old);
                        self.book.sheets[place].row_mut(row).style = style;
                    }
                }
            } else if area.whole_rows() {
                for row in area.first.row..=area.last.row {
                    let old = self.book.sheets[place].row(row).and_then(|r| r.style).unwrap_or_default();
                    let style = new(&mut self.book, old);
                    self.book.sheets[place].row_mut(row).style = style;
                }
            }
        }
    }

    fn change_columns(&mut self, sheet: SheetId, first: u32, last: u32, change: &mut dyn FnMut(&mut Column)) {
        self.keep_frame(sheet);
        if let Some(s) = self.book.sheet_mut(sheet) {
            for_columns(&mut s.columns, &mut s.rest, first, last.min(COLUMNS - 1), change);
        }
        self.finish(sheet, Area::new(At::new(0, first), At::new(ROWS - 1, last)), &[]);
    }
    fn change_rows(&mut self, sheet: SheetId, first: u32, last: u32, changed: bool, change: &mut dyn FnMut(&mut crate::sheet::Row)) {
        self.keep_frame(sheet);
        if let Some(s) = self.book.sheet_mut(sheet) {
            (first..=last.min(ROWS - 1)).for_each(|row| change(s.row_mut(row)));
        }
        let area = Area::new(At::new(first, 0), At::new(last, COLUMNS - 1));
        self.finish(sheet, area, &[(sheet, area)][..changed as usize]);
    }
    /// `None`: the usual width.
    pub fn set_widths(&mut self, sheet: SheetId, first: u32, last: u32, width: Option<u32>) {
        self.change_columns(sheet, first, last, &mut |c| (c.width, c.hidden) = (width, false));
    }
    pub fn set_heights(&mut self, sheet: SheetId, first: u32, last: u32, height: Option<u32>) {
        self.change_rows(sheet, first, last, false, &mut |r| r.height = height);
    }
    pub fn hide_columns(&mut self, sheet: SheetId, first: u32, last: u32, hidden: bool) {
        self.change_columns(sheet, first, last, &mut |c| c.hidden = hidden);
    }
    /// SUBTOTAL leaves hidden rows out, so results may change.
    pub fn hide_rows(&mut self, sheet: SheetId, first: u32, last: u32, hidden: bool) {
        self.change_rows(sheet, first, last, true, &mut |r| r.hidden = hidden);
    }

    /// Only the content of the first cell stays.
    pub fn merge(&mut self, sheet: SheetId, area: Area) {
        if area.count() < 2 || self.cuts(sheet, area, true) {
            return;
        }
        self.keep_frame(sheet);
        let Some(s) = self.book.sheet_mut(sheet) else { return };
        s.merged.retain(|m| m.common(&area).is_none());
        s.merged.push(area);
        let old: Vec<(At, StyleId)> = s.cells(area).filter(|(at, c)| *at != area.first && !c.is_blank()).map(|(at, c)| (at, c.style)).collect();
        for (at, style) in old {
            self.put((sheet, at), Some(Cell { style, ..Cell::default() }));
        }
        self.finish(sheet, area, &[(sheet, area)]);
    }
    pub fn split(&mut self, sheet: SheetId, area: Area) {
        self.change_sheet(sheet, area, &mut |s| s.merged.retain(|m| m.common(&area).is_none()));
    }
    /// Rows above and columns left of the first cell that scrolls.
    pub fn freeze(&mut self, sheet: SheetId, rows: u32, columns: u32) {
        self.change_sheet(sheet, Area::cell(At::new(0, 0)), &mut |s| s.frozen = (rows, columns));
    }
    /// Anything of a sheet that is no cell: charts, rules, paper, notes, the grid.
    pub fn change_sheet(&mut self, sheet: SheetId, shown: Area, change: &mut dyn FnMut(&mut Sheet)) {
        self.keep_frame(sheet);
        if let Some(s) = self.book.sheet_mut(sheet) {
            change(s);
        }
        self.finish(sheet, shown, &[]);
    }

    /// Text with tabs between cells, as other programs copy it. Formulas that cannot
    /// be read become texts.
    pub fn paste_text(&mut self, sheet: SheetId, at: At, text: &str, grammar: Grammar) -> Area {
        let mut last = at;
        let mut changed = Vec::new();
        for (row, line) in lines(text).into_iter().enumerate() {
            for (column, part) in line.iter().enumerate() {
                let Some(place) = at.moved(row as i64, column as i64).filter(|p| p.inside()) else { continue };
                if self.cuts(sheet, Area::cell(place), false) {
                    continue;
                }
                if self.write(sheet, place, part, grammar).is_err() {
                    let _ = self.write(sheet, place, &alloc::format!("'{part}"), grammar);
                }
                last = Area::cell(last).with(&Area::cell(place)).last;
                changed.push((sheet, Area::cell(place)));
            }
        }
        let area = Area { first: at, last };
        self.finish(sheet, area, &changed);
        area
    }
}

/// Cells in quotes may hold tabs and new lines.
fn lines(text: &str) -> Vec<Vec<String>> {
    let (mut all, mut line, mut part) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                part.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if part.is_empty() && closes(letters.clone()) => quoted = true,
            '\t' if !quoted => line.push(core::mem::take(&mut part)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                line.push(core::mem::take(&mut part));
                all.push(core::mem::take(&mut line));
            }
            _ => part.push(c),
        }
    }
    line.push(part);
    all.push(line);
    all
}

/// Whether a quote ends right before the next cell. Otherwise it is a plain letter.
fn closes(mut letters: core::iter::Peekable<core::str::Chars>) -> bool {
    while let Some(c) = letters.next() {
        if c == '"' {
            match letters.peek() {
                Some('"') => {
                    letters.next();
                }
                None | Some('\t' | '\r' | '\n') => return true,
                _ => return false,
            }
        }
    }
    false
}

/// Changes some columns. The last ones of a sheet are kept as one.
fn for_columns(columns: &mut BTreeMap<u32, Column>, rest: &mut Option<(u32, Column)>, first: u32, last: u32, change: &mut dyn FnMut(&mut Column)) {
    let to_end = last >= COLUMNS - 1;
    let start = rest.as_ref().map_or(COLUMNS, |r| r.0);
    let usual = rest.as_ref().map(|r| r.1.clone()).unwrap_or_default();
    let stop = if to_end { if rest.is_some() { start.max(first) } else { columns.keys().next_back().map_or(first, |c| c + 1).max(first) } } else { last + 1 };
    for column in first..stop {
        let entry = columns.entry(column).or_insert_with(|| if column >= start { usual.clone() } else { Column::default() });
        change(entry);
    }
    if to_end {
        // Those between the old start and the first one keep their look
        for column in start.min(first)..first {
            if column >= start {
                columns.entry(column).or_insert_with(|| usual.clone());
            }
        }
        columns.range_mut(stop..).for_each(|(_, c)| change(c));
        let mut new = usual;
        change(&mut new);
        *rest = Some((stop, new));
    }
    if rest.as_ref().is_some_and(|r| r.1 == Column::default()) {
        *rest = None;
    }
    let from = rest.as_ref().map_or(COLUMNS, |r| r.0);
    columns.retain(|c, column| *c >= from || *column != Column::default());
}

impl From<Wrong> for Refused {
    fn from(_: Wrong) -> Refused {
        Refused
    }
}
