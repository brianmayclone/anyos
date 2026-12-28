//! Opens files and changes how the comparison is shown.

use anyos_std::{String, i18n};
use libanyui_client as anyui;

use crate::compare::{build_diff_lines, compute_edit_script, count_stats, extract_hunks};
use crate::files::{load_lines, save_file};
use crate::filter::lines_for_compare;
use crate::grid::{populate_grid, update_labels, update_title};
use crate::state::app;
use crate::theme::{THEME_DARK, THEME_HIGH_CONTRAST, THEME_LIGHT};

pub(crate) fn recompute() {
    let s = app();
    let left_cmp = lines_for_compare(
        &s.left_lines,
        s.ignore_whitespace,
        s.ignore_blank_lines,
        s.ignore_comments,
        s.left_lang,
        &s.text_filter,
    );
    let right_cmp = lines_for_compare(
        &s.right_lines,
        s.ignore_whitespace,
        s.ignore_blank_lines,
        s.ignore_comments,
        s.right_lang,
        &s.text_filter,
    );
    let ops = compute_edit_script(&left_cmp, &right_cmp);
    s.diff_lines = build_diff_lines(&ops, &left_cmp, &right_cmp);
    s.hunks = extract_hunks(&s.diff_lines);
    let (a, d, c) = count_stats(&s.diff_lines);
    s.num_added = a;
    s.num_deleted = d;
    s.num_changed = c;
    s.current_hunk = 0;
    populate_grid(s);
    update_labels(s);
}

pub(crate) fn open_left() {
    if let Some(path) = anyui::FileDialog::open_file() {
        let s = app();
        s.left_lines = load_lines(&path);
        s.left_path = path;
        s.left_modified = false;
        recompute();
        update_title();
    }
}

pub(crate) fn open_right() {
    if let Some(path) = anyui::FileDialog::open_file() {
        let s = app();
        s.right_lines = load_lines(&path);
        s.right_path = path;
        s.right_modified = false;
        recompute();
        update_title();
    }
}

pub(crate) fn save_as_left() {
    let s = app();
    let default = if s.left_path.is_empty() {
        anyos_std::i18n::t("untitled.txt")
    } else {
        s.left_path.rsplit('/').next().unwrap_or(anyos_std::i18n::t("untitled.txt"))
    };
    if let Some(path) = anyui::FileDialog::save_file(default) {
        if save_file(&path, &s.left_lines) {
            s.left_path = path;
            s.left_modified = false;
            update_labels(s);
            update_title();
        }
    }
}

pub(crate) fn save_as_right() {
    let s = app();
    let default = if s.right_path.is_empty() {
        anyos_std::i18n::t("untitled.txt")
    } else {
        s.right_path.rsplit('/').next().unwrap_or(anyos_std::i18n::t("untitled.txt"))
    };
    if let Some(path) = anyui::FileDialog::save_file(default) {
        if save_file(&path, &s.right_lines) {
            s.right_path = path;
            s.right_modified = false;
            update_labels(s);
            update_title();
        }
    }
}

pub(crate) fn refresh() {
    let s = app();
    if !s.left_path.is_empty() {
        s.left_lines = load_lines(&s.left_path);
        s.left_modified = false;
    }
    if !s.right_path.is_empty() {
        s.right_lines = load_lines(&s.right_path);
        s.right_modified = false;
    }
    s.undo_stack.clear();
    s.redo_stack.clear();
    recompute();
}

pub(crate) fn cycle_theme() {
    let s = app();
    // Detect current theme by checking one field
    if s.theme.bg_added == THEME_DARK.bg_added {
        s.theme = THEME_LIGHT;
        s.status_label.set_text(i18n::t("Theme: Light"));
    } else if s.theme.bg_added == THEME_LIGHT.bg_added {
        s.theme = THEME_HIGH_CONTRAST;
        s.status_label.set_text(i18n::t("Theme: High Contrast"));
    } else {
        s.theme = THEME_DARK;
        s.status_label.set_text(i18n::t("Theme: Dark"));
    }
    populate_grid(s);
}

pub(crate) fn cycle_tab_width() {
    let s = app();
    s.tab_width = match s.tab_width {
        2 => 4,
        4 => 8,
        _ => 2,
    };
    let msg = i18n::tf("Tab Width: {}", &[&s.tab_width]);
    s.status_label.set_text(&msg);
    populate_grid(s);
}

pub(crate) fn increase_font_size() {
    let s = app();
    if s.font_size < 20 {
        s.font_size += 1;
        s.grid.set_font_size(s.font_size);
        s.grid.set_row_height(s.font_size + 7);
        let msg = i18n::tf("Font Size: {}", &[&s.font_size]);
        s.status_label.set_text(&msg);
    }
}

pub(crate) fn decrease_font_size() {
    let s = app();
    if s.font_size > 9 {
        s.font_size -= 1;
        s.grid.set_font_size(s.font_size);
        s.grid.set_row_height(s.font_size + 7);
        let msg = i18n::tf("Font Size: {}", &[&s.font_size]);
        s.status_label.set_text(&msg);
    }
}

pub(crate) fn toggle_whitespace() {
    let s = app();
    s.show_whitespace = !s.show_whitespace;
    let state = i18n::t(if s.show_whitespace { "ON" } else { "OFF" });
    let msg = i18n::tf("Show Whitespace: {}", &[&state]);
    s.status_label.set_text(&msg);
    populate_grid(s);
}

pub(crate) fn navigate_to_hunk(hunk_idx: usize) {
    let s = app();
    if hunk_idx < s.hunks.len() {
        s.current_hunk = hunk_idx;
        let row = s.hunks[hunk_idx].start;
        s.grid.set_selected_row(row as u32);
        populate_grid(s);
        update_labels(s);
    }
}

pub(crate) fn navigate_next() {
    let s = app();
    if !s.hunks.is_empty() && s.current_hunk + 1 < s.hunks.len() {
        let next = s.current_hunk + 1;
        navigate_to_hunk(next);
    }
}

pub(crate) fn navigate_prev() {
    let s = app();
    if !s.hunks.is_empty() && s.current_hunk > 0 {
        let prev = s.current_hunk - 1;
        navigate_to_hunk(prev);
    }
}

pub(crate) fn toggle_fullscreen() {
    let s = app();
    if s.fullscreen {
        // Restore
        s.win
            .set_position(s.pre_fullscreen_pos.0, s.pre_fullscreen_pos.1);
        s.win
            .set_size(s.pre_fullscreen_size.0, s.pre_fullscreen_size.1);
        s.fullscreen = false;
    } else {
        // Save current size/pos and maximize
        s.pre_fullscreen_size = s.win.get_size();
        s.pre_fullscreen_pos = s.win.get_position();
        let (sw, sh) = anyui::screen_size();
        s.win.set_position(0, 0);
        s.win.set_size(sw, sh);
        s.fullscreen = true;
    }
}

pub(crate) fn copy_selected_line() {
    let s = app();
    let row = s.grid.selected_row();
    if row == u32::MAX {
        return;
    }
    let row = row as usize;
    if row >= s.diff_lines.len() {
        return;
    }
    let dl = &s.diff_lines[row];

    let mut text = String::new();
    if let Some(li) = dl.left_idx {
        text.push_str(&s.left_lines[li]);
    }
    if let Some(ri) = dl.right_idx {
        if !text.is_empty() {
            text.push('\t');
        }
        text.push_str(&s.right_lines[ri]);
    }
    anyui::clipboard_set(&text);
    s.status_label.set_text(i18n::t("Copied to clipboard"));
}
