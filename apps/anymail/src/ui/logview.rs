// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Log viewer window: all anyMail messages, newest first, with the reason
//! for failed connections.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use libanyui_client as anyui;

use crate::applog::{self, Entry, Level};

fn visible(errors_only: bool) -> Vec<Entry> {
    let mut v: Vec<Entry> = applog::snapshot()
        .into_iter()
        .filter(|e| !errors_only || e.level != Level::Info)
        .collect();
    v.reverse();
    v
}

fn fill(grid: &anyui::DataGrid, rows: &[Entry]) {
    let c = crate::tc();
    grid.set_row_count(rows.len() as u32);
    let mut colors: Vec<u32> = Vec::with_capacity(rows.len() * 4);
    let mut marks = Vec::with_capacity(rows.len() * 4);
    for (i, e) in rows.iter().enumerate() {
        let r = i as u32;
        grid.set_cell(r, 0, &e.time);
        grid.set_cell(r, 1, e.level.label());
        grid.set_cell(r, 2, &e.account);
        grid.set_cell(r, 3, &e.text);
        let none = anyui::Mark::None;
        marks.extend([none, match e.level {
            Level::Error => anyui::Mark::Error,
            Level::Warn => anyui::Mark::Warning,
            Level::Info => none,
        }, none, none]);
        colors.extend_from_slice(&[c.text_secondary, c.text, c.text_secondary, c.text]);
    }
    grid.set_cell_colors(&colors);
    grid.set_cell_marks(&marks);
}

pub(crate) fn open() {
    let t = anyos_std::i18n::t;
    let c = crate::tc();
    let win = anyui::Window::new(t("Log Viewer"), -1, -1, 980, 560);
    win.set_color(c.window_bg);

    let bar = anyui::View::new();
    bar.set_dock(anyui::DOCK_BOTTOM);
    bar.set_size(980, 44);
    bar.set_color(c.window_bg);
    let btn_errors = anyui::Button::new(t("Errors only"));
    btn_errors.set_position(8, 8);
    btn_errors.set_size(120, 28);
    let btn_copy = anyui::Button::new(t("Copy"));
    btn_copy.set_position(136, 8);
    btn_copy.set_size(90, 28);
    let btn_clear = anyui::Button::new(t("Clear"));
    btn_clear.set_position(234, 8);
    btn_clear.set_size(90, 28);
    let btn_close = anyui::Button::new(t("Close"));
    btn_close.set_position(332, 8);
    btn_close.set_size(90, 28);
    let info = anyui::Label::new("");
    info.set_position(440, 12);
    info.set_size(530, 20);
    info.set_text_color(c.text_secondary);
    bar.add(&btn_errors);
    bar.add(&btn_copy);
    bar.add(&btn_clear);
    bar.add(&btn_close);
    bar.add(&info);
    win.add(&bar);

    // Full text of the selected entry (grid cells are truncated).
    let detail = anyui::Label::new("");
    detail.set_dock(anyui::DOCK_BOTTOM);
    detail.set_size(980, 54);
    detail.set_text_color(c.text);
    win.add(&detail);

    let grid = anyui::DataGrid::new(960, 440);
    grid.set_dock(anyui::DOCK_FILL);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("Time")).width(150),
        anyui::ColumnDef::new(t("Level")).width(100),
        anyui::ColumnDef::new(t("Account")).width(190),
        anyui::ColumnDef::new(t("Message")).width(560),
    ]);
    grid.set_color(c.editor_bg);
    grid.set_text_color(c.text);
    win.add(&grid);

    let errors_only = Rc::new(Cell::new(false));
    let rows: Rc<RefCell<Vec<Entry>>> = Rc::new(RefCell::new(Vec::new()));
    let shown_rev = Rc::new(Cell::new(u32::MAX));

    let refresh = {
        let (grid, info, errors_only, rows, shown_rev) = (
            grid.clone(),
            info.clone(),
            errors_only.clone(),
            rows.clone(),
            shown_rev.clone(),
        );
        Rc::new(move |force: bool| {
            let rev = applog::revision();
            if !force && rev == shown_rev.get() {
                return;
            }
            shown_rev.set(rev);
            let list = visible(errors_only.get());
            fill(&grid, &list);
            info.set_text(&format!("{} {}", list.len(), t("entries")));
            *rows.borrow_mut() = list;
        })
    };
    refresh(true);

    grid.on_selection_changed({
        let (grid, rows, detail) = (grid.clone(), rows.clone(), detail.clone());
        move |_| {
            let r = grid.selected_row() as usize;
            if let Some(e) = rows.borrow().get(r) {
                detail.set_text(&format!("{}  {}  {}", e.time, e.level.label(), e.text));
            }
        }
    });

    btn_errors.on_click({
        let (errors_only, refresh, btn_errors) =
            (errors_only.clone(), refresh.clone(), btn_errors.clone());
        move |_| {
            errors_only.set(!errors_only.get());
            btn_errors.set_text(if errors_only.get() {
                t("Show all")
            } else {
                t("Errors only")
            });
            refresh(true);
        }
    });
    btn_copy.on_click({
        let (grid, rows) = (grid.clone(), rows.clone());
        move |_| {
            let list = rows.borrow();
            let r = grid.selected_row() as usize;
            let text: String = if let Some(e) = list.get(r) {
                format!("{} {} {} {}", e.time, e.level.label(), e.account, e.text)
            } else {
                // Nothing selected: copy everything shown (oldest first).
                let mut s = String::new();
                for e in list.iter().rev() {
                    s.push_str(&format!(
                        "{} {} {} {}\n",
                        e.time,
                        e.level.label(),
                        e.account,
                        e.text
                    ));
                }
                s
            };
            anyui::clipboard_set(&text);
        }
    });
    btn_clear.on_click({
        let (refresh, detail) = (refresh.clone(), detail.clone());
        move |_| {
            applog::clear();
            detail.set_text("");
            refresh(true);
        }
    });

    // Live update while the window is open.
    let timer = anyui::set_timer(1000, {
        let refresh = refresh.clone();
        move || refresh(false)
    });
    btn_close.on_click({
        let win = win.clone();
        move |_| {
            anyui::kill_timer(timer);
            win.destroy();
        }
    });
    win.on_close(move |_| anyui::kill_timer(timer));
}
