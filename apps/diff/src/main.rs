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
use crate::edit::{apply_edit, cancel_edit, save_left, save_right, start_edit};
use crate::files::load_lines;
use crate::filter::{toggle_ignore_blank_lines, toggle_ignore_comments, toggle_ignore_whitespace};
use crate::grid::{heading, make_title, populate_grid, update_labels};
use crate::keys::handle_key;
use crate::merge::{
    delete_hunk_left, delete_hunk_right, handle_separator_click, insert_hunk_to_left_above,
    insert_hunk_to_right_above, merge_hunk_to_left, merge_hunk_to_right,
    update_current_hunk_for_row,
};
use crate::output::save_output;
use crate::search::{
    close_goto_line, close_search, do_goto_line, do_search, search_next, search_prev,
};
use crate::state::{APP, AppState, app, redo, undo};
use crate::syntax::detect_language;
use crate::theme::THEME_DARK;
use crate::view::{
    cycle_tab_width, cycle_theme, decrease_font_size, increase_font_size, navigate_next,
    navigate_prev, navigate_to_hunk, open_left, open_right, refresh, save_as_left, save_as_right,
    toggle_whitespace,
};

mod arguments;
mod changed_text;
mod compare;
mod edit;
mod files;
mod filter;
mod grid;
mod keys;
mod merge;
mod output;
mod search;
mod state;
mod syntax;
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

    let tc = anyui::theme::colors();

    let toolbar = anyui::bars::toolbar(&win);
    let btn_open_left = toolbar.add_tool("folder-open", i18n::t("Open Left"));

    let btn_open_right = toolbar.add_tool("folder-open", i18n::t("Open Right"));

    let btn_refresh = toolbar.add_tool("refresh", i18n::t("Reload"));

    toolbar.add_separator();

    let btn_undo = toolbar.add_tool("arrow-back-up", i18n::t("Undo"));

    let btn_redo = toolbar.add_tool("arrow-forward-up", i18n::t("Redo"));

    toolbar.add_separator();

    let btn_prev = toolbar.add_tool("chevrons-left", i18n::t("Previous Hunk"));

    let btn_next = toolbar.add_tool("chevrons-right", i18n::t("Next Hunk"));

    toolbar.add_separator();

    let btn_merge_right = toolbar.add_tool("arrow-bar-to-right", i18n::t("Merge Right"));

    let btn_merge_left = toolbar.add_tool("arrow-bar-to-left", i18n::t("Merge Left"));

    let btn_del_left = toolbar.add_tool("trash", i18n::t("Delete Left"));

    let btn_del_right = toolbar.add_tool("trash", i18n::t("Delete Right"));

    toolbar.add_separator();

    let btn_save_left = toolbar.add_tool("device-floppy", i18n::t("Save Left"));

    let btn_save_right = toolbar.add_tool("device-floppy", i18n::t("Save Right"));

    toolbar.add_separator();

    let btn_font_up = toolbar.add_icon_button("A+");
    btn_font_up.set_size(32, 30);
    btn_font_up.set_tooltip(i18n::t("Increase Font Size"));

    let btn_font_down = toolbar.add_icon_button("A-");
    btn_font_down.set_size(32, 30);
    btn_font_down.set_tooltip(i18n::t("Decrease Font Size"));

    toolbar.add_separator();

    let stats_label = toolbar.add_label("+0  −0  ~0");

    let mut mb = anyui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(1, i18n::t("Open Left"), 0)
        .item(2, i18n::t("Open Right"), 0)
        .separator()
        .item(3, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("Navigate"))
        .item(10, i18n::t("Previous Hunk"), 0)
        .item(11, i18n::t("Next Hunk"), 0)
        .item(12, i18n::t("First Hunk"), 0)
        .item(13, i18n::t("Last Hunk"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = anyui::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| match e.item_id {
        1 => open_left(),
        2 => open_right(),
        3 => anyui::quit(),
        10 => navigate_prev(),
        11 => navigate_next(),
        12 => {
            let s = app();
            if !s.hunks.is_empty() {
                navigate_to_hunk(0);
            }
        }
        13 => {
            let s = app();
            if !s.hunks.is_empty() {
                let last = s.hunks.len() - 1;
                navigate_to_hunk(last);
            }
        }
        _ => {}
    });

    let status_bar = anyui::bars::status_bar(&win);
    let hunk_label = anyui::bars::status_text(&status_bar, anyui::DOCK_RIGHT, 180, anyui::TEXT_ALIGN_RIGHT);
    let status_label = anyui::bars::status_text(&status_bar, anyui::DOCK_FILL, 500, anyui::TEXT_ALIGN_LEFT);

    let file_info_bar = anyui::View::new();
    file_info_bar.set_dock(anyui::DOCK_BOTTOM);
    file_info_bar.set_size(800, 22);
    file_info_bar.set_color(tc.card_bg);

    let left_info_label = anyui::Label::new("");
    left_info_label.set_position(8, 3);
    left_info_label.set_size(380, 16);
    left_info_label.set_text_color(tc.text_secondary);
    left_info_label.set_font_size(11);
    file_info_bar.add(&left_info_label);

    let right_info_label = anyui::Label::new("");
    right_info_label.set_position(400, 3);
    right_info_label.set_size(380, 16);
    right_info_label.set_text_color(tc.text_secondary);
    right_info_label.set_font_size(11);
    file_info_bar.add(&right_info_label);

    win.add(&file_info_bar);

    let edit_panel = anyui::View::new();
    edit_panel.set_dock(anyui::DOCK_BOTTOM);
    edit_panel.set_size(800, 80);
    edit_panel.set_color(tc.window_bg);
    edit_panel.set_visible(false);

    let lbl_left = anyui::Label::new(i18n::t("Left:"));
    lbl_left.set_position(8, 10);
    lbl_left.set_text_color(tc.text);
    lbl_left.set_font_size(13);
    edit_panel.add(&lbl_left);

    let edit_left_field = anyui::TextField::new();
    edit_left_field.set_position(52, 6);
    edit_left_field.set_size(500, 26);
    edit_panel.add(&edit_left_field);

    let lbl_right = anyui::Label::new(i18n::t("Right:"));
    lbl_right.set_position(8, 42);
    lbl_right.set_text_color(tc.text);
    lbl_right.set_font_size(13);
    edit_panel.add(&lbl_right);

    let edit_right_field = anyui::TextField::new();
    edit_right_field.set_position(52, 38);
    edit_right_field.set_size(500, 26);
    edit_panel.add(&edit_right_field);

    let btn_apply = anyui::Button::new(i18n::t("Apply"));
    btn_apply.set_position(570, 8);
    btn_apply.set_size(96, 26);
    edit_panel.add(&btn_apply);

    let btn_cancel = anyui::Button::new(i18n::t("Cancel"));
    btn_cancel.set_position(570, 38);
    btn_cancel.set_size(96, 26);
    edit_panel.add(&btn_cancel);

    win.add(&edit_panel);

    let search_panel = anyui::View::new();
    search_panel.set_dock(anyui::DOCK_BOTTOM);
    search_panel.set_size(800, 32);
    search_panel.set_color(tc.card_bg);
    search_panel.set_visible(false);

    let search_lbl = anyui::Label::new(i18n::t("Find:"));
    search_lbl.set_position(8, 7);
    search_lbl.set_text_color(tc.text);
    search_lbl.set_font_size(13);
    search_panel.add(&search_lbl);

    let search_field = anyui::TextField::new();
    search_field.set_position(50, 3);
    search_field.set_size(300, 26);
    search_panel.add(&search_field);

    let btn_search_prev = anyui::IconButton::new("");
    btn_search_prev.set_system_icon("chevron-up", anyui::IconType::Outline, tc.text, 16);
    btn_search_prev.set_tooltip(i18n::t("Previous match"));
    btn_search_prev.set_position(360, 3);
    btn_search_prev.set_size(28, 26);
    search_panel.add(&btn_search_prev);

    let btn_search_next = anyui::IconButton::new("");
    btn_search_next.set_system_icon("chevron-down", anyui::IconType::Outline, tc.text, 16);
    btn_search_next.set_tooltip(i18n::t("Next match"));
    btn_search_next.set_position(392, 3);
    btn_search_next.set_size(28, 26);
    search_panel.add(&btn_search_next);

    let btn_search_close = anyui::IconButton::new("");
    btn_search_close.set_system_icon("x", anyui::IconType::Outline, tc.text, 16);
    btn_search_close.set_tooltip(i18n::t("Close"));
    btn_search_close.set_position(430, 3);
    btn_search_close.set_size(28, 26);
    search_panel.add(&btn_search_close);

    win.add(&search_panel);

    let goto_panel = anyui::View::new();
    goto_panel.set_dock(anyui::DOCK_BOTTOM);
    goto_panel.set_size(800, 32);
    goto_panel.set_color(tc.card_bg);
    goto_panel.set_visible(false);

    let goto_lbl = anyui::Label::new(i18n::t("Line:"));
    goto_lbl.set_position(8, 7);
    goto_lbl.set_text_color(tc.text);
    goto_lbl.set_font_size(13);
    goto_panel.add(&goto_lbl);

    let goto_field = anyui::TextField::new();
    goto_field.set_position(50, 3);
    goto_field.set_size(120, 26);
    goto_panel.add(&goto_field);

    let btn_goto_go = anyui::Button::new(i18n::t("Go"));
    btn_goto_go.set_position(180, 3);
    btn_goto_go.set_size(76, 26);
    goto_panel.add(&btn_goto_go);

    let btn_goto_close = anyui::IconButton::new("");
    btn_goto_close.set_system_icon("x", anyui::IconType::Outline, tc.text, 16);
    btn_goto_close.set_tooltip(i18n::t("Close"));
    btn_goto_close.set_position(262, 3);
    btn_goto_close.set_size(28, 26);
    goto_panel.add(&btn_goto_close);

    win.add(&goto_panel);

    let grid = anyui::DataGrid::new(780, 430);
    grid.set_empty_text(i18n::t("Open two files to compare them."));
    grid.set_dock(anyui::DOCK_FILL);
    grid.set_row_height(20);
    grid.set_header_height(24);
    grid.set_columns(&[
        anyui::ColumnDef::new("#")
            .width(50)
            .align(anyui::ALIGN_RIGHT),
        anyui::ColumnDef::new(heading(&cli.left_label, i18n::t("Left"))).width(330),
        anyui::ColumnDef::new(" ")
            .width(50)
            .align(anyui::ALIGN_CENTER),
        anyui::ColumnDef::new("#")
            .width(50)
            .align(anyui::ALIGN_RIGHT),
        anyui::ColumnDef::new(heading(&cli.right_label, i18n::t("Right"))).width(330),
    ]);
    let ctx_menu = anyui::ContextMenu::new(&i18n::t_items(
        "Save As Left|Save As Right|-|Ignore Whitespace|Ignore Blank Lines|Ignore Comments|-|Insert > Above|< Insert Above|-|Cycle Theme|Tab Width 2/4/8|Show Whitespace",
    ));
    grid.set_context_menu(&ctx_menu);

    win.add(&grid);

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

    btn_open_left.on_click(|_| {
        open_left();
    });
    btn_open_right.on_click(|_| {
        open_right();
    });
    btn_refresh.on_click(|_| {
        refresh();
    });
    btn_undo.on_click(|_| {
        undo();
    });
    btn_redo.on_click(|_| {
        redo();
    });
    btn_prev.on_click(|_| {
        navigate_prev();
    });
    btn_next.on_click(|_| {
        navigate_next();
    });
    btn_merge_right.on_click(|_| {
        merge_hunk_to_right();
    });
    btn_merge_left.on_click(|_| {
        merge_hunk_to_left();
    });
    btn_del_left.on_click(|_| {
        delete_hunk_left();
    });
    btn_del_right.on_click(|_| {
        delete_hunk_right();
    });
    btn_save_left.on_click(|_| {
        save_left();
    });
    btn_save_right.on_click(|_| {
        save_right();
    });
    btn_apply.on_click(|_| {
        apply_edit();
    });
    btn_cancel.on_click(|_| {
        cancel_edit();
    });
    btn_font_up.on_click(|_| {
        increase_font_size();
    });
    btn_font_down.on_click(|_| {
        decrease_font_size();
    });

    // Context menu
    ctx_menu.on_item_click(|e| match e.index {
        0 => save_as_left(),
        1 => save_as_right(),
        3 => toggle_ignore_whitespace(),
        4 => toggle_ignore_blank_lines(),
        5 => toggle_ignore_comments(),
        7 => insert_hunk_to_right_above(),
        8 => insert_hunk_to_left_above(),
        10 => cycle_theme(),
        11 => cycle_tab_width(),
        12 => toggle_whitespace(),
        _ => {}
    });

    // Track current hunk on row selection; handle separator column click for merge
    app().grid.on_selection_changed(|e| {
        if e.index != u32::MAX {
            let row = e.index as usize;
            let click_col = app().grid.click_column();
            if click_col == 2 {
                // Click on separator column — trigger merge if row is in a hunk
                handle_separator_click(row);
            } else {
                update_current_hunk_for_row(row);
            }
        }
    });

    // Double-click a row to edit
    app().grid.on_submit(|e| {
        start_edit(e.index as usize);
    });

    win.on_close(|_| {
        save_output();
        anyui::quit();
    });

    // Search callbacks
    btn_search_next.on_click(|_| {
        search_next();
    });
    btn_search_prev.on_click(|_| {
        search_prev();
    });
    btn_search_close.on_click(|_| {
        close_search();
    });
    search_field.on_submit(|_| {
        do_search();
    });

    // Go to Line callbacks
    btn_goto_go.on_click(|_| {
        do_goto_line();
    });
    btn_goto_close.on_click(|_| {
        close_goto_line();
    });
    goto_field.on_submit(|_| {
        do_goto_line();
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
