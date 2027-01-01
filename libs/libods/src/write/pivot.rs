//! Pivot tables. The results stand in the cells, this says how to calculate them again.
use super::address;
use crate::read::pivot::{field, title, HOWS};
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use libopc::xml::Writer;
use libsheet::{pivot::Placed, Area, At, Sheet, Value, Workbook};

/// Fields only have names there, so each one needs a title that no other one has. Columns without
/// any title are refused by other programs, even if nothing needs them.
pub fn fits(book: &Workbook, placed: &Placed) -> bool {
    let pivot = &placed.pivot;
    let (sheet, area) = (book.sheet(pivot.source.0), pivot.source.1);
    let titled = sheet.is_some_and(|sheet| (area.first.column..=area.last.column).all(|column| !sheet.value(At::new(area.first.row, column)).is_empty()));
    titled && pivot.rows.iter().chain(&pivot.columns).chain(pivot.values.iter().map(|v| &v.0)).all(|n| title(book, pivot.source, *n).is_some_and(|name| field(book, pivot.source, &name) == Some(*n)))
}

/// A name that none of the others has. Upper and lower case are the same.
fn own(name: &str, taken: &mut BTreeSet<String>) -> String {
    let free = (1..).map(|n| if n == 1 { name.into() } else { format!("{name}{n}") }).find(|n: &String| !taken.contains(&n.to_lowercase())).unwrap_or_default();
    taken.insert(free.to_lowercase());
    free
}

pub fn write(out: &mut Writer, book: &Workbook) {
    let all: Vec<(&Sheet, &Placed)> = book.sheets().iter().flat_map(|sheet| sheet.pivots.iter().map(move |placed| (sheet, placed))).filter(|(_, placed)| fits(book, placed)).collect();
    if all.is_empty() {
        return;
    }
    let mut taken = BTreeSet::new();
    out.start("table:data-pilot-tables");
    for (sheet, placed) in all {
        let name = if placed.name.is_empty() { "PivotTable" } else { &placed.name };
        one(out, book, sheet, placed, &own(name, &mut taken));
    }
    out.end();
}

fn one(out: &mut Writer, book: &Workbook, sheet: &Sheet, placed: &Placed, name: &str) {
    let (pivot, first) = (&placed.pivot, placed.area.first);
    let at = |row: usize, column: usize| At::new(first.row + row as u32, first.column + column as u32);
    out.start("table:data-pilot-table");
    out.attr("table:name", name);
    out.attr("table:target-range-address", &address(book, sheet.id(), placed.area, false));
    // Where other programs show their menus for the fields
    let rows = (0..pivot.rows.len()).map(|n| at(pivot.titles() - 1, n));
    let columns = (0..pivot.columns.len()).map(|n| at(0, pivot.rows.len().max(1) + n)).filter(|at| at.column <= placed.area.last.column);
    let buttons: Vec<String> = rows.chain(columns).map(|at| address(book, sheet.id(), Area { first: at, last: at }, false)).collect();
    out.attr("table:buttons", &buttons.join(" "));
    out.attr("table:show-filter-button", "false");
    out.attr("table:ignore-empty-rows", "true");
    out.empty("table:source-cell-range", &[("table:cell-range-address", &address(book, pivot.source.0, pivot.source.1, false))]);
    for (n, field) in pivot.rows.iter().enumerate() {
        group(out, &title(book, pivot.source, *field).unwrap_or_default(), "row", n + 1 < pivot.rows.len());
    }
    for field in &pivot.columns {
        group(out, &title(book, pivot.source, *field).unwrap_or_default(), "column", false);
    }
    if pivot.values.len() > 1 {
        out.empty("table:data-pilot-field", &[("table:source-field-name", ""), ("table:is-data-layout-field", "true"), ("table:orientation", "column"), ("table:function", "auto")]);
    }
    let mut taken = BTreeSet::new();
    for (n, (field, how)) in pivot.values.iter().enumerate() {
        let (row, column) = pivot.title_of(n);
        out.start("table:data-pilot-field");
        out.attr("table:source-field-name", &title(book, pivot.source, *field).unwrap_or_default());
        if let Value::Text(shown) = sheet.value(at(row as usize, column as usize)) {
            out.attr("tableooo:display-name", &own(shown, &mut taken));
        }
        out.attr("table:orientation", "data");
        out.attr("table:function", HOWS.iter().find(|h| h.1 == *how).map_or("sum", |h| h.0));
        out.end();
    }
    out.end();
}

/// A field whose values stand at the left or above the results.
fn group(out: &mut Writer, name: &str, place: &str, totals: bool) {
    out.start("table:data-pilot-field");
    for (name, value) in [("source-field-name", name), ("orientation", place), ("function", "auto")] {
        out.attr(&format!("table:{name}"), value);
    }
    out.start("table:data-pilot-level");
    out.attr("table:show-empty", "false");
    if totals {
        out.start("table:data-pilot-subtotals");
        out.empty("table:data-pilot-subtotal", &[("table:function", "auto")]);
        out.end();
    }
    out.empty("table:data-pilot-sort-info", &[("table:order", "ascending"), ("table:sort-mode", "name")]);
    out.empty("table:data-pilot-layout-info", &[("table:add-empty-lines", "false"), ("table:layout-mode", "tabular-layout")]);
    out.end();
    out.end();
}
