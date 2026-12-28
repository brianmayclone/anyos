// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]

//! Set up the Markdown Viewer window and connect its controls to document
//! commands. The application state holds the shared widgets and open tabs.

mod document;
mod markdown;
mod render;

use document::{
    clipboard_copy, clipboard_cut, clipboard_paste, close_tab, open_file, save_file, save_file_as,
    select_all, switch_tab, toggle_source, OpenFile,
};
use anyos_std::i18n;
use anyos_std::Vec;
use anyui::Widget;
use libanyui_client as anyui;

anyos_std::entry!(main);

const FONT_MONO: u32 = 4;

fn colors() -> &'static anyui::theme::ThemeColors {
    anyui::theme::colors()
}

struct AppState {
    win: anyui::Window,
    tab_bar: anyui::TabBar,
    scroll: anyui::ScrollView,
    status_label: anyui::Label,
    path_label: anyui::Label,
    files: Vec<OpenFile>,
    active: usize,
}

anyos_std::global_app_state!(AppState);

// ── Main ─────────────────────────────────────────────────────────────────────

fn main() {
    if !anyui::init() {
        anyos_std::println!("mdview: failed to load libanyui.so");
        return;
    }
    i18n::init();

    // Parse command line argument
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let arg_path = anyos_std::process::args(&mut args_buf).trim();

    // Create window
    let win = anyui::Window::new(i18n::t("Markdown Viewer"), -1, -1, 900, 600);
    win.set_min_size(420, 280);

    // ── Toolbar ──
    let toolbar = anyui::bars::toolbar(&win);
    let command = |icon: &str, title: &str| toolbar.add_tool(icon, i18n::t(title));
    let btn_open = command("folder-open", "Open");
    let btn_source = command("code", "Source");
    let btn_save = command("device-floppy", "Save");
    let btn_save_as = command("file-export", "Save As");

    toolbar.add_separator();

    let path_label = toolbar.add_label(i18n::t("No file open"));
    path_label.set_text_color(colors().text_secondary);

    // ── TabBar ──
    let tab_bar = anyui::TabBar::new("");
    tab_bar.set_dock(anyui::DOCK_TOP);
    tab_bar.set_size(900, 28);
    tab_bar.set_color(colors().tab_inactive_bg);
    tab_bar.set_visible(false);
    win.add(&tab_bar);

    // ── Status bar ──
    let status_bar = anyui::bars::status_bar(&win);
    let status_label = anyui::bars::status_text(&status_bar, anyui::DOCK_FILL, 600, anyui::TEXT_ALIGN_LEFT);
    status_label.set_text(i18n::t("Ready"));

    // ── Scroll view (DOCK_FILL) ──
    let scroll = anyui::ScrollView::new();
    scroll.set_dock(anyui::DOCK_FILL);
    scroll.set_color(colors().window_bg);
    win.add(&scroll);

    // ── Initialize global state ──
    unsafe {
        APP = Some(AppState {
            win,
            tab_bar,
            scroll,
            status_label,
            path_label,
            files: Vec::new(),
            active: 0,
        });
    }

    // ── Menu bar ──
    let mut mb = anyui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(1, i18n::t("Open..."), 0)
        .item(2, i18n::t("Close Tab"), 0)
        .separator()
        .item(3, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("View"))
        .item(10, i18n::t("Toggle Source"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = anyui::MenuBar::set(app().win.id(), menu_data);
    menu.on_item(|e| match e.item_id {
        1 => {
            if let Some(path) = anyui::FileDialog::open_file() {
                open_file(&path);
            }
        }
        2 => {
            let idx = app().active;
            close_tab(idx);
        }
        3 => {
            anyui::quit();
        }
        10 => {
            toggle_source();
        }
        _ => {}
    });

    // ── Wire events ──
    btn_open.on_click(|_| {
        if let Some(path) = anyui::FileDialog::open_file() {
            open_file(&path);
        }
    });

    btn_source.on_click(|_| {
        toggle_source();
    });

    btn_save.on_click(|_| {
        save_file();
    });

    btn_save_as.on_click(|_| {
        save_file_as();
    });

    app().tab_bar.on_active_changed(|e| {
        switch_tab(e.index as usize);
    });

    app().tab_bar.on_tab_close(|e| {
        close_tab(e.index as usize);
    });

    app().win.on_close(|_| {
        anyui::quit();
    });

    // ── Keyboard shortcuts ──
    // Note: Ctrl+C/V/X/A are handled by TextEditor when it has focus in source mode.
    // The window on_key_down only receives keys NOT consumed by the focused control,
    // so these fire in rendered view mode or when the editor doesn't consume them.
    app().win.on_key_down(|ke| {
        if ke.ctrl() && ke.shift() {
            match ke.char_code {
                0x53 | 0x73 => save_file_as(), // Ctrl+Shift+S
                _ => {}
            }
        } else if ke.ctrl() {
            match ke.char_code {
                0x63 => clipboard_copy(),  // Ctrl+C (rendered view)
                0x78 => clipboard_cut(),   // Ctrl+X (rendered view)
                0x76 => clipboard_paste(), // Ctrl+V (rendered view)
                0x61 => select_all(),      // Ctrl+A (rendered view)
                0x73 => save_file(),       // Ctrl+S
                0x6F => {
                    // Ctrl+O
                    if let Some(path) = anyui::FileDialog::open_file() {
                        open_file(&path);
                    }
                }
                0x65 => toggle_source(), // Ctrl+E (toggle editor)
                0x77 => {
                    // Ctrl+W (close tab)
                    let idx = app().active;
                    close_tab(idx);
                }
                _ => {}
            }
        }
    });

    // ── Open file from command line ──
    if !arg_path.is_empty() {
        open_file(arg_path);
    }

    // ── Run event loop ──
    anyui::run();
}
