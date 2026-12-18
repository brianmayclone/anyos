// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Message list construction.

use libanyui_client as anyui;

pub(crate) fn build(background: u32, text: u32, tr: fn(&str) -> &str) -> anyui::DataGrid {
    let grid = anyui::DataGrid::new(800, 300);
    grid.set_columns(&[
        anyui::ColumnDef::new("").width(30),
        anyui::ColumnDef::new(tr("From")).width(180),
        anyui::ColumnDef::new(tr("Subject")).width(300),
        anyui::ColumnDef::new(tr("Category")).width(110),
        anyui::ColumnDef::new(tr("Date")).width(120),
        anyui::ColumnDef::new(tr("Size")).width(70).align(anyui::ALIGN_RIGHT),
    ]);
    grid.set_row_height(32);
    grid.set_header_height(28);
    grid.set_color(background);
    grid.set_text_color(text);
    grid
}
