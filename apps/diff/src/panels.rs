// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Bottom panels for changing a line, searching and jumping to a line.

use anyos_std::i18n;
use anyui::Widget;
use libanyui_client as anyui;

use crate::edit::{apply_edit, cancel_edit};
use crate::search::{close_goto_line, close_search, do_goto_line, do_search, search_next, search_prev};

pub(crate) fn edit(win: &anyui::Window) -> (anyui::View, anyui::TextField, anyui::TextField) {
    let tc = anyui::theme::colors();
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

    btn_apply.on_click(|_| apply_edit());
    btn_cancel.on_click(|_| cancel_edit());
    (edit_panel, edit_left_field, edit_right_field)
}

pub(crate) fn search(win: &anyui::Window) -> (anyui::View, anyui::TextField) {
    let tc = anyui::theme::colors();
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

    btn_search_next.on_click(|_| search_next());
    btn_search_prev.on_click(|_| search_prev());
    btn_search_close.on_click(|_| close_search());
    search_field.on_submit(|_| {
        do_search();
    });
    (search_panel, search_field)
}

pub(crate) fn go_to_line(win: &anyui::Window) -> (anyui::View, anyui::TextField) {
    let tc = anyui::theme::colors();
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

    btn_goto_go.on_click(|_| do_goto_line());
    btn_goto_close.on_click(|_| close_goto_line());
    goto_field.on_submit(|_| {
        do_goto_line();
    });
    (goto_panel, goto_field)
}
