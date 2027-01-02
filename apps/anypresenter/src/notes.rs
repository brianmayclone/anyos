// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The notes of the speaker below the slide.

use alloc::string::String;
use alloc::vec;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libslides::Desk;

use libslides::text;

use crate::app;

const HEIGHT: u32 = 112;
/// The state of a text area whose long lines go on in the next one.
pub const WRAPS: u32 = 3;

pub struct Notes {
    panel: ui::View,
    title: ui::Label,
    field: ui::TextArea,
    /// The slide whose notes are shown, and their text.
    shown: (u32, String),
    visible: bool,
}

impl Notes {
    pub fn new(win: &ui::Window) -> Self {
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_BOTTOM);
        panel.set_size(400, HEIGHT);
        let title = ui::Label::new(t("Notes"));
        title.set_dock(ui::DOCK_TOP);
        title.set_size(200, 18);
        title.set_margin(14, 6, 14, 2);
        title.set_font_size(12);
        panel.add(&title);
        let field = ui::TextArea::new();
        field.set_state(WRAPS);
        field.set_dock(ui::DOCK_FILL);
        field.set_margin(10, 0, 10, 8);
        field.on_text_changed(|_| {
            let a = app();
            let new = read(&a.notes.field);
            if new != a.notes.shown.1 {
                a.desk.set_notes(&new);
                a.notes.shown.1 = new;
                a.inspector.stale = true;
            }
        });
        panel.add(&field);
        win.add(&panel);
        let notes = Self { panel, title, field, shown: (0, String::new()), visible: true };
        notes.theme_changed();
        notes
    }

    pub fn theme_changed(&self) {
        let tc = ui::theme::colors();
        self.panel.set_color(tc.sidebar_bg);
        self.title.set_text_color(tc.text_secondary);
    }

    pub fn toggle(&mut self) {
        self.visible = !self.visible;
        self.panel.set_visible(self.visible);
    }

    pub fn show(&mut self, desk: &Desk) {
        let Some(slide) = desk.slide() else { return };
        let now = (slide.id, text::plain(&slide.notes));
        if now != self.shown {
            self.field.set_text(&now.1);
            self.shown = now;
        }
    }
}

/// The whole text of a field, however long it is.
fn read(field: &ui::TextArea) -> String {
    let mut size = 4096;
    loop {
        let mut buffer = vec![0u8; size];
        let length = field.get_text(&mut buffer) as usize;
        if length < size || size >= 1 << 20 {
            return String::from_utf8_lossy(&buffer[..length.min(size)]).into_owned();
        }
        size *= 4;
    }
}
