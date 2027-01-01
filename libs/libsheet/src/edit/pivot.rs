//! Pivot tables in a sheet: new ones, changed ones, and their results.
use super::Document;
use crate::{formula::shift::Move, pivot::{How, Kind, Pivot, Placed, Table, Trouble, Words}, place::{Area, At}, sheet::{Cell, SheetId}, style::{Border, Stroke, StyleId}, value::Value, workbook::Workbook};
use alloc::vec::Vec;

/// Why a pivot table cannot be there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRoom {
    Table(Trouble),
    /// Filled or merged cells, or the source itself, are where the result would be
    Filled(Area),
    /// It would leave the sheet
    Outside,
}

impl Pivot {
    /// The number format of a column of the source: that of its first filled cell.
    pub fn format(&self, book: &Workbook, field: u32) -> Option<alloc::sync::Arc<str>> {
        let (sheet, area) = (book.sheet(self.source.0)?, self.source.1);
        let column = area.first.column + field;
        let (_, cell) = sheet.cells(Area::new(At::new(area.first.row + 1, column), At::new(area.last.row, column))).find(|(_, c)| !c.value.is_empty())?;
        Some(book.styles.get(cell.style).format.clone())
    }
}

impl Document {
    /// Whether the cells of a pivot table still show what its source says. Other programs have
    /// other words for titles and totals, they do not count.
    pub fn pivot_is_current(&self, sheet: SheetId, number: usize, words: &Words) -> bool {
        let Some((s, placed)) = self.book.sheet(sheet).and_then(|s| Some((s, s.pivots.get(number)?))) else { return true };
        let Ok(table) = placed.pivot.table(&self.book, words) else { return false };
        let size = (placed.area.last.column - placed.area.first.column + 1, placed.area.last.row - placed.area.first.row + 1);
        size == (table.width as u32, table.height() as u32) && table.cells.iter().enumerate().all(|(n, (value, kind))| {
            let words = match kind {
                Kind::Label(_) => matches!(value, Value::Text(text) if **text == *words.blank),
                kind => !matches!(kind, Kind::Result(..)),
            };
            if words {
                return true;
            }
            let at = At::new(placed.area.first.row + (n / table.width) as u32, placed.area.first.column + (n % table.width) as u32);
            match (s.value(at), value) {
                // A file keeps 15 digits
                (Value::Number(a), Value::Number(b)) => crate::calc::near(*a, *b),
                (a, b) => a == b,
            }
        })
    }

    /// Puts a pivot table at a cell. Returns its number in the sheet.
    pub fn add_pivot(&mut self, sheet: SheetId, at: At, pivot: Pivot, words: &Words) -> Result<usize, NoRoom> {
        let number = self.book.sheet(sheet).ok_or(NoRoom::Outside)?.pivots.len();
        self.put_pivot(sheet, number, Area::cell(at), None, pivot, words)?;
        Ok(number)
    }

    /// Calculates a pivot table again, with the same fields or with others.
    pub fn change_pivot(&mut self, sheet: SheetId, number: usize, pivot: Pivot, words: &Words) -> Result<(), NoRoom> {
        let old = self.book.sheet(sheet).and_then(|s| s.pivots.get(number)).ok_or(NoRoom::Outside)?.area;
        self.put_pivot(sheet, number, old, Some(old), pivot, words)
    }

    /// Takes the pivot table and its cells away.
    pub fn delete_pivot(&mut self, sheet: SheetId, number: usize) {
        let Some(area) = self.book.sheet(sheet).and_then(|s| s.pivots.get(number)).map(|p| p.area) else { return };
        self.keep_frame(sheet);
        if let Some(s) = self.book.sheet_mut(sheet) {
            s.pivots.remove(number);
        }
        self.empty(sheet, area);
        self.finish(sheet, area, &[(sheet, area)]);
    }

    fn empty(&mut self, sheet: SheetId, area: Area) {
        let old: Vec<At> = self.book.sheet(sheet).into_iter().flat_map(|s| s.cells(area)).map(|c| c.0).collect();
        old.into_iter().for_each(|at| self.put((sheet, at), None));
    }

