//! Copying, moving and filling cells.
use super::{Document, Refused};
use crate::{formula::shift::Move, place::{Area, At, ROWS}, sheet::{Cell, SheetId}, style::{Style, StyleId}, value::Value};
use alloc::{collections::BTreeMap, vec::Vec};

/// Copied cells. They stay as they were when the sheet changes.
pub struct Clip {
    own: u32,
    area: Area,
    /// Rows without those that a filter hides
    rows: Vec<u32>,
    cells: Vec<(At, Cell)>,
    styles: BTreeMap<StyleId, Style>,
    merged: Vec<Area>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    All,
    Values,
    Looks,
}

impl Document {
    pub fn copy(&self, sheet: SheetId, area: Area) -> Clip {
        let mut clip = Clip { own: self.own, area, rows: Vec::new(), cells: Vec::new(), styles: BTreeMap::new(), merged: Vec::new() };
        let Some(s) = self.book.sheet(sheet) else { return clip };
        let filtered = |row: u32| s.row(row).is_some_and(|r| r.filtered);
        // Only the rows that hold something, the others are counted
        let last = s.rows().next_back().map_or(area.first.row, |r| r.0).clamp(area.first.row, area.last.row);
        clip.rows = (area.first.row..=last).filter(|r| !filtered(*r)).collect();
        for (at, cell) in s.cells(area).filter(|c| !filtered(c.0.row)) {
            clip.styles.entry(cell.style).or_insert_with(|| self.book.styles.get(cell.style).clone());
            clip.cells.push((at, cell.clone()));
        }
        if clip.rows.len() as u32 == last - area.first.row + 1 {
            clip.merged = s.merged.iter().copied().filter(|m| area.covers(m)).collect();
        }
        clip
    }

    /// Puts copied cells with their first one at a place.
    pub fn paste(&mut self, sheet: SheetId, at: At, clip: &Clip, what: What) -> Result<Area, Refused> {
        let hidden = clip.area.last.row.min(clip.rows.last().copied().unwrap_or(0).max(clip.area.first.row)) - clip.area.first.row + 1 - clip.rows.len().max(1) as u32;
        let size = (clip.area.rows() - hidden, clip.area.columns());
        let end = at.moved(size.0 as i64 - 1, size.1 as i64 - 1).filter(|e| e.inside()).ok_or(Refused)?;
        let target = Area { first: at, last: end };
        let split = |area: &Area| target.common(area).is_some() && !target.covers(area);
        if self.cuts(sheet, target, what == What::All) || self.book.sheet(sheet).ok_or(Refused)?.merged.iter().any(split) {
            return Err(Refused);
        }
        // An array formula cannot be copied in part, its values can
        let cut = |cell: &Cell| cell.formula.as_ref().and_then(|f| f.array).is_some_and(|a| !clip.area.covers(&a) || clip.rows.len() as u32 != clip.rows.last().unwrap_or(&0) + 1 - clip.rows.first().unwrap_or(&0));
        let mut new: BTreeMap<At, Cell> = BTreeMap::new();
        let mut unread = 0;
        for (from, cell) in &clip.cells {
            let Ok(row) = clip.rows.binary_search(&from.row) else { continue };
            let to = At::new(at.row + row as u32, at.column + from.column - clip.area.first.column);
            let style = match clip.styles.get(&cell.style) {
                Some(style) if self.own != clip.own => self.book.styles.id(style.clone()),
                _ => cell.style,
            };
            let mut copy = Cell { value: cell.value.clone(), style, ..Cell::default() };
            // Formulas of another workbook name sheets that are not here
            if let Some(formula) = cell.formula.as_ref().filter(|_| self.own == clip.own && what == What::All && !cut(cell)) {
                if formula.tree().is_some() {
                    copy.formula = Some(alloc::boxed::Box::new(formula.copied(to.row as i64 - from.row as i64, to.column as i64 - from.column as i64)));
                } else {
                    unread += 1;
                }
            }
            new.insert(to, copy);
        }
        let Some(s) = self.book.sheet(sheet) else { return Err(Refused) };
        let old: Vec<(At, StyleId)> = s.cells(target).map(|(at, c)| (at, c.style)).collect();
        for (at, style) in old {
            // Values keep the look of the place, a look keeps the values
            new.entry(at).or_insert(Cell { style: if what == What::Values { style } else { StyleId(0) }, ..Cell::default() });
        }
        let merged = what == What::All && (!clip.merged.is_empty() || s.merged.iter().any(|m| target.covers(m)));
        if merged || s.runs.range(target.first..=target.last).any(|r| target.contains(*r.0)) {
            self.keep_frame(sheet);
            if let Some(s) = self.book.sheet_mut(sheet) {
                s.runs.retain(|at, _| !target.contains(*at));
                if merged {
                    s.merged.retain(|m| !target.covers(m));
                    let (rows, columns) = (at.row as i64 - clip.area.first.row as i64, at.column as i64 - clip.area.first.column as i64);
                    s.merged.extend(clip.merged.iter().filter_map(|m| Some(Area { first: m.first.moved(rows, columns)?, last: m.last.moved(rows, columns)? })));
                }
            }
        }
        for (at, mut cell) in new {
            let s = self.book.sheet(sheet).ok_or(Refused)?;
            match what {
                What::All => {}
                What::Values => cell.style = s.style(at),
                What::Looks => {
                    let style = cell.style;
                    cell = s.cell(at).cloned().unwrap_or_default();
                    cell.style = style;
                }
            }
            let empty = cell.is_blank() && cell.style == s.style(At::new(ROWS - 1, at.column)) && cell.style == StyleId(0);
            self.put((sheet, at), (!empty).then_some(cell));
        }
        self.unread += unread;
        self.finish(sheet, target, &[(sheet, target)]);
        Ok(target)
    }

