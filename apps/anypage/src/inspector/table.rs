// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Rows, columns and cells of the table with the caret.

use anyos_std::i18n::t;
use libanyui_client as ui;
use libdocument::length::HALF_POINT;
use libdocument::{Border, Borders, Colour, Table};
use ui::Widget;

use super::parts::*;
use crate::commands as c;
use crate::{app, changed};

pub struct Panel {
    group: ui::View,
    header: Switch,
    lines: Switch,
    ground: Well,
}

fn change(change: impl FnOnce(&mut Table, usize, usize)) {
    let editor = &mut app().text.editor;
    if let Some(at) = editor.in_table() {
        editor.change_table(&at.table, |table| change(table, at.row, at.cell));
        changed();
    }
}

fn set_ground(colour: Colour) {
    change(|table, row, cell| {
        if let Some(cell) = table.rows.get_mut(row).and_then(|r| r.cells.get_mut(cell)) {
            cell.ground = colour;
        }
    });
}

impl Panel {
    pub fn new(page: &ui::View) -> Self {
        let group = group(page, "Tables");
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
        let header = switch(&group, "Repeat first row on each page", |on| change(|table, _, _| table.rows[0].header = on));
        let lines = switch(&group, "Borders", |on| change(|table, _, _| {
            let line = Border { width: if on { HALF_POINT } else { 0 }, ..Default::default() };
            table.format.borders = Borders { top: line, left: line, bottom: line, right: line };
            (table.format.between_rows, table.format.between_columns) = (line, line);
            // What single cells have of their own would still be seen.
            for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
                (cell.top, cell.left, cell.bottom, cell.right) = (None, None, None, None);
            }
        }));
        let line = row(&group);
        caption(&line, "Cell color");
        let ground = well(&line, |rgb| set_ground(Colour::Rgb(rgb)));
        let none = ui::IconButton::new("");
        none.set_flat_style(true);
        none.set_system_icon("x", ui::IconType::Outline, ui::theme::colors().text_secondary, 16);
        none.set_tooltip(t("No Color"));
        place(&line, &none, CONTROL + 54, 28);
        none.on_click(|_| set_ground(Colour::Auto));
        Self { group, header, lines, ground }
    }

    pub fn show(&self, on: bool) {
        self.group.set_visible(on);
        let editor = &app().text.editor;
        let Some(at) = editor.in_table().filter(|_| on) else { return };
        let Some(table) = editor.table_at(&at.table) else { return };
        self.header.show(table.rows.first().is_some_and(|r| r.header));
        let cell = table.rows.get(at.row).and_then(|r| r.cells.get(at.cell));
        let own = cell.is_some_and(|c| [c.top, c.left, c.bottom, c.right].iter().flatten().any(|line| line.width > 0));
        self.lines.show(own || table.format.between_rows.width > 0 || !table.format.borders.is_none());
        self.ground.show(match cell.map(|c| c.ground) {
            Some(Colour::Rgb(rgb)) => rgb,
            _ => 0xFF_FFFF,
        });
    }
}
