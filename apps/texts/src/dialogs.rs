// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Small windows for colours, links, pictures, tables and spacing.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as anyui;
use anyui::{FilePanel, MessageBox, MessageBoxType, RichProp, Widget, Window};

use crate::app;
use crate::commands::done;

const MARGIN: i32 = 20;

/// A window with "Cancel" and `action` at the bottom. `accept` tells whether
/// it can be closed. Return and Escape do the same as the buttons.
fn dialog(title: &str, width: u32, height: u32, action: &str, fill: impl FnOnce(&Window) -> (Vec<anyui::TextField>, Rc<dyn Fn() -> bool>)) {
    let tc = anyui::theme::colors();
    let flags = anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_NO_MINIMIZE | anyui::WIN_FLAG_NO_MAXIMIZE;
    let win = Window::new_with_flags(title, -1, -1, width, height, flags);
    win.set_color(tc.window_bg);
    win.set_modal(&app().win);
    let (fields, accept) = fill(&win);
    let close = move || {
        win.destroy();
        done();
    };
    let finish = move || {
        if accept() {
            close();
        }
    };
    let wide = |text: &str| (anyui::measure_text(text, 0, 13).0 + 32).max(90);
    let ok = anyui::Button::new(action);
    ok.set_size(wide(action), 30);
    ok.set_position(width as i32 - MARGIN - wide(action) as i32, height as i32 - 50);
    ok.set_color(tc.accent);
    let cancel = anyui::Button::new(t("Cancel"));
    cancel.set_size(wide(t("Cancel")), 30);
    cancel.set_position(width as i32 - MARGIN - 10 - (wide(action) + wide(t("Cancel"))) as i32, height as i32 - 50);
    cancel.on_click(move |_| close());
    win.add(&cancel);
    win.add(&ok);
    let run = finish.clone();
    ok.on_click(move |_| run());
    // A field keeps Return for itself and says so.
    for field in &fields {
        let run = finish.clone();
        field.on_submit(move |_| run());
    }
    win.on_key_down(move |key| match key.keycode {
        anyui::KEY_ESCAPE => close(),
        anyui::KEY_ENTER => finish(),
        _ => {}
    });
}

fn caption(win: &Window, text: &str, y: i32, width: u32) {
    let label = anyui::Label::new(text);
    label.set_position(MARGIN, y);
    label.set_size(width, 20);
    label.set_text_color(anyui::theme::colors().text_secondary);
    win.add(&label);
}

/// A field for a number with its name in front of it.
fn number(win: &Window, name: &str, y: i32, value: &str) -> anyui::TextField {
    caption(win, name, y + 5, 210);
    let field = anyui::TextField::new();
    field.set_position(236, y);
    field.set_size(84, 28);
    field.set_text(value);
    win.add(&field);
    field
}

fn text(field: &anyui::TextField) -> String {
    let mut buffer = [0u8; 2048];
    let length = field.get_text(&mut buffer) as usize;
    String::from_utf8_lossy(&buffer[..length.min(buffer.len())]).trim().into()
}

/// Colours for letters: greys, then strong and dark ones in the same order.
const LETTERS: [u32; 24] = [
    0x000000, 0x404040, 0x6B6B6B, 0x969696, 0xC4C4C4, 0xFFFFFF, 0xD92D20, 0xE8710A, 0xB58900, 0x2E8B3D, 0x1866DE, 0x7A3FC0,
    0x8F1D14, 0x9A4A06, 0x7A5C00, 0x1D5C28, 0x0F4496, 0x512A80, 0xC2185B, 0x00838F, 0x5D4037, 0x37474F, 0x558B2F, 0x3949AB,
];
/// Light colours that text can be read on.
const GROUNDS: [u32; 12] = [
    0xFFF27A, 0xFFD699, 0xFFC2BD, 0xF7C1DC, 0xDCCBF5, 0xBFD9FF, 0xB5EAEA, 0xC3EBC0, 0xE3EFA8, 0xEADCCB, 0xE4E7EB, 0xFFFFFF,
];
const COLUMNS: usize = 6;

