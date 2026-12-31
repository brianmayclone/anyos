// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Rows, columns and cells of the table with the caret.

use anyos_std::i18n::t;
use libanyui_client as ui;
use libdocument::length::HALF_POINT;
use libdocument::{Border, Borders, Table};
use ui::Widget;

use super::parts::*;
use crate::commands as c;
use crate::{app, changed};

pub struct Panel {
    group: ui::View,
    header: Switch,
    lines: Switch,
    ground: Colour,
}

fn change(change: impl FnOnce(&mut Table, usize, usize)) {
    let editor = &mut app().editor;
    if let Some(at) = editor.in_table() {
        editor.change_table(&at.table, |table| change(table, at.row, at.cell));
        changed();
    }
}

fn set_ground(colour: libdocument::Colour) {
    change(|table, row, cell| {
        if let Some(cell) = table.rows.get_mut(row).and_then(|r| r.cells.get_mut(cell)) {
            cell.ground = colour;
        }
    });
}

impl Panel {
    pub fn new(page: &ui::View) -> Self {
        let group = group(page, "Table");
        let line = row(&group);
        caption(&line, "Rows");
        action(&line, CONTROL, "row-insert-top", "Insert Row Above", c::ROW_ABOVE);
        action(&line, CONTROL + 35, "row-insert-bottom", "Insert Row Below", c::ROW_BELOW);
        action(&line, CONTROL + 70, "row-remove", "Delete Row", c::DELETE_ROW);
        let line = row(&group);
        caption(&line, "Columns");
        action(&line, CONTROL, "column-insert-left", "Insert Column Left", c::COLUMN_LEFT);
        action(&line, CONTROL + 35, "column-insert-right", "Insert Column Right", c::COLUMN_RIGHT);
        action(&line, CONTROL + 70, "column-remove", "Delete Column", c::DELETE_COLUMN);
        let header = switch(&group, "Repeat first row on each page", |on| change(|table, ..| table.rows[0].header = on));
        let lines = switch(&group, "Lines", |on| change(|table, ..| {
            let line = Border { width: if on { HALF_POINT } else { 0 }, ..Default::default() };
            table.format.borders = Borders { top: line, left: line, bottom: line, right: line };
            (table.format.between_rows, table.format.between_columns) = (line, line);
        }));
        let line = row(&group);
        caption(&line, "Cell color");
        let ground = colour(&line, |rgb| set_ground(libdocument::Colour::Rgb(rgb)));
        let none = ui::IconButton::new("");
        none.set_flat_style(true);
        none.set_system_icon("x", ui::IconType::Outline, ui::theme::colors().text_secondary, 16);
        none.set_tooltip(t("No Color"));
        place(&line, &none, CONTROL + 54, 28);
        none.on_click(|_| set_ground(libdocument::Colour::Auto));
        Self { group, header, lines, ground }
    }

    pub fn show(&self, on: bool) {
        self.group.set_visible(on);
        let editor = &app().editor;
        let Some(at) = editor.in_table().filter(|_| on) else { return };
        let Some(table) = editor.table_at(&at.table) else { return };
        self.header.show(table.rows.first().is_some_and(|r| r.header));
        self.lines.show(table.format.between_rows.width > 0 || !table.format.borders.is_none());
        let cell = table.rows.get(at.row).and_then(|r| r.cells.get(at.cell));
        self.ground.show(match cell.map(|c| c.ground) {
            Some(libdocument::Colour::Rgb(rgb)) => rgb,
            _ => 0xFF_FFFF,
        });
    }
}