    /// Puts one copied cell into every cell of an area, the same everywhere. Merged cells get
    /// it once, rows that a filter hides stay as they are.
    pub fn paste_each(&mut self, sheet: SheetId, area: Area, clip: &Clip, what: What) -> Result<(), Refused> {
        let s = self.book.sheet(sheet).ok_or(Refused)?;
        if self.cuts(sheet, area, what == What::All) {
            return Err(Refused);
        }
        let blank = Cell::default();
        let (from, model) = clip.cells.first().map_or((clip.area.first, &blank), |c| (c.0, &c.1));
        let merged: Vec<Area> = s.merged.iter().copied().filter(|m| m.common(&area).is_some()).collect();
        let places: Vec<At> = (area.first.row..=area.last.row)
            .filter(|r| !s.row(*r).is_some_and(|r| r.filtered))
            .flat_map(|r| (area.first.column..=area.last.column).map(move |c| At::new(r, c)))
            .filter(|at| merged.iter().all(|m| !m.contains(*at) || m.first == *at))
            .collect();
        let style = match clip.styles.get(&model.style) {
            Some(style) if self.own != clip.own => self.book.styles.id(style.clone()),
            _ => model.style,
        };
        let formula = model.formula.as_ref().filter(|_| self.own == clip.own && what == What::All);
        if formula.is_some_and(|f| f.tree().is_none()) {
            self.unread += places.len();
        }
        if what != What::Looks && self.book.sheet(sheet).is_some_and(|s| s.runs.keys().any(|at| area.contains(*at))) {
            self.keep_frame(sheet);
            if let Some(s) = self.book.sheet_mut(sheet) {
                s.runs.retain(|at, _| places.binary_search(at).is_err());
            }
        }
        for at in places {
            let mut cell = Cell { value: model.value.clone(), style, ..Cell::default() };
            if let Some(formula) = formula.filter(|f| f.tree().is_some()) {
                cell.formula = Some(alloc::boxed::Box::new(formula.copied(at.row as i64 - from.row as i64, at.column as i64 - from.column as i64)));
            }
            let s = self.book.sheet(sheet).ok_or(Refused)?;
            match what {
                What::All => {}
                What::Values => cell.style = s.style(at),
                What::Looks => cell = Cell { style, ..s.cell(at).cloned().unwrap_or_default() },
            }
            let empty = cell.is_blank() && cell.style == StyleId(0);
            self.put((sheet, at), (!empty).then_some(cell));
        }
        self.finish(sheet, area, &[(sheet, area)]);
        Ok(())
    }