/// A window with colours to choose from. A click applies one.
pub fn color(prop: RichProp) {
    let editor = app().editor;
    let tc = anyui::theme::colors();
    let ground = matches!(prop, RichProp::Background);
    let colors: &[u32] = if ground { &GROUNDS } else { &LETTERS };
    let height = colors.len().div_ceil(COLUMNS) as i32 * 38 + 18;
    let flags = anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_NO_MINIMIZE | anyui::WIN_FLAG_NO_MAXIMIZE;
    let title = if ground { t("Background color") } else { t("Text color") };
    let width = 2 * MARGIN as u32 + COLUMNS as u32 * 44 - 8;
    let win = Window::new_with_flags(title, -1, -1, width, height as u32 + 88, flags);
    win.set_color(tc.window_bg);
    win.set_modal(&app().win);
    let choose = move |color: u32| {
        win.destroy();
        editor.set_prop(prop, color);
        done();
    };
    let now = editor.prop(prop) as u32;
    for (n, color) in colors.iter().enumerate() {
        let color = 0xFF00_0000 | color;
        let (x, y) = (MARGIN + (n % COLUMNS) as i32 * 44, 18 + (n / COLUMNS) as i32 * 38);
        // The ring shows the colour of the text, and light colours on white.
        let ring = anyui::View::new();
        ring.set_position(x - 2, y - 2);
        ring.set_size(40, 32);
        ring.set_color(if color == now { tc.accent } else { tc.separator });
        win.add(&ring);
        let swatch = anyui::Canvas::new(36, 28);
        swatch.set_position(x, y);
        swatch.set_size(36, 28);
        swatch.clear(color);
        swatch.set_interactive(true);
        swatch.on_click(move |_| choose(color));
        win.add(&swatch);
    }
    let button = |text: &str, y: i32| {
        let button = anyui::Button::new(text);
        button.set_position(MARGIN, height + y);
        button.set_size(width - 2 * MARGIN as u32, 30);
        win.add(&button);
        button
    };
    button(if ground { t("No Color") } else { t("Standard Color") }, 0).on_click(move |_| choose(0));
    button(t("Other Color..."), 38).on_click(move |_| {
        win.destroy();
        exact_color(prop);
    });
    win.on_key_down(move |key| {
        if key.keycode == anyui::KEY_ESCAPE {
            win.destroy();
            done();
        }
    });
}

fn exact_color(prop: RichProp) {
    let editor = app().editor;
    let now = editor.prop(prop) as u32;
    anyui::ColorPickerDialog::show(&format!("#{:08X}", if now == 0 { 0xFF00_0000 } else { now }), move |value| {
        let Ok(color) = u32::from_str_radix(value.trim().trim_start_matches('#'), 16) else { return false };
        editor.set_prop(prop, 0xFF00_0000 | color);
        done();
        true
    });
}

pub fn link() {
    let editor = app().editor;
    dialog(t("Link"), 460, 142, t("Apply"), |win| {
        caption(win, t("Link address (URL)"), 16, 400);
        let field = anyui::TextField::new();
        field.set_position(MARGIN, 40);
        field.set_size(420, 28);
        field.set_text(&editor.link());
        field.set_placeholder("https://");
        win.add(&field);
        field.focus();
        field.select_all();
        // An empty field removes the link.
        (vec![field], Rc::new(move || {
            editor.set_link(&text(&field));
            true
        }))
    });
}

pub fn picture() {
    let panel = FilePanel {
        owner: app().win.id(),
        files: true,
        kinds: "png,jpg,jpeg,gif",
        ..Default::default()
    };
    let Some(path) = panel.run().pop() else { return done() };
    let inserted = anyos_std::fs::read_to_vec(&path).is_ok_and(|data| app().editor.insert_image(&data));
    if !inserted {
        MessageBox::show(MessageBoxType::Warning, t("Only PNG, JPEG and GIF images (up to 12 MB) can be inserted."), None);
    }
    done();
}

pub fn table() {
    let editor = app().editor;
    if editor.prop(RichProp::InTable) != 0 {
        return MessageBox::show(MessageBoxType::Info, t("A table cannot stand inside of another table."), None);
    }
    dialog(t("Insert table"), 340, 156, t("Insert"), |win| {
        let columns = number(win, t("Columns"), 18, "3");
        let rows = number(win, t("Rows"), 54, "3");
        columns.focus();
        columns.select_all();
        (vec![columns, rows], Rc::new(move || {
            let value = |field| text(field).parse::<u32>().unwrap_or(0);
            // Up to 20 columns and 200 rows.
            editor.insert_table(value(&rows), value(&columns))
        }))
    });
}

/// Line spacing as a factor, space around paragraphs in points.
pub fn spacing() {
    let editor = app().editor;
    dialog(t("Spacing"), 340, 192, t("Apply"), |win| {
        let tenths = |value: i32, one: i32| {
            let value = (value * 10 + one / 2) / one;
            if value % 10 == 0 { format!("{}", value / 10) } else { format!("{}.{}", value / 10, value % 10) }
        };
        let line = editor.prop(RichProp::Line);
        let lines = number(win, t("Line spacing"), 18, &tenths(if line == 0 { 240 } else { line }, 240));
        let before = number(win, t("Space before (pt)"), 54, &tenths(editor.prop(RichProp::Before), 20));
        let after = number(win, t("Space after (pt)"), 90, &tenths(editor.prop(RichProp::After), 20));
        lines.focus();
        lines.select_all();
        (vec![lines, before, after], Rc::new(move || {
            let value = |field, one: f32, most: f32| {
                let value = text(field).replace(',', ".").parse::<f32>().ok()?;
                (0. ..=most).contains(&value).then_some((value * one + 0.5) as u32)
            };
            let (Some(line), Some(before), Some(after)) = (value(&lines, 240., 10.), value(&before, 20., 500.), value(&after, 20., 500.)) else {
                return false;
            };
            for (prop, value) in [(RichProp::Line, line), (RichProp::Before, before), (RichProp::After, after)] {
                if editor.prop(prop) != value as i32 {
                    editor.set_prop(prop, value);
                }
            }
            true
        }))
    });
}
