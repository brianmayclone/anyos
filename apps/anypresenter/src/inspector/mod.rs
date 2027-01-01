// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The panels on the right. They show what is chosen and change it.

mod motion;
mod shape;
mod slide;
mod text;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libslides::desk::takes_text;
use libslides::Kind;

use crate::{app, changed};

const WIDTH: u32 = 286;
/// Windows that are narrower begin without it.
const LEAST: u32 = 900;

pub struct Inspector {
    panel: ui::View,
    tabs: ui::SegmentedControl,
    format: ui::ScrollView,
    sheet: ui::ScrollView,
    hint: ui::View,
    shape: shape::Panel,
    motion: motion::Panel,
    text: text::Panel,
    slide: slide::Panel,
    pub stale: bool,
    wanted: bool,
    shown: bool,
}

/// Runs a change of the desk and shows it.
fn with(change: impl FnOnce(&mut libslides::Desk)) {
    change(&mut app().desk);
    changed();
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
        let tabs = ui::SegmentedControl::new(&alloc::format!("{}|{}", t("Format"), t("Slide")));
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
        let hint = ui::View::new();
        hint.set_dock(ui::DOCK_TOP);
        hint.set_size(WIDTH, 120);
        libinspector::paint(&hint, libinspector::Role::Ground);
        let words = ui::Label::new(t("Choose something on the slide to change its look."));
        words.set_position(libinspector::MARGIN, 40);
        words.set_size(libinspector::ROOM, 60);
        words.set_font_size(13);
        words.set_text_align(ui::TEXT_ALIGN_CENTER);
        libinspector::paint(&words, libinspector::Role::Quiet);
        hint.add(&words);
        body.add(&hint);
        let text = text::Panel::new(&body);
        let shape = shape::Panel::new(&body);
        let motion = motion::Panel::new(&body);
        let (sheet, body) = libinspector::page(&panel);
        let slide = slide::Panel::new(&body);
        sheet.set_visible(false);
        Self { panel, tabs, format, sheet, hint, shape, motion, text, slide, stale: true, wanted: true, shown: true }
    }

    fn turn(&self) {
        let slide = self.tabs.get_state() == 1;
        self.format.set_visible(!slide);
        self.sheet.set_visible(slide);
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

    pub fn theme_changed(&self) {
        libinspector::repaint();
    }

    /// Before a command: takes over a number that is still being typed.
    pub fn finish(&self) {
        libinspector::take_all();
    }

    pub fn fit(&mut self, width: u32) {
        self.set(self.wanted && width >= LEAST);
    }

    /// Brings the open panel in line with what is chosen.
    pub fn show(&self) {
        if !self.shown {
            return;
        }
        if self.tabs.get_state() == 1 {
            return self.slide.show();
        }
        let first = app().desk.first().cloned();
        self.hint.set_visible(first.is_none());
        self.shape.show(first.as_deref());
        self.motion.show(first.is_some());
        self.text.show(first.as_ref().is_some_and(|s| takes_text(s) && matches!(s.kind, Kind::Form(_))));
    }
}