    /// Cut and paste: the cells go to another place, and every formula follows them.
    pub fn move_cells(&mut self, from: SheetId, area: Area, to: SheetId, at: At) -> Result<Area, Refused> {
        let end = at.moved(area.rows() as i64 - 1, area.columns() as i64 - 1).filter(|e| e.inside()).ok_or(Refused)?;
        let target = Area { first: at, last: end };
        if (from, area) == (to, target) {
            return Ok(target);
        }
        if self.cuts(from, area, true) || self.book.sheet(to).is_none() {
            return Err(Refused);
        }
        // Array formulas and merged cells that go away themselves are no obstacle
        let half = |other: &Area| target.common(other).is_some() && !target.covers(other);
        let leaves = |other: &Area| from == to && area.covers(other);
        if self.book.links.arrays.iter().any(|((id, _), a)| *id == to && half(a) && !leaves(a)) || self.book.sheet(to).is_some_and(|s| s.merged.iter().any(|m| half(m) && !leaves(m))) {
            return Err(Refused);
        }
        self.keep_all();
        self.freeze_unread();
        let step = Move::Cells { from, area, to, at };
        let (rows, columns) = (at.row as i64 - area.first.row as i64, at.column as i64 - area.first.column as i64);
        let there = |p: &At| p.moved(rows, columns).unwrap_or(*p);
        let Some(s) = self.book.sheet_mut(from) else { return Err(Refused) };
        let places: Vec<At> = s.cells(area).map(|c| c.0).collect();
        let cells: Vec<(At, Cell)> = places.into_iter().filter_map(|p| Some((there(&p), s.take(p)?))).collect();
        let merged: Vec<Area> = s.merged.iter().filter(|m| area.covers(m)).map(|m| Area { first: there(&m.first), last: there(&m.last) }).collect();
        s.merged.retain(|m| !area.covers(m));
        fn part<T>(map: &mut BTreeMap<At, T>, area: Area) -> Vec<(At, T)> {
            let keys: Vec<At> = map.keys().copied().filter(|k| area.contains(*k)).collect();
            keys.into_iter().filter_map(|k| Some((k, map.remove(&k)?))).collect()
        }
        let (runs, links, notes) = (part(&mut s.runs, area), part(&mut s.links, area), part(&mut s.notes, area));
        let Some(s) = self.book.sheet_mut(to) else { return Err(Refused) };
        let old: Vec<At> = s.cells(target).map(|c| c.0).collect();
        old.into_iter().for_each(|p| {
            s.take(p);
        });
        s.merged.retain(|m| !target.covers(m));
        s.merged.extend(merged);
        part(&mut s.runs, target);
        part(&mut s.links, target);
        part(&mut s.notes, target);
        s.runs.extend(runs.into_iter().map(|(p, v)| (there(&p), v)));
        s.links.extend(links.into_iter().map(|(p, v)| (there(&p), v)));
        s.notes.extend(notes.into_iter().map(|(p, v)| (there(&p), v)));
        let moved: alloc::collections::BTreeSet<At> = cells.iter().map(|c| c.0).collect();
        for (p, mut cell) in cells {
            if let Some(formula) = &mut cell.formula {
                step.apply(formula, from, to);
                formula.array = formula.array.map(|a| Area { first: there(&a.first), last: there(&a.last) });
            }
            *s.cell_mut(p) = cell;
        }
        self.follow(&step, &|sheet, p| sheet == to && moved.contains(&p));
        self.book.link_all();
        self.book.calculate_all();
        self.finish(to, target, &[]);
        Ok(target)
    }

