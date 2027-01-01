//! Rows, columns and sheets that come and go. All formulas follow.
use super::{Document, Refused};
use crate::{chart::{Chart, Corner, Title}, formula::{shift::Move, Formula}, picture::Stays, place::{Area, At, COLUMNS, ROWS}, sheet::{Allow, Sheet, SheetId, Stop, When}, workbook::{Name, Workbook}};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

/// Every formula of a sheet that stands in no cell, with the sheet it belongs to.
fn others(sheet: &mut Sheet, visit: &mut dyn FnMut(&mut Formula)) {
    for rule in &mut sheet.rules {
        match &mut rule.when {
            When::Is(_, list) => list.iter_mut().for_each(&mut *visit),
            When::Formula(formula) => visit(formula),
            When::Scale(stops) => stops.iter_mut().for_each(|s| if let Stop::Formula(f) = &mut s.0 { visit(f) }),
            When::Bar { low, high, .. } => [low, high].into_iter().for_each(|s| if let Stop::Formula(f) = s { visit(f) }),
            _ => {}
        }
    }
    for validation in &mut sheet.validations {
        match &mut validation.allow {
            Allow::ListFrom(f) | Allow::Formula(f) => visit(f),
            Allow::Whole(_, l) | Allow::Decimal(_, l) | Allow::Date(_, l) | Allow::Time(_, l) | Allow::Length(_, l) => l.iter_mut().for_each(&mut *visit),
            Allow::List(_) => {}
        }
    }
    for chart in &mut sheet.charts {
        chart_formulas(chart, visit);
    }
}

fn chart_formulas(chart: &mut Chart, visit: &mut dyn FnMut(&mut Formula)) {
    if let Some(Title::Cell(f)) = &mut chart.title {
        visit(f);
    }
    for series in &mut chart.series {
        if let Some(Title::Cell(f)) = &mut series.name {
            visit(f);
        }
        visit(&mut series.values);
        series.categories.iter_mut().for_each(&mut *visit);
    }
}

impl Workbook {
    /// Changes all formulas after a move, except in cells that were changed before.
    fn follow(&mut self, step: &Move, done: &dyn Fn(SheetId, At) -> bool) {
        for sheet in &mut self.sheets {
            let id = sheet.id();
            for (row, r) in sheet.rows_mut() {
                for (column, cell) in r.cells_mut() {
                    if let Some(formula) = cell.formula.as_mut().filter(|_| !done(id, At::new(*row, *column))) {
                        step.apply(formula, id, id);
                    }
                }
            }
            others(sheet, &mut |f| {
                step.apply(f, id, id);
            });
        }
        for name in &mut self.names {
            let own = name.sheet.unwrap_or(SheetId(0));
            step.apply(&mut name.formula, own, own);
        }
    }
}

impl Document {
    pub(super) fn follow(&mut self, step: &Move, done: &dyn Fn(SheetId, At) -> bool) {
        self.book.follow(step, done);
    }

    pub fn insert_rows(&mut self, sheet: SheetId, first: u32, count: u32) -> Result<usize, Refused> {
        self.lines(sheet, true, first, count as i64)
    }
    pub fn insert_columns(&mut self, sheet: SheetId, first: u32, count: u32) -> Result<usize, Refused> {
        self.lines(sheet, false, first, count as i64)
    }
    pub fn delete_rows(&mut self, sheet: SheetId, first: u32, count: u32) -> Result<usize, Refused> {
        self.lines(sheet, true, first, -(count as i64))
    }
    pub fn delete_columns(&mut self, sheet: SheetId, first: u32, count: u32) -> Result<usize, Refused> {
        self.lines(sheet, false, first, -(count as i64))
    }

    /// Formulas that anyCal cannot read name cells that now move. They become values,
    /// returns how many.
    pub(super) fn freeze_unread(&mut self) -> usize {
        let mut count = 0;
        for sheet in &mut self.book.sheets {
            for r in sheet.rows_mut().values_mut() {
                for (_, cell) in r.cells_mut() {
                    if cell.formula.as_ref().is_some_and(|f| f.tree().is_none()) {
                        cell.formula = None;
                        count += 1;
                    }
                }
            }
        }
        self.unread += count;
        count
    }

