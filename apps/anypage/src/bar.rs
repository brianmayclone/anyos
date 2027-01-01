// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The bar at the top: views, zoom and what can be inserted. Formatting is in the
//! inspector.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as ui;
use libpages::Zoom;
use ui::Widget;

use crate::app;
use crate::commands::{self as c, run};

pub struct Bar {
    bar: ui::Toolbar,
    undo: ui::IconButton,
    redo: ui::IconButton,
    zoom: ui::DropDown,
    space: ui::View,
    /// Everything left of the space, in pixels.
    used: u32,
    /// Left out when the window is narrow. The menu has them too.
    extra: Vec<ui::Control>,
    extra_width: u32,
}

const GAP: u32 = 4;
const STEPS: [u32; 9] = [50, 75, 100, 125, 150, 200, 300, 400, 600];

impl Bar {
    pub fn new(win: &ui::Window) -> Self {
        let bar = ui::bars::toolbar(win);
        let mut used = 18;
        let mut tool = |glyph: &str, tip: &str, id: u32| {
            let button = bar.add_tool(glyph, t(tip));
            button.on_click(move |_| run(id));
            used += 32 + GAP;
            button
        };
        tool("layout-sidebar", "Pages and headings", c::THUMBS);
        let undo = tool("arrow-back-up", "Undo", c::UNDO);
        let redo = tool("arrow-forward-up", "Redo", c::REDO);
        let names: Vec<String> = STEPS.iter().map(|p| alloc::format!("{p} %")).chain([String::from(t("Fit Width")), String::from(t("Fit Page"))]).collect();
        let zoom = ui::DropDown::new(&names.join("|"));
        zoom.set_size(118, ui::bars::FIELD_H);
        zoom.set_tooltip(t("Zoom"));
        zoom.set_selected_index(2);
        zoom.on_selection_changed(|e| {
            let count = STEPS.len() as u32;
            c::zoom_to(match e.index {
                n if n < count => Zoom::Percent(STEPS[n as usize]),
                n if n == count => Zoom::Width,
                _ => Zoom::Page,
            });
        });
        bar.add(&zoom);
        bar.add_separator();
        tool("table", "Insert table", c::TABLE);
        tool("photo", "Image", c::PICTURE);
        tool("link", "Link", c::LINK);
        let mut extra = Vec::new();
        for (glyph, tip, id) in [("page-break", "Page Break", c::PAGE_BREAK), ("superscript", "Footnote", c::FOOTNOTE)] {
            extra.push(ui::Control::from_id(tool(glyph, tip, id).id()));
        }
        let line = bar.add_separator();
        extra.push(ui::Control::from_id(line.id()));
        for (glyph, tip, id) in [("search", "Find", c::FIND), ("printer", "Print", c::PRINT)] {
            extra.push(ui::Control::from_id(tool(glyph, tip, id).id()));
        }
        let space = ui::View::new();
        space.set_size(10, 10);
        bar.add(&space);
        tool("layout-sidebar-right", "Inspector", c::INSPECTOR);
        let extra_width = 4 * (32 + GAP) + 1 + GAP;
        Self { bar, undo, redo, zoom, space, used: used + 118 + 2 * (1 + GAP) + 2 * GAP, extra, extra_width }
    }

    pub fn show(&self, on: bool) {
        self.bar.set_visible(on);
    }

    pub fn show_undo(&self, undo: bool, redo: bool) {
        self.undo.set_enabled(undo);
        self.redo.set_enabled(redo);
    }

    pub fn fit(&self, width: u32) {
        let all = width >= self.used + 20;
        self.extra.iter().for_each(|control| control.set_visible(all));
        let used = if all { self.used } else { self.used - self.extra_width };
        self.space.set_size(width.saturating_sub(used).max(1), 10);
    }

    pub fn show_zoom(&self) {
        let index = match app().view.zoom() {
            Zoom::Percent(p) => STEPS.iter().position(|s| *s == p),
            Zoom::Width => Some(STEPS.len()),
            Zoom::Page => Some(STEPS.len() + 1),
        };
        // The status bar names every other size.
        self.zoom.set_selected_index(index.map_or(u32::MAX, |i| i as u32));
    }
}
