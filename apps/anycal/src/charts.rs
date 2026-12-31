//! Charts: make one of the selected cells, move and size it, take it away.
use crate::{app, changed, commands, moved, pointer::Drag, question, ui};
use alloc::{sync::Arc, vec::Vec};
use anyos_std::i18n::t;
use libsheet::{chart::{Chart, Kind}, Area};
use libsheetview::{libchart::{self, Data}, Box2, Grip};

/// Smaller than this, in points, a chart cannot be caught again.
const LEAST: i32 = 60;

pub const KINDS: [(Kind, &str); 7] = [
    (Kind::Columns, "Column Chart"),
    (Kind::Bars, "Bar Chart"),
    (Kind::Lines, "Line Chart"),
    (Kind::Areas, "Area Chart"),
    (Kind::Pie, "Pie Chart"),
    (Kind::Ring, "Ring Chart"),
    (Kind::Scatter { lines: false }, "Point Chart"),
];

/// The values of all charts of the shown sheet.
pub fn read() -> Arc<Vec<Data>> {
    let a = app();
    let book = a.doc.book();
    Arc::new(a.sheet().charts.iter().map(|c| Data::read(book, a.sheet, c, a.language)).collect())
}

pub fn chosen() -> Option<(usize, &'static Chart)> {
    let n = app().board.chart?;
    Some((n, app().sheet().charts.get(n)?))
}

pub fn choose(chart: Option<usize>) {
    let a = app();
    if a.board.chart != chart {
        crate::chart_panel::finish();
        a.board.chart = chart;
        moved();
    }
}

pub fn add(kind: Kind) {
    let a = app();
    let area = if a.board.selection.is_single(a.sheet()) { commands::around(a.active()) } else { a.board.selection.last() };
    let used = a.sheet().used().and_then(|u| u.common(&area)).unwrap_or(area);
    let place = a.board.view.beside(used);
    let Some(chart) = libchart::suggest(a.doc.book(), a.sheet(), area, kind, place) else {
        return question::complain(t("Select cells with numbers first."));
    };
    let count = a.sheet().charts.len();
    a.doc.change_sheet(a.sheet, area, &mut |s| s.charts.push(chart.clone()));
    changed();
    choose(Some(count));
}

/// Changes the selected chart.
pub fn change(mut change: impl FnMut(&mut Chart)) {
    let Some((n, _)) = chosen() else { return };
    let a = app();
    let area = a.board.selection.last();
    a.doc.change_sheet(a.sheet, area, &mut |s| if let Some(chart) = s.charts.get_mut(n) {
        change(chart);
    });
    changed();
}

pub fn delete() {
    let Some((n, _)) = chosen() else { return };
    let a = app();
    let area = a.board.selection.last();
    a.doc.change_sheet(a.sheet, area, &mut |s| {
        s.charts.remove(n);
    });
    choose(None);
    changed();
}

/// `true` if a chart was under the pointer.
pub fn down(x: i32, y: i32, button: u32) -> bool {
    let a = app();
    let found = a.board.view.chart_at(a.sheet(), x, y, a.board.chart);
    choose(found.map(|f| f.0));
    if let Some((_, grip, b)) = found.filter(|_| button == 1) {
        a.drag = Drag::Chart(grip, (x, y), b);
    }
    found.is_some()
}

fn pulled(grip: Grip, (dx, dy): (i32, i32), b: Box2) -> Box2 {
    let least = app().board.pixels(LEAST);
    match grip {
        Grip::Inside => Box2::new(b.left + dx, b.top + dy, b.right + dx, b.bottom + dy),
        Grip::Corner { right, bottom } => {
            let (left, right) = if right { (b.left, (b.right + dx).max(b.left + least)) } else { ((b.left + dx).min(b.right - least), b.right) };
            let (top, bottom) = if bottom { (b.top, (b.bottom + dy).max(b.top + least)) } else { ((b.top + dy).min(b.bottom - least), b.bottom) };
            Box2::new(left, top, right, bottom)
        }
    }
}

pub fn follow(grip: Grip, from: (i32, i32), b: Box2, x: i32, y: i32) {
    let a = app();
    a.board.pulled = Some(pulled(grip, (x - from.0, y - from.1), b));
    a.board.dirty = true;
}

pub fn up(grip: Grip, from: (i32, i32), b: Box2, x: i32, y: i32) {
    let a = app();
    a.board.pulled = None;
    a.board.dirty = true;
    // A click with an unsteady hand moves nothing
    if (x - from.0).abs().max((y - from.1).abs()) < 3 {
        return;
    }
    let to = pulled(grip, (x - from.0, y - from.1), b);
    let Some((_, chart)) = chosen() else { return };
    let (first, last) = a.board.view.pulled(chart, [to.left - b.left, to.top - b.top, to.right - b.right, to.bottom - b.bottom]);
    let n = a.board.chart.unwrap_or(0);
    // Only its place is new, so the original of the file is still right
    a.doc.change_sheet(a.sheet, Area::cell(first.at), &mut |s| if let Some(chart) = s.charts.get_mut(n) {
        (chart.first, chart.last) = (first, last);
    });
    changed();
}

/// Names of the kinds for a list.
pub fn kinds() -> alloc::string::String {
    KINDS.iter().map(|k| t(k.1)).collect::<Vec<_>>().join("|")
}

pub fn key(k: &ui::KeyEvent) -> bool {
    if app().board.chart.is_none() {
        return false;
    }
    match k.keycode {
        ui::KEY_DELETE | ui::KEY_BACKSPACE => delete(),
        ui::KEY_ESCAPE => choose(None),
        _ => {
            if !k.ctrl() && !k.shift() && !k.alt() {
                choose(None);
            }
            return false;
        }
    }
    true
}