    fn lines(&mut self, id: SheetId, rows: bool, first: u32, by: i64) -> Result<usize, Refused> {
        let limit = if rows { ROWS } else { COLUMNS };
        let count = by.unsigned_abs() as u32;
        if count == 0 || first >= limit || count > limit - first {
            return Err(Refused);
        }
        let s = self.book.sheet(id).ok_or(Refused)?;
        let span = |from: u32, to: u32| if rows { Area { first: At::new(from, 0), last: At::new(to, COLUMNS - 1) } } else { Area { first: At::new(0, from), last: At::new(ROWS - 1, to) } };
        // Filled cells must not leave the sheet
        if by > 0 && s.cells(span(limit - count, limit - 1)).any(|c| !c.1.is_blank()) {
            return Err(Refused);
        }
        let ends = |a: &Area| if rows { (a.first.row, a.last.row) } else { (a.first.column, a.last.column) };
        let cut = |a: &Area| {
            let (from, to) = ends(a);
            if by > 0 { from < first && first <= to } else { from < first + count && to >= first && !(from >= first && to < first + count) }
        };
        if self.book.links.arrays.iter().any(|((sheet, _), a)| *sheet == id && cut(a)) {
            return Err(Refused);
        }
        self.keep_all();
        let lost = self.freeze_unread();
        let step = Move::Lines { sheet: id, rows, first, by };
        let there = |n: u32| -> Option<u32> {
            if n < first {
                Some(n)
            } else if by > 0 {
                Some(n + count).filter(|n| *n < limit)
            } else {
                (n >= first + count).then(|| n - count)
            }
        };
        let Some(s) = self.book.sheet_mut(id) else { return Err(Refused) };
        let sizes: Vec<_> = s.pictures.iter().map(|p| (s.distance(&Corner::default(), &p.first), s.distance(&p.first, &p.last))).collect();
        s.move_lines(rows, first, by > 0, count, &there);
        let area = |a: Area| step.area(id, a).map(|m| m.1);
        s.merged = s.merged.iter().filter_map(|m| area(*m)).filter(|m| m.count() > 1).collect();
        for rule in &mut s.rules {
            rule.areas = rule.areas.iter().filter_map(|a| area(*a)).collect();
        }
        s.rules.retain(|r| !r.areas.is_empty());
        for validation in &mut s.validations {
            validation.areas = validation.areas.iter().filter_map(|a| area(*a)).collect();
        }
        s.validations.retain(|v| !v.areas.is_empty());
        s.filter = s.filter.take().and_then(|mut f| {
            let before = f.area;
            f.area = area(before)?;
            if !rows {
                f.tests = f.tests.into_iter().filter_map(|(c, t)| Some((there(before.first.column + c)? - f.area.first.column, t))).collect();
            }
            Some(f)
        });
        s.paper.area = s.paper.area.and_then(area);
        let line = |range: Option<(u32, u32)>| range.and_then(|(a, b)| area(span(a, b))).map(|a| ends(&a));
        if rows {
            s.paper.repeat_rows = line(s.paper.repeat_rows);
        } else {
            s.paper.repeat_columns = line(s.paper.repeat_columns);
        }
        let frozen = if rows { &mut s.frozen.0 } else { &mut s.frozen.1 };
        if first < *frozen {
            *frozen = if by > 0 { *frozen + count } else { *frozen - count.min(*frozen - first) };
        }
        let places = s.charts.iter_mut().map(|c| [&mut c.first, &mut c.last]).chain(s.pictures.iter_mut().map(|p| [&mut p.first, &mut p.last]));
        for corner in places.flatten() {
            let line = if rows { &mut corner.at.row } else { &mut corner.at.column };
            *line = there(*line).unwrap_or(first).min(limit - 1);
        }
        for (n, (place, size)) in sizes.into_iter().enumerate() {
            let (stays, mut from) = (s.pictures[n].stays, s.pictures[n].first);
            if stays == Stays::Cells {
                continue;
            }
            if stays == Stays::Place {
                from = s.moved(&Corner::default(), place);
            }
            let last = s.moved(&from, size);
            (s.pictures[n].first, s.pictures[n].last) = (from, last);
        }
        self.follow(&step, &|_, _| false);
        self.book.link_all();
        self.book.calculate_all();
        let shown = span(first, (first + count - 1).min(limit - 1));
        self.finish(id, shown, &[]);
        Ok(lost)
    }

