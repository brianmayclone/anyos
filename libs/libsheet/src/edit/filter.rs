//! Hides the rows that do not meet the tests of a filter.
use super::Document;
use crate::{calc::compare, place::{Area, At, COLUMNS}, sheet::{Compare, Filter, Sheet, SheetId, Test}, value::Value, workbook::Workbook};
use alloc::{string::String, vec::Vec};

impl Document {
    /// `None` shows all rows again.
    pub fn set_filter(&mut self, sheet: SheetId, filter: Option<Filter>) {
        let Some(s) = self.book.sheet(sheet) else { return };
        let area = filter.as_ref().or(s.filter.as_ref()).map_or(Area::cell(At::new(0, 0)), |f| f.area);
        let hidden = filter.as_ref().map(|f| hidden(&self.book, s, f)).unwrap_or_default();
        self.keep_frame(sheet);
        let Some(s) = self.book.sheet_mut(sheet) else { return };
        let old: Vec<u32> = s.rows().filter(|r| r.1.filtered).map(|r| r.0).collect();
        old.iter().for_each(|r| s.row_mut(*r).filtered = false);
        hidden.iter().for_each(|r| s.row_mut(*r).filtered = true);
        s.filter = filter;
        let rows = old.iter().chain(&hidden);
        // SUBTOTAL counts without the hidden rows
        let changed = rows.clone().min().zip(rows.max()).map(|(a, b)| (sheet, Area::new(At::new(*a, 0), At::new(*b, COLUMNS - 1))));
        self.finish(sheet, area, changed.as_slice());
    }

    /// The different texts of a column of the filter as they are shown, for its menu.
    pub fn filter_choices(&self, sheet: SheetId, area: Area, column: u32) -> Vec<String> {
        let Some(s) = self.book.sheet(sheet) else { return Vec::new() };
        let place = area.first.column + column;
        let mut cells: Vec<(&Value, String)> = s
            .cells(Area { first: At::new(area.first.row + 1, place), last: At::new(area.last.row.max(area.first.row + 1), place) })
            .filter(|c| !c.1.value.is_empty())
            .map(|(at, c)| (&c.value, crate::show::cell(&self.book, s, at, self.book.locale.language).text))
            .collect();
        cells.sort_by(|a, b| compare(a.0, b.0));
        let mut texts: Vec<String> = cells.into_iter().map(|c| c.1).collect();
        texts.dedup();
        texts
    }
}

fn hidden(book: &Workbook, sheet: &Sheet, filter: &Filter) -> Vec<u32> {
    let last = sheet.used().map_or(0, |u| u.last.row).min(filter.area.last.row);
    let mut hidden = Vec::new();
    for (column, test) in &filter.tests {
        let place = filter.area.first.column + column;
        let rows = filter.area.first.row + 1..=last;
        let mut numbers: Vec<f64> = rows.clone().filter_map(|r| if let Value::Number(n) = sheet.value(At::new(r, place)) { Some(*n) } else { None }).collect();
        numbers.sort_by(f64::total_cmp);
        let mean = crate::functions::sum(&numbers) / numbers.len().max(1) as f64;
        for row in rows {
            let at = At::new(row, place);
            let value = sheet.value(at);
            let text = || crate::show::cell(book, sheet, at, book.locale.language).text;
            let meets = match test {
                Test::OneOf(list, empty) => if value.is_empty() { *empty } else { let text = text(); list.iter().any(|l| crate::collate::same(l, &text)) },
                Test::Compare(list, all) => {
                    let one = |(how, wanted): &(Compare, Value)| fits(value, &text(), *how, wanted);
                    if *all { list.iter().all(one) } else { list.iter().any(one) }
                }
                Test::Top { count, largest, percent } => {
                    let count = if *percent { (numbers.len() * *count as usize / 100).max(1) } else { *count as usize }.min(numbers.len());
                    match value {
                        Value::Number(n) if count > 0 => if *largest { *n >= numbers[numbers.len() - count] } else { *n <= numbers[count - 1] },
                        _ => false,
                    }
                }
                Test::Average { above } => matches!(value, Value::Number(n) if if *above { *n > mean } else { *n < mean }),
            };
            if !meets {
                hidden.push(row);
            }
        }
    }
    hidden.sort_unstable();
    hidden.dedup();
    hidden
}

pub(crate) fn fits(value: &Value, text: &str, how: Compare, wanted: &Value) -> bool {
    use core::mem::discriminant;
    let same_kind = discriminant(value) == discriminant(wanted);
    let word = |v: &Value| if let Value::Text(t) = v { t.to_lowercase() } else { libnumfmt::exact(if let Value::Number(n) = v { *n } else { 0.0 }) };
    let pattern = |shape: String| crate::calc::fits(&shape, text);
    match how {
        Compare::Equal => if let Value::Text(t) = wanted { crate::calc::fits(t, text) } else { same_kind && compare(value, wanted).is_eq() || value.is_empty() && wanted.is_empty() },
        Compare::Not => !fits(value, text, Compare::Equal, wanted),
        Compare::Less => same_kind && compare(value, wanted).is_lt(),
        Compare::LessEqual => same_kind && compare(value, wanted).is_le(),
        Compare::Greater => same_kind && compare(value, wanted).is_gt(),
        Compare::GreaterEqual => same_kind && compare(value, wanted).is_ge(),
        Compare::Begins => pattern(word(wanted) + "*"),
        Compare::Ends => pattern(String::from("*") + &word(wanted)),
        Compare::Contains => pattern(String::from("*") + &word(wanted) + "*"),
        Compare::Lacks => !pattern(String::from("*") + &word(wanted) + "*"),
    }
}
