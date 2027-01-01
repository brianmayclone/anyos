//! What the selected numbers come to.
use crate::{app, ui};
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};

pub struct Status {
    left: ui::Label,
    zoom: ui::Label,
    shown: (String, u16),
}

impl Status {
    pub fn new(win: &ui::Window) -> Self {
        let bar = ui::bars::status_bar(win);
        let zoom = ui::bars::status_text(&bar, ui::DOCK_RIGHT, 60, ui::TEXT_ALIGN_RIGHT);
        let left = ui::bars::status_text(&bar, ui::DOCK_FILL, 300, ui::TEXT_ALIGN_LEFT);
        Status { left, zoom, shown: Default::default() }
    }
}

pub fn refresh() {
    let a = app();
    let mut parts: Vec<String> = Vec::new();
    if a.pivots.old {
        parts.push(t("The pivot tables are out of date").into());
    }
    if !a.board.selection.is_single(a.sheet()) {
        let s = libsheet::show::summary(a.doc.book(), a.sheet, &a.board.selection.areas);
        // In the format of the first number, so that money stays money
        let first = a.board.selection.areas.iter().flat_map(|area| a.sheet().cells(*area)).find(|(_, cell)| matches!(cell.value, libsheet::Value::Number(_)));
        let format = first.map_or_else(|| a.style().format.clone(), |(_, cell)| a.doc.book().styles.get(cell.style).format.clone());
        let show = |n: f64| libnumfmt::show(n, &format, a.doc.book().locale, a.doc.book().from_1904).text;
        if s.numbers > 0 {
            parts.push(tf("Sum: {}", &[&show(s.sum)]));
            if let Some(average) = s.average {
                parts.push(tf("Average: {}", &[&show(average)]));
            }
        }
        if s.count > 0 {
            parts.push(tf("Count: {}", &[&s.count]));
        }
    }
    let text = parts.join("     ");
    if text != a.status.shown.0 {
        a.status.left.set_text(&text);
        a.status.shown.0 = text;
    }
    if a.board.zoom != a.status.shown.1 {
        a.status.zoom.set_text(&format!("{} %", a.board.zoom));
        a.status.shown.1 = a.board.zoom;
    }
}