    fn put_pivot(&mut self, sheet: SheetId, number: usize, place: Area, old: Option<Area>, pivot: Pivot, words: &Words) -> Result<(), NoRoom> {
        let table = pivot.table(&self.book, words).map_err(NoRoom::Table)?;
        let first = place.first;
        let last = first.moved(table.height() as i64 - 1, table.width as i64 - 1).filter(|l| l.inside()).ok_or(NoRoom::Outside)?;
        let area = Area { first, last };
        let s = self.book.sheet(sheet).ok_or(NoRoom::Outside)?;
        let own = |at: At| old.is_some_and(|o| o.contains(at));
        let filled = s.cells(area).any(|(at, cell)| !cell.is_blank() && !own(at))
            || s.merged.iter().any(|m| m.common(&area).is_some())
            || s.pivots.iter().enumerate().any(|(n, p)| n != number && p.area.common(&area).is_some())
            || pivot.source.0 == sheet && pivot.source.1.common(&area).is_some()
            || self.cuts(sheet, area, false);
        if filled {
            return Err(NoRoom::Filled(area));
        }
        let styles = self.pivot_styles(&pivot, &table);
        self.keep_frame(sheet);
        let Some(s) = self.book.sheet_mut(sheet) else { return Err(NoRoom::Outside) };
        let name = s.pivots.get(number).map_or_else(Default::default, |p| p.name.clone());
        let placed = Placed { name, pivot, area };
        match s.pivots.get_mut(number) {
            Some(there) => *there = placed,
            None => s.pivots.push(placed),
        }
        let inside = |at: &At| area.contains(*at) || own(*at);
        s.runs.retain(|at, _| !inside(at));
        if let Some(old) = old {
            self.empty(sheet, old);
        }
        for (n, ((value, _), style)) in table.cells.into_iter().zip(styles).enumerate() {
            let at = At::new(first.row + (n / table.width) as u32, first.column + (n % table.width) as u32);
            if !value.is_empty() || style != StyleId(0) {
                self.put((sheet, at), Some(Cell { value, style, ..Cell::default() }));
            }
        }
        let whole = old.map_or(area, |o| o.with(&area));
        self.finish(sheet, whole, &[(sheet, whole)]);
        Ok(())
    }

    /// Titles and totals are bold, everything else looks as in the source.
    fn pivot_styles(&mut self, pivot: &Pivot, table: &Table) -> Vec<StyleId> {
        let width = pivot.source.1.last.column - pivot.source.1.first.column + 1;
        let formats: Vec<_> = (0..width.min(crate::place::COLUMNS)).map(|f| {
            let used = pivot.rows.contains(&f) || pivot.columns.contains(&f) || pivot.values.iter().any(|v| v.0 == f);
            used.then(|| pivot.format(&self.book, f)).flatten()
        }).collect();
        let mut known = alloc::collections::BTreeMap::new();
        table.cells.iter().enumerate().map(|(n, (_, kind))| {
            let row = n / table.width;
            let title = row < table.titles;
            let (field, bold) = match *kind {
                Kind::Label(f) => (Some(f), title),
                Kind::Result(_, How::Count | How::Numbers, total) => (None, total),
                Kind::Result(f, _, total) => (Some(f), total),
                Kind::Title | Kind::Total => (None, true),
                // The line of a total is one from side to side
                Kind::Blank => (None, title),
            };
            let line = row + 1 == table.titles;
            *known.entry((field, bold, line)).or_insert_with(|| {
                let format = field.and_then(|f| formats.get(f as usize).cloned().flatten());
                self.book.styles.changed(StyleId(0), |s| {
                    s.font.bold |= bold;
                    if let Some(format) = format {
                        s.format = format;
                    }
                    if line {
                        s.borders.bottom = Some(Border { stroke: Stroke::Thin, colour: None });
                    }
                })
            })
        }).collect()
    }
}

impl Workbook {
    /// Sources and results follow their cells. What lost its source stays as plain cells.
    pub(super) fn pivots_follow(&mut self, step: &Move) {
        let mut moved: Vec<(SheetId, Placed)> = Vec::new();
        for sheet in &mut self.sheets {
            let own = sheet.id();
            for mut placed in core::mem::take(&mut sheet.pivots) {
                let (Some((to, area)), Some(source)) = (step.area(own, placed.area), step.area(placed.pivot.source.0, placed.pivot.source.1)) else { continue };
                if let Move::Lines { sheet, rows: false, .. } = *step {
                    if sheet == placed.pivot.source.0 {
                        let start = placed.pivot.source.1.first.column;
                        let field = |f: u32| -> Option<u32> {
                            let column = Area::cell(At::new(0, start + f));
                            step.area(sheet, column).map(|(_, a)| a.first.column - source.1.first.column)
                        };
                        let fields = |list: &[u32]| list.iter().filter_map(|f| field(*f)).collect::<Vec<_>>();
                        let pivot = &mut placed.pivot;
                        (pivot.rows, pivot.columns) = (fields(&pivot.rows), fields(&pivot.columns));
                        pivot.values = pivot.values.iter().filter_map(|(f, how)| Some((field(*f)?, *how))).collect();
                    }
                }
                // A part of the result was taken away, or cells came between: no table any more
                let size = |a: &Area| (a.last.row - a.first.row, a.last.column - a.first.column);
                if size(&area) == size(&placed.area) && !placed.pivot.values.is_empty() {
                    (placed.area, placed.pivot.source) = (area, source);
                    moved.push((to, placed));
                }
            }
        }
        for (to, placed) in moved {
            if let Some(sheet) = self.sheets.iter_mut().find(|s| s.id() == to) {
                sheet.pivots.push(placed);
            }
        }
    }
}
