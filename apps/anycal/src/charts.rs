//! Charts: make one of the selected cells, move and size it, take it away.
use crate::{app, changed, commands, moved, pointer::Drag, question, ui};
use alloc::{sync::Arc, vec::Vec};
use anyos_std::i18n::t;
use libsheet::{chart::{Chart, Kind}, Area};
use libsheetview::{libchart::{self, Data}, Box2, Grip};

/// Smaller than this, in points, a chart cannot be caught again.
const LEAST: i32 = 60;

pub const KINDS: [(Kind, &str); 8] = [
    (Kind::Columns, "Column Chart"),
    (Kind::Bars, "Bar Chart"),
    (Kind::Lines, "Line Chart"),
    (Kind::Areas, "Area Chart"),
    (Kind::Pie, "Pie Chart"),
    (Kind::Ring, "Ring Chart"),
    (Kind::Scatter { lines: false }, "Point Chart"),
    (Kind::Net { filled: false }, "Net Chart"),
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
        if chart.is_some() {
            a.board.picture = None;
        }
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
    // The keys belong to the new chart, not to the button
    a.board.canvas.focus();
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

/// Copies the selected chart: a picture for other programs, the chart itself for this one.
pub fn take(cut: bool) {
    let a = app();
    let Some((n, chart)) = chosen() else { return };
    let chart = chart.clone();
    if let Some(data) = a.board.charts.get(n) {
        let part = a.board.view.parts().pop();
        let size = part.map_or(Box2::default(), |p| a.board.view.chart(&chart, &p));
        // On paper, not on the ground of a dark window, and twice as fine as the screen shows it
        let fine = if size.width() as i64 * size.height() as i64 > 1_000_000 { 1 } else { 2 };
        let (width, height) = (size.width() * fine, size.height() * fine);
        let mut pixels = alloc::vec![0u32; width.max(0) as usize * height.max(0) as usize];
        let all = Box2::new(0, 0, width, height);
        let mut frame = libsheetview::Frame::new(&mut pixels, width, height, &crate::fonts::Fonts);
        libsheetview::draw_chart(&mut frame, &chart, data, all, all, a.board.view.unit() * fine as f64, &libsheetview::pages::PAPER);
        let points = |emu: i32| a.board.view.emu(emu) / 9525;
        let title = match &chart.title {
            Some(libsheet::chart::Title::Text(text)) => text.clone(),
            _ => t("Chart").into(),
        };
        ui::clipboard_set(&title);
        ui::clipboard_set_html(&alloc::format!("<img width=\"{}\" height=\"{}\" src=\"{}\">", points(size.width()), points(size.height()), crate::picture::data_uri(width as u32, height as u32, &pixels)));
    }
    (a.clip, a.board.copied) = (None, None);
    (a.chart_clip, a.picture_clip) = (Some((chart, ui::clipboard_sequence())), None);
    if cut {
        delete();
    }
}

/// Puts the copied chart at the selected cell. `false` if none was copied.
pub fn paste() -> bool {
    let a = app();
    let Some((chart, _)) = a.chart_clip.as_ref().filter(|c| c.1.is_some() && c.1 == ui::clipboard_sequence()) else { return false };
    let mut chart = chart.clone();
    let Some(part) = a.board.view.parts().pop() else { return true };
    let from = a.board.view.chart(&chart, &part);
    // Over itself nobody would see it
    let to = a.board.view.place(Area::cell(a.active()));
    let (x, y) = if a.board.chart.is_some() { (from.left + from.width() / 12, from.top + from.height() / 12) } else { (to.left, to.top) };
    let (dx, dy) = (x - from.left, y - from.top);
    (chart.first, chart.last) = a.board.view.pulled(&chart, [dx, dy, dx, dy]);
    let count = a.sheet().charts.len();
    let area = Area::cell(chart.first.at);
    a.doc.change_sheet(a.sheet, area, &mut |s| s.charts.push(chart.clone()));
    changed();
    choose(Some(count));
    true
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