    /// Continues cells into a larger area that contains them: 1, 2 becomes 3, Monday becomes Tuesday.
    pub fn fill(&mut self, sheet: SheetId, from: Area, to: Area) {
        if !to.covers(&from) || to == from || self.cuts(sheet, to, true) || self.cuts(sheet, from, true) || self.book.sheet(sheet).is_none_or(|s| s.merged.iter().any(|m| to.common(m).is_some())) {
            return;
        }
        // First to the side, then the whole width down
        let wide = Area { first: At::new(from.first.row, to.first.column), last: At::new(from.last.row, to.last.column) };
        if wide != from {
            for row in from.first.row..=from.last.row {
                self.fill_line(sheet, from.first.column, from.last.column, to.first.column, to.last.column, &|n| At::new(row, n));
            }
        }
        if to != wide {
            for column in to.first.column..=to.last.column {
                self.fill_line(sheet, from.first.row, from.last.row, to.first.row, to.last.row, &|n| At::new(n, column));
            }
        }
        self.finish(sheet, to, &[(sheet, to)]);
    }

    fn fill_line(&mut self, sheet: SheetId, first: u32, last: u32, start: u32, end: u32, at: &dyn Fn(u32) -> At) {
        let Some(s) = self.book.sheet(sheet) else { return };
        let source: Vec<Cell> = (first..=last).map(|n| s.cell(at(n)).cloned().unwrap_or_else(|| Cell { style: s.style(at(n)), ..Cell::default() })).collect();
        let count = source.len() as i64;
        let formats: Vec<bool> = source.iter().map(|c| libnumfmt::code::is_date(&self.book.styles.get(c.style).format)).collect();
        let series = Series::new(&source, &formats, self.book.locale);
        for n in (start..first).chain(last + 1..=end) {
            let distance = n as i64 - first as i64;
            let place = distance.rem_euclid(count) as usize;
            let model = &source[place];
            let mut cell = Cell { style: model.style, ..Cell::default() };
            self.unread += model.formula.as_ref().is_some_and(|f| f.tree().is_none()) as usize;
            match &model.formula {
                Some(formula) if formula.array.is_none_or(|a| a.count() == 1) && formula.tree().is_some() => {
                    let (a, b) = (at(first + place as u32), at(n));
                    cell.formula = Some(alloc::boxed::Box::new(formula.copied(b.row as i64 - a.row as i64, b.column as i64 - a.column as i64)));
                    cell.value = model.value.clone();
                }
                _ => cell.value = series.value(distance, place, &model.value),
            }
            let empty = cell.is_blank() && cell.style == StyleId(0);
            self.put((sheet, at(n)), (!empty).then_some(cell));
        }
    }
}

/// How a line goes on.
enum Series {
    /// Start and step
    Numbers(f64, f64),
    /// Months between the dates
    Months(i64, i64),
    /// Names of days or months: the list, the place of the first and the step
    Names(&'static [&'static str], i64, i64),
    /// Texts with a number at the end
    Counted(i64),
    Same,
}

