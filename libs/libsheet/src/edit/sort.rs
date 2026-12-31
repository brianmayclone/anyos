//! Sorting rows.
use super::{Document, Refused};
use crate::{place::{Area, At}, sheet::{Cell, SheetId}, value::Value};
use alloc::{collections::BTreeMap, vec::Vec};
use core::cmp::Ordering;

impl Document {
    /// Sorts the rows of an area by columns of the sheet, the first one counts most. With `titles` the
    /// first row stays. Rows that a filter hides stay where they are. Formulas read the same cells
    /// of their row afterwards.
    pub fn sort(&mut self, sheet: SheetId, area: Area, by: &[(u32, bool)], titles: bool) -> Result<(), Refused> {
        let s = self.book.sheet(sheet).ok_or(Refused)?;
        let Some(used) = s.used().and_then(|u| u.common(&area)) else { return Ok(()) };
        let first = area.first.row + titles as u32;
        if first > used.last.row {
            return Ok(());
        }
        let part = Area { first: At::new(first, area.first.column), last: At::new(used.last.row, area.last.column) };
        if s.merged.iter().any(|m| m.common(&part).is_some()) || self.book.links.arrays.iter().any(|((id, _), a)| *id == sheet && a.count() > 1 && a.common(&part).is_some()) {
            return Err(Refused);
        }
        let rows: Vec<u32> = (part.first.row..=part.last.row).filter(|r| !s.row(*r).is_some_and(|r| r.filtered)).collect();
        let keys: Vec<Vec<&Value>> = rows.iter().map(|r| by.iter().map(|(c, _)| s.value(At::new(*r, *c))).collect()).collect();
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by(|a, b| by.iter().enumerate().map(|(n, (_, down))| crate::functions::sort_order(keys[*a][n], keys[*b][n], *down)).find(|o| *o != Ordering::Equal).unwrap_or(Ordering::Equal));
        if order.iter().enumerate().all(|(a, b)| a == *b) {
            return Ok(());
        }
        let mut new: Vec<(At, Option<Cell>)> = Vec::new();
        let mut unread = 0;
        let mut places: BTreeMap<u32, u32> = BTreeMap::new();
        for (to, from) in order.iter().enumerate() {
            let (from, to) = (rows[*from], rows[to]);
            places.insert(from, to);
            for column in part.first.column..=part.last.column {
                let cell = s.cell(At::new(from, column)).cloned().map(|mut cell| {
                    // What cannot be read cannot follow its row
                    if from != to && cell.formula.as_ref().is_some_and(|f| f.tree().is_none()) {
                        cell.formula = None;
                        unread += 1;
                    }
                    if let Some(formula) = &mut cell.formula {
                        **formula = formula.copied(to as i64 - from as i64, 0);
                    }
                    cell
                });
                if cell.is_some() || s.cell(At::new(to, column)).is_some() {
                    new.push((At::new(to, column), cell));
                }
            }
        }
        self.unread += unread;
        let inside = |at: &At| part.contains(*at);
        if s.runs.keys().any(inside) || s.links.keys().any(inside) || s.notes.keys().any(inside) {
            self.keep_frame(sheet);
            fn moved<T>(map: &mut BTreeMap<At, T>, part: Area, places: &BTreeMap<u32, u32>) {
                *map = core::mem::take(map).into_iter().map(|(at, v)| (if part.contains(at) { At::new(*places.get(&at.row).unwrap_or(&at.row), at.column) } else { at }, v)).collect();
            }
            if let Some(s) = self.book.sheet_mut(sheet) {
                moved(&mut s.runs, part, &places);
                moved(&mut s.links, part, &places);
                moved(&mut s.notes, part, &places);
            }
        }
        for (at, cell) in new {
            self.put((sheet, at), cell);
        }
        self.finish(sheet, area, &[(sheet, part)]);
        Ok(())
    }
}
