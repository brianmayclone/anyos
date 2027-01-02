// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The bar at the top: new slides, what can be inserted, zoom and the show.

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::app;
use crate::board::Zoom;
use crate::commands::{self as c, run};
use crate::insert::SHAPES;

pub struct Bar {
    undo: ui::IconButton,
    redo: ui::IconButton,
    zoom: ui::DropDown,
    space: ui::View,
    /// Everything beside the space, in points of the window.
    used: u32,
    /// Left out when the window is narrow. The menu has them too.
    extra: Vec<ui::Control>,
    extra_width: u32,
}

const GAP: u32 = 4;
const ZOOM: u32 = 118;
const STEPS: [u32; 7] = [25, 50, 75, 100, 150, 200, 400];

impl Bar {
    pub fn new(win: &ui::Window) -> Self {
        let bar = ui::bars::toolbar(win);
        let mut used = 18;
        let mut tool = |glyph: &str, tip: &str, id: u32| {
            let button = bar.add_tool(glyph, t(tip));
            if id != 0 {
                button.on_click(move |_| run(id));
            }
            used += 32 + GAP;
            button
        };
        tool("layout-sidebar", "Slides", c::LIST);
        tool("square-plus", "New Slide", c::NEW_SLIDE);
        let line = bar.add_separator();
        let mut extra = alloc::vec![ui::Control::from_id(line.id())];
        let undo = tool("arrow-back-up", "Undo", c::UNDO);
        let redo = tool("arrow-forward-up", "Redo", c::REDO);
        let names: Vec<String> = STEPS.iter().map(|p| alloc::format!("{p} %")).chain([String::from(t("Fit Slide"))]).collect();
        let zoom = ui::DropDown::new(&names.join("|"));
        zoom.set_size(ZOOM, ui::bars::FIELD_H);
        zoom.set_tooltip(t("Zoom"));
        zoom.set_selected_index(STEPS.len() as u32);
        zoom.on_selection_changed(|e| {
            let zoom = STEPS.get(e.index as usize).map_or(Zoom::Fit, |p| Zoom::Percent(*p));
            app().board.set_zoom(zoom);
            app().focus();
        });
        bar.add(&zoom);
        extra.push(ui::Control::from_id(zoom.id()));
        bar.add_separator();
        tool("text-plus", "Text Box", c::TEXT_BOX);
        let shapes = tool("triangle-square-circle", "Shape", 0);
        let menu = ui::ContextMenu::new(&SHAPES.map(|s| t(s.1)).join("|"));
        menu.on_item_click(|e| run(c::SHAPE + e.index));
        win.add(&menu);
        shapes.set_context_menu(&menu);
        shapes.on_click(move |_| shapes.open_popup());
        tool("photo", "Image", c::PICTURE);
        let space = ui::View::new();
        space.set_size(10, 10);
        bar.add(&space);
        tool("player-play", "Start Slide Show", c::SHOW_HERE);
        tool("layout-sidebar-right", "Inspector", c::INSPECTOR);
        let extra_width = ZOOM + GAP + 1 + GAP;
        Self { undo, redo, zoom, space, used: used + extra_width + 1 + GAP + 2 * GAP, extra, extra_width }
    }

    pub fn show_undo(&self, undo: bool, redo: bool) {
        self.undo.set_enabled(undo);
        self.redo.set_enabled(redo);
        self.show_zoom();
    }

    fn show_zoom(&self) {
        let index = match app().board.zoom() {
            Zoom::Fit => Some(STEPS.len()),
            Zoom::Percent(p) => STEPS.iter().position(|s| *s == p),
        };
        // The status bar names every other size.
        self.zoom.set_selected_index(index.map_or(u32::MAX, |i| i as u32));
    }

    pub fn fit(&self, width: u32) {
        let all = width >= self.used + 20;
        self.extra.iter().for_each(|control| control.set_visible(all));
        let used = if all { self.used } else { self.used - self.extra_width };
        self.space.set_size(width.saturating_sub(used).max(1), 10);
    }
}