impl Series {
    fn new(source: &[Cell], dates: &[bool], locale: &'static libnumfmt::Locale) -> Series {
        if source.iter().any(|c| c.formula.is_some()) {
            return Series::Same;
        }
        let numbers: Vec<f64> = source.iter().filter_map(|c| if let Value::Number(n) = c.value { Some(n) } else { None }).collect();
        if numbers.len() == source.len() {
            let is_date = dates.iter().all(|d| *d);
            if numbers.len() == 1 {
                // A single number is copied, a day goes on
                return if is_date && numbers[0] >= 1.0 { Series::Numbers(numbers[0], 1.0) } else { Series::Same };
            }
            if is_date {
                let days: Vec<_> = numbers.iter().map(|n| libnumfmt::date::date(libm::floor(*n) as i64)).collect();
                let month = |d: &libnumfmt::date::Date| d.year as i64 * 12 + d.month as i64;
                let step = month(&days[1]) - month(&days[0]);
                if step != 0 && days.windows(2).all(|w| w[0].day == w[1].day && month(&w[1]) - month(&w[0]) == step) {
                    return Series::Months(numbers[0] as i64, step);
                }
            }
            // The best line through all of them
            let n = numbers.len() as f64;
            let middle = (n - 1.0) / 2.0;
            let mean = numbers.iter().sum::<f64>() / n;
            let equal = numbers.windows(2).all(|w| libm::fabs((w[1] - w[0]) - (numbers[1] - numbers[0])) <= libm::fabs(numbers[1]).max(1.0) * 1e-12);
            let step = if equal { numbers[1] - numbers[0] } else { numbers.iter().enumerate().map(|(i, y)| (i as f64 - middle) * (y - mean)).sum::<f64>() / ((n * n - 1.0) * n / 12.0) };
            return Series::Numbers(if equal { numbers[0] } else { mean - step * middle }, step);
        }
        let texts: Vec<&str> = source.iter().filter_map(|c| if let Value::Text(t) = &c.value { Some(&**t) } else { None }).collect();
        if texts.len() == source.len() {
            for list in [&locale.days[..], &locale.short_days[..], &locale.months[..], &locale.short_months[..]] {
                let places: Option<Vec<i64>> = texts.iter().map(|t| list.iter().position(|l| crate::collate::same(l, t)).map(|p| p as i64)).collect();
                if let Some(places) = places {
                    let step = if places.len() > 1 { (places[1] - places[0]).rem_euclid(list.len() as i64) } else { 1 };
                    return Series::Names(list, places[0], step);
                }
            }
            if texts.iter().all(|t| counted(t).is_some()) {
                let step = if let [one, other, ..] = texts[..] { counted(other).zip(counted(one)).filter(|(b, a)| a.0 == b.0).map_or(source.len() as i64, |(b, a)| b.1 - a.1) } else { 1 };
                return Series::Counted(step);
            }
        }
        Series::Same
    }

    fn value(&self, distance: i64, place: usize, model: &Value) -> Value {
        match self {
            Series::Numbers(start, step) => {
                // Without the last digits, 0.1 and 0.2 go on with 0.3
                let number = start + step * distance as f64;
                Value::Number(alloc::format!("{number:.13e}").parse().unwrap_or(number))
            }
            Series::Months(start, step) => Value::Number(libnumfmt::date::add_months(*start, step * distance) as f64),
            Series::Names(list, start, step) => Value::text(list[(start + step * distance).rem_euclid(list.len() as i64) as usize]),
            Series::Counted(step) => match model {
                Value::Text(text) => match counted(text) {
                    Some((head, number, width)) => {
                        // Several texts that differ in more than the number each go on alone
                        let more = distance - place as i64;
                        let number = (number + step * more).max(0);
                        Value::text(&alloc::format!("{head}{number:0width$}"))
                    }
                    None => model.clone(),
                },
                _ => model.clone(),
            },
            Series::Same => model.clone(),
        }
    }
}

/// A text and the number at its end, with the length of that number if it begins with 0.
fn counted(text: &str) -> Option<(&str, i64, usize)> {
    let digits = text.bytes().rev().take_while(u8::is_ascii_digit).count();
    let (head, number) = text.split_at(text.len() - digits);
    if digits == 0 || digits > 15 || head.is_empty() || number == "" {
        return None;
    }
    Some((head, number.parse().ok()?, if number.starts_with('0') { digits } else { 1 }))
}
