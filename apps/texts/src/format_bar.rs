// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The one bar of the window: font, size, letters, lines, lists and what can
//! be inserted. It follows the caret. Everything else is in the menu.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use core::cell::{Cell, RefCell};
use libanyui_client as anyui;
use anyui::{IconButton, IconType, RichProp, Widget};

/// The fonts of the system for text.
const FONTS: [&str; 3] = ["Inter", "EB Garamond", "JetBrains Mono"];
/// Sizes in points.
const SIZES: [i32; 13] = [9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36, 48, 72];

/// A button that is marked while the caret stands in such a text.
struct Toggle {
    button: IconButton,
    glyph: &'static str,
    prop: RichProp,
    value: i32,
    on: Cell<bool>,
}

/// Buttons that go together when the window is narrow. Their commands are
/// also in the menu.
struct Group {
    separator: anyui::Divider,
    buttons: Vec<IconButton>,
}

/// Width of the bar up to the last button that always stays.
const FIRST: u32 = 354;
const BUTTON: u32 = 36;
const SEPARATOR: u32 = 6;

pub struct FormatBar {
    bar: anyui::Toolbar,
    editor: anyui::RichTextEditor,
    font: anyui::DropDown,
    size: anyui::DropDown,
    fonts: RefCell<Vec<String>>,
    sizes: RefCell<Vec<i32>>,
    shown_font: RefCell<String>,
    shown_size: Cell<i32>,
    toggles: Vec<Toggle>,
    groups: Vec<Group>,
    shown_groups: Cell<usize>,
}

impl FormatBar {
    pub fn new(win: &anyui::Window, editor: anyui::RichTextEditor) -> Self {
        let bar = anyui::bars::toolbar(win);
        let font = anyui::DropDown::new(&FONTS.join("|"));
        font.set_size(150, anyui::bars::FIELD_H);
        font.set_tooltip(t("Font"));
        bar.add(&font);
        font.on_selection_changed(|e| {
            let name = crate::app().bar.fonts.borrow().get(e.index as usize).cloned();
            if let Some(name) = name {
                crate::app().editor.set_font_name(&name);
            }
            crate::commands::done();
        });
        let size = anyui::DropDown::new("12");
        size.set_size(66, anyui::bars::FIELD_H);
        size.set_tooltip(t("Font size"));
        bar.add(&size);
        size.on_selection_changed(|e| {
            let half_points = crate::app().bar.sizes.borrow().get(e.index as usize).copied();
            if let Some(half_points) = half_points {
                crate::app().editor.set_prop(RichProp::HalfPoints, half_points as u32);
            }
            crate::commands::done();
        });

        let mut toggles = Vec::new();
        let mut toggle = |glyph: &'static str, tip: &str, prop: RichProp, value: i32| {
            let button = bar.add_tool(glyph, t(tip));
            button.on_click(move |_| {
                let editor = crate::app().editor;
                // A second click takes it back, except for the alignment.
                let on = editor.prop(prop) == value && !matches!(prop, RichProp::Align);
                editor.set_prop(prop, if on { 0 } else { value as u32 });
                crate::commands::done();
            });
            toggles.push(Toggle { button, glyph, prop, value, on: Cell::new(false) });
            button
        };
        let tool = |glyph: &str, tip: &str, action: fn()| {
            let button = bar.add_tool(glyph, t(tip));
            button.on_click(move |_| action());
            button
        };
        bar.add_separator();
        toggle("bold", "Bold (Ctrl+B)", RichProp::Bold, 1);
        toggle("italic", "Italic (Ctrl+I)", RichProp::Italic, 1);
        toggle("underline", "Underline (Ctrl+U)", RichProp::Underline, 1);
        let mut groups = Vec::new();
        groups.push(Group {
            separator: bar.add_separator(),
            buttons: vec![
                toggle("strikethrough", "Strikethrough", RichProp::Strike, 1),
                tool("palette", "Text color", || crate::dialogs::color(RichProp::Color)),
                tool("highlight", "Background color", || crate::dialogs::color(RichProp::Background)),
            ],
        });
        groups.push(Group {
            separator: bar.add_separator(),
            buttons: vec![
                toggle("align-left", "Align left", RichProp::Align, 0),
                toggle("align-center", "Center", RichProp::Align, 1),
                toggle("align-right", "Align right", RichProp::Align, 2),
                toggle("align-justified", "Justify", RichProp::Align, 3),
            ],
        });
        groups.push(Group {
            separator: bar.add_separator(),
            buttons: vec![
                toggle("list", "Bulleted list", RichProp::List, 1),
                toggle("list-numbers", "Numbered list", RichProp::List, 2),
            ],
        });
        groups.push(Group {
            separator: bar.add_separator(),
            buttons: vec![
                tool("link", "Insert link (Ctrl+K)", crate::dialogs::link),
                tool("photo", "Insert image", crate::dialogs::picture),
                tool("table", "Insert table", crate::dialogs::table),
            ],
        });

