// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Compares two text files side by side and merges their differences.
//! This file builds the window; the work is done in the modules.
#![no_std]
#![no_main]

use anyos_std::{String, Vec, i18n};
use anyui::Widget;
use libanyui_client as anyui;

use crate::arguments::parse_args;
use crate::compare::{build_diff_lines, compute_edit_script, count_stats, extract_hunks};
use crate::files::load_lines;
use crate::grid::{make_title, populate_grid, update_labels};
use crate::keys::handle_key;
use crate::output::save_output;
use crate::state::{APP, AppState, app};
use crate::syntax::detect_language;
use crate::theme::THEME_DARK;

mod arguments;
mod bars;
mod changed_text;
mod compare;
mod edit;
mod files;
mod filter;
mod grid;
mod keys;
mod merge;
mod output;
mod panels;
mod search;
mod state;
mod syntax;
mod table;
mod theme;
mod view;
mod whitespace;

anyos_std::entry!(main);

fn main() {
    if !anyui::init() {
        anyos_std::println!("diff: failed to load libanyui.so");
        return;
    }
    i18n::init();

    // Parse command line arguments
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf).trim();
    let cli = parse_args(raw);
    let left_path = cli.left_path;
    let right_path = cli.right_path;

    // Detect syntax languages
    let left_lang = detect_language(&left_path);
    let right_lang = detect_language(&right_path);

    // Load files
    let left_lines = if !left_path.is_empty() {
        load_lines(&left_path)
    } else {
        Vec::new()
    };
    let right_lines = if !right_path.is_empty() {
        load_lines(&right_path)
    } else {
        Vec::new()
    };

    // Create window with labels if provided
    let title = if !cli.left_label.is_empty() || !cli.right_label.is_empty() {
        let ll = if cli.left_label.is_empty() {
            left_path.rsplit('/').next().unwrap_or(i18n::t("(none)"))
        } else {
            &cli.left_label
        };
        let rl = if cli.right_label.is_empty() {
            right_path.rsplit('/').next().unwrap_or(i18n::t("(none)"))
        } else {
            &cli.right_label
        };
        anyos_std::format!("{} vs {} - {}", ll, rl, i18n::t("Diff"))
    } else {
        make_title(&left_path, &right_path)
    };
    let win = anyui::Window::new(&title, -1, -1, 800, 500);
    win.set_min_size(500, 320);

    let stats_label = bars::toolbar(&win);
    bars::menu(&win);
    let status_bar = anyui::bars::status_bar(&win);
    let hunk_label = anyui::bars::status_text(&status_bar, anyui::DOCK_RIGHT, 180, anyui::TEXT_ALIGN_RIGHT);
    let status_label = anyui::bars::status_text(&status_bar, anyui::DOCK_FILL, 500, anyui::TEXT_ALIGN_LEFT);

    let (left_info_label, right_info_label) = bars::file_info(&win);
    let (edit_panel, edit_left_field, edit_right_field) = panels::edit(&win);
    let (search_panel, search_field) = panels::search(&win);
    let (goto_panel, goto_field) = panels::go_to_line(&win);
    // The table fills the space left by all docked panels.
    let grid = table::create(&win, &cli.left_label, &cli.right_label);

    let ops = compute_edit_script(&left_lines, &right_lines);
    let diff_lines = build_diff_lines(&ops, &left_lines, &right_lines);
    let hunks = extract_hunks(&diff_lines);
    let (num_added, num_deleted, num_changed) = count_stats(&diff_lines);

    unsafe {
        APP = Some(AppState {
            win,
            grid,
            stats_label,
            status_label,
            hunk_label,
            left_lines,
            right_lines,
            left_path,
            right_path,
            diff_lines,
            hunks,
            current_hunk: 0,
            num_added,
            num_deleted,
            num_changed,
            left_modified: false,
            right_modified: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            ignore_whitespace: false,
            ignore_blank_lines: false,
            ignore_comments: false,
            text_filter: String::new(),
            edit_panel,
            edit_left_field,
            edit_right_field,
            editing_row: None,
            search_panel,
            search_field,
            search_active: false,
            search_matches: Vec::new(),
            search_current: 0,
            goto_panel,
            goto_field,
            goto_active: false,
            fullscreen: false,
            pre_fullscreen_size: (800, 500),
            pre_fullscreen_pos: (0, 0),
            theme: THEME_DARK,
            left_lang,
            right_lang,
            left_label: cli.left_label,
            right_label: cli.right_label,
            output_path: cli.output_path,
            auto_compare: cli.auto_compare,
            left_info_label,
            right_info_label,
            tab_width: 4,
            font_size: 13,
            show_whitespace: false,
        });
    }

    // Populate grid and labels
    let s = app();
    populate_grid(s);
    update_labels(s);

    table::bind_rows();
    win.on_close(|_| {
        save_output();
        anyui::quit();
    });

    // Keyboard shortcuts (fires for unhandled keys bubbling to window)
    win.on_key_down(|ke| {
        handle_key(ke);
    });

    // Auto-compare: if --auto-compare flag was set and output path provided,
    // save output immediately and quit
    if cli.auto_compare {
        save_output();
    }

    anyui::run();
}