    pub fn add_sheet(&mut self, name: &str) -> Option<SheetId> {
        self.keep_all();
        let id = self.book.add_sheet(name);
        match id {
            Some(id) => self.finish(id, Area::cell(At::new(0, 0)), &[]),
            None => self.open.clear(),
        }
        id
    }
    pub fn rename_sheet(&mut self, sheet: SheetId, name: &str) -> bool {
        if !Workbook::name_fits(name) || self.book.sheet_named(name).is_some_and(|s| s.id() != sheet) || self.book.sheet(sheet).is_none() {
            return false;
        }
        self.keep_all();
        self.freeze_unread();
        if let Some(s) = self.book.sheet_mut(sheet) {
            s.name = String::from(name);
        }
        self.book.calculate_all();
        self.finish(sheet, Area::cell(At::new(0, 0)), &[]);
        true
    }
    /// The last visible sheet stays.
    pub fn delete_sheet(&mut self, sheet: SheetId) -> bool {
        let Some(place) = self.book.sheets.iter().position(|s| s.id() == sheet) else { return false };
        if !self.book.sheets.iter().any(|s| s.id() != sheet && !s.hidden) {
            return false;
        }
        self.keep_all();
        self.freeze_unread();
        self.book.sheets.remove(place);
        self.book.names.retain(|n| n.sheet != Some(sheet));
        self.follow(&Move::Sheet(sheet), &|_, _| false);
        self.book.active = self.book.active.min(self.book.sheets.len() - 1);
        self.book.link_all();
        self.book.calculate_all();
        let near = self.book.sheets[place.min(self.book.sheets.len() - 1)].id();
        self.finish(near, Area::cell(At::new(0, 0)), &[]);
        true
    }
    /// `place`: where it is afterwards.
    pub fn move_sheet(&mut self, sheet: SheetId, place: usize) {
        let Some(from) = self.book.sheets.iter().position(|s| s.id() == sheet) else { return };
        self.keep_all();
        let moved = self.book.sheets.remove(from);
        self.book.sheets.insert(place.min(self.book.sheets.len()), moved);
        self.book.calculate_all();
        self.finish(sheet, Area::cell(At::new(0, 0)), &[]);
    }
    /// Gives a name to cells or a formula, or takes it away with `None`.
    pub fn set_name(&mut self, sheet: SheetId, name: &str, formula: Option<Formula>) -> bool {
        // A name must not look like a cell or a word of the language
        let fits = formula.is_none() || At::parse(name).is_none() && name.starts_with(|c: char| c.is_alphabetic() || c == '_') && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.')) && !matches!(name.to_uppercase().as_str(), "R" | "C" | "TRUE" | "FALSE" | "WAHR" | "FALSCH");
        if !fits || name.is_empty() || name.chars().count() > 255 {
            return false;
        }
        self.keep_all();
        self.book.names.retain(|n| n.sheet.is_some() || !crate::workbook::same_name(&n.name, name));
        if let Some(formula) = formula {
            self.book.names.push(Name { name: String::from(name), sheet: None, formula, hidden: false });
        }
        self.book.link_all();
        self.book.calculate_all();
        self.finish(sheet, Area::cell(At::new(0, 0)), &[]);
        true
    }
}

impl Sheet {
    fn move_lines(&mut self, rows: bool, first: u32, insert: bool, count: u32, there: &dyn Fn(u32) -> Option<u32>) {
        let arrays = |cell: &mut crate::sheet::Cell| {
            if let Some(area) = cell.formula.as_mut().and_then(|f| f.array.as_mut()) {
                let line = |at: At| if rows { At::new(there(at.row).unwrap_or(at.row), at.column) } else { At::new(at.row, there(at.column).unwrap_or(at.column)) };
                *area = Area { first: line(area.first), last: line(area.last) };
            }
        };
        if rows {
            // New rows look like the one above
            let above = first.checked_sub(1).and_then(|r| self.row(r)).map(|r| (r.bare(), r.cells().iter().map(|(c, cell)| (*c, cell.style)).collect::<Vec<_>>()));
            *self.rows_mut() = core::mem::take(self.rows_mut()).into_iter().filter_map(|(n, r)| Some((there(n)?, r))).collect();
            if let Some((bare, styles)) = above.filter(|_| insert) {
                for row in first..first + count {
                    for (column, style) in &styles {
                        if style.0 != 0 {
                            self.cell_mut(At::new(row, *column)).style = *style;
                        }
                    }
                    if bare.style.is_some() || bare.height.is_some() {
                        let new = self.row_mut(row);
                        (new.style, new.height) = (bare.style, bare.height);
                    }
                }
            }
        } else {
            for r in self.rows_mut().values_mut() {
                let left = first.checked_sub(1).and_then(|c| r.get(c)).map(|c| c.style).filter(|s| insert && s.0 != 0);
                r.move_cells(there);
                if let Some(style) = left {
                    (first..first + count).for_each(|c| r.entry(c).style = style);
                }
            }
            let left = first.checked_sub(1).and_then(|c| self.columns.get(&c)).cloned();
            self.columns = core::mem::take(&mut self.columns).into_iter().filter_map(|(n, c)| Some((there(n)?, c))).collect();
            if let Some(column) = left.filter(|_| insert) {
                (first..first + count).for_each(|c| {
                    self.columns.insert(c, crate::sheet::Column { hidden: false, ..column.clone() });
                });
            }
            if let Some((start, _)) = &mut self.rest {
                *start = there(*start).unwrap_or(first).min(COLUMNS - 1);
            }
        }
        for r in self.rows_mut().values_mut() {
            r.cells_mut().iter_mut().for_each(|c| arrays(&mut c.1));
        }
        fn places<T>(map: &mut BTreeMap<At, T>, rows: bool, there: &dyn Fn(u32) -> Option<u32>) {
            *map = core::mem::take(map).into_iter().filter_map(|(at, v)| Some((if rows { At::new(there(at.row)?, at.column) } else { At::new(at.row, there(at.column)?) }, v))).collect();
        }
        places(&mut self.notes, rows, there);
        places(&mut self.links, rows, there);
        places(&mut self.runs, rows, there);
    }
}