        Self {
            bar,
            editor,
            font,
            size,
            fonts: RefCell::new(FONTS.iter().map(|f| f.to_string()).collect()),
            sizes: RefCell::new(Vec::new()),
            shown_font: RefCell::default(),
            shown_size: Cell::new(0),
            toggles,
            shown_groups: Cell::new(groups.len()),
            groups,
        }
    }

    /// Text files have no formatting.
    pub fn show(&self, on: bool) {
        self.bar.set_visible(on);
    }

    /// Shows as many groups as fit.
    pub fn fit(&self, width: u32) {
        let mut used = FIRST;
        let fitting = self.groups.iter().take_while(|group| {
            used += SEPARATOR + group.buttons.len() as u32 * BUTTON;
            used <= width
        });
        let count = fitting.count();
        if self.shown_groups.replace(count) == count {
            return;
        }
        for (n, group) in self.groups.iter().enumerate() {
            group.separator.set_visible(n < count);
            for button in &group.buttons {
                button.set_visible(n < count);
            }
        }
    }

    pub fn refresh(&self) {
        for toggle in &self.toggles {
            let on = self.editor.prop(toggle.prop) == toggle.value;
            if toggle.on.replace(on) != on {
                // Quiet, so that the text stays the first thing to see.
                let tc = anyui::theme::colors();
                toggle.button.set_color(if on { tc.control_hover } else { 0 });
                let color = if on { tc.accent } else { tc.text };
                toggle.button.set_system_icon(toggle.glyph, IconType::Outline, color, 19);
            }
        }
        let font = self.editor.font_name();
        if *self.shown_font.borrow() != font {
            // A font of the file that is not installed is named all the same.
            let mut names: Vec<String> = FONTS.iter().map(|f| f.to_string()).collect();
            let at = names.iter().position(|n| n.eq_ignore_ascii_case(&font)).unwrap_or_else(|| {
                names.push(font.replace('|', " "));
                names.len() - 1
            });
            self.font.set_items(&names.join("|"));
            self.font.set_selected_index(at as u32);
            self.fonts.replace(names);
            self.shown_font.replace(font);
        }
        let size = self.editor.prop(RichProp::HalfPoints);
        if self.shown_size.replace(size) != size {
            let mut sizes: Vec<i32> = SIZES.iter().map(|s| s * 2).collect();
            let at = sizes.binary_search(&size).unwrap_or_else(|at| {
                sizes.insert(at, size);
                at
            });
            let name = |s: &i32| if s % 2 == 0 { (s / 2).to_string() } else { alloc::format!("{}.5", s / 2) };
            self.size.set_items(&sizes.iter().map(name).collect::<Vec<_>>().join("|"));
            self.size.set_selected_index(at as u32);
            self.sizes.replace(sizes);
        }
    }
}
