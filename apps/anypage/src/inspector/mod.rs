// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The panels on the right. They show what is selected and change it.

mod document;
mod picture;
mod table;
mod text;

use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::app;

const WIDTH: u32 = 286;
/// Windows that are narrower begin without it.
const LEAST: u32 = 760;

pub struct Inspector {
    panel: ui::View,
    tabs: ui::SegmentedControl,
    format: ui::ScrollView,
    paper: ui::ScrollView,
    text: text::Panel,
    table: table::Panel,
    picture: picture::Panel,
    document: document::Panel,
    pub stale: bool,
    wanted: bool,
    shown: bool,
}

impl Inspector {
    pub fn new(win: &ui::Window) -> Self {
        libinspector::connect(crate::commands::run, || app().focus());
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_RIGHT);
        panel.set_size(WIDTH, 400);
        libinspector::paint(&panel, libinspector::Role::Ground);
        let head = ui::View::new();
        head.set_dock(ui::DOCK_TOP);
        head.set_size(WIDTH, 48);
        libinspector::paint(&head, libinspector::Role::Ground);
        let tabs = ui::SegmentedControl::new(&alloc::format!("{}|{}", t("Format"), t("Document")));
        tabs.set_position(libinspector::MARGIN, 10);
        tabs.set_size(libinspector::ROOM, 28);
        tabs.on_active_changed(|_| {
            app().inspector.stale = true;
            app().inspector.turn();
        });
        head.add(&tabs);
        panel.add(&head);
        win.add(&panel);
        let (format, body) = libinspector::page(&panel);
        let picture = picture::Panel::new(&body);
        let table = table::Panel::new(&body);
        let text = text::Panel::new(&body);
        let (paper, body) = libinspector::page(&panel);
        let document = document::Panel::new(&body);
        paper.set_visible(false);
        Self { panel, tabs, format, paper, text, table, picture, document, stale: true, wanted: true, shown: true }
    }

    fn turn(&self) {
        let document = self.tabs.get_state() == 1;
        self.format.set_visible(!document);
        self.paper.set_visible(document);
    }

    pub fn toggle(&mut self) {
        self.wanted = !self.shown;
        self.set(self.wanted);
    }

    fn set(&mut self, on: bool) {
        self.shown = on;
        self.panel.set_visible(on);
        self.stale = true;
    }

    /// The user has changed between light and dark.
    pub fn theme_changed(&self) {
        libinspector::repaint();
    }

    /// Before a command: takes over a number that is still being typed.
    pub fn finish(&self) {
        libinspector::take_all();
    }

    /// PDF files have none.
    pub fn for_text(&mut self, on: bool) {
        self.set(on && self.wanted);
    }

    pub fn fit(&mut self, width: u32) {
        self.set(self.wanted && width >= LEAST);
    }

    /// Brings the open panel in line with the selection.
    pub fn show(&self) {
        if !self.shown {
            return;
        }
        let a = app();
        if self.tabs.get_state() == 1 {
            return self.document.show();
        }
        let picture = a.text.chosen.is_some();
        self.picture.show(picture);
        self.table.show(!picture && a.text.editor.in_table().is_some());
        self.text.show(!picture);
    }
}
