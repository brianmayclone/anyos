// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Comparison columns, row actions and the context menu.

use anyos_std::i18n;
use anyui::Widget;
use libanyui_client as anyui;

use crate::edit::start_edit;
use crate::filter::{toggle_ignore_blank_lines, toggle_ignore_comments, toggle_ignore_whitespace};
use crate::grid::heading;
use crate::merge::{
    handle_separator_click, insert_hunk_to_left_above, insert_hunk_to_right_above,
    update_current_hunk_for_row,
};
use crate::state::app;
use crate::view::{cycle_tab_width, cycle_theme, save_as_left, save_as_right, toggle_whitespace};

pub(crate) fn create(win: &anyui::Window, left: &str, right: &str) -> anyui::DataGrid {
    let grid = anyui::DataGrid::new(780, 430);
    grid.set_empty_text(i18n::t("Open two files to compare them."));
    grid.set_dock(anyui::DOCK_FILL);
    grid.set_row_height(20);
    grid.set_header_height(24);
    grid.set_columns(&[
        anyui::ColumnDef::new("#").width(50).align(anyui::ALIGN_RIGHT),
        anyui::ColumnDef::new(heading(left, i18n::t("Left"))).width(330),
        anyui::ColumnDef::new(" ").width(50).align(anyui::ALIGN_CENTER),
        anyui::ColumnDef::new("#").width(50).align(anyui::ALIGN_RIGHT),
        anyui::ColumnDef::new(heading(right, i18n::t("Right"))).width(330),
    ]);
    let ctx_menu = anyui::ContextMenu::new(&i18n::t_items(
        "Save As Left|Save As Right|-|Ignore Whitespace|Ignore Blank Lines|Ignore Comments|-|Insert > Above|< Insert Above|-|Cycle Theme|Tab Width 2/4/8|Show Whitespace",
    ));
    grid.set_context_menu(&ctx_menu);

    win.add(&grid);

    ctx_menu.on_item_click(|e| match e.index {
        0 => save_as_left(),
        1 => save_as_right(),
        3 => toggle_ignore_whitespace(),
        4 => toggle_ignore_blank_lines(),
        5 => toggle_ignore_comments(),
        7 => insert_hunk_to_right_above(),
        8 => insert_hunk_to_left_above(),
        10 => cycle_theme(),
        11 => cycle_tab_width(),
        12 => toggle_whitespace(),
        _ => {}
    });
    grid
}

pub(crate) fn bind_rows() {
    // Track current hunk on row selection; handle separator column click for merge
    app().grid.on_selection_changed(|e| {
        if e.index != u32::MAX {
            let row = e.index as usize;
            let click_col = app().grid.click_column();
            if click_col == 2 {
                // Click on separator column — trigger merge if row is in a hunk
                handle_separator_click(row);
            } else {
                update_current_hunk_for_row(row);
            }
        }
    });

    // Double-click a row to edit
    app().grid.on_submit(|e| {
        start_edit(e.index as usize);
    });
}
