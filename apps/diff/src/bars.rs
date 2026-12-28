// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Commands above the comparison and file information below it.

use anyos_std::i18n;
use anyui::Widget;
use libanyui_client as anyui;

use crate::edit::{save_left, save_right};
use crate::merge::{delete_hunk_left, delete_hunk_right, merge_hunk_to_left, merge_hunk_to_right};
use crate::state::{app, redo, undo};
use crate::view::{
    decrease_font_size, increase_font_size, navigate_next, navigate_prev, navigate_to_hunk, open_left,
    open_right, refresh,
};

pub(crate) fn toolbar(win: &anyui::Window) -> anyui::Label {
    let toolbar = anyui::bars::toolbar(win);
    toolbar
        .add_tool("folder-open", i18n::t("Open Left"))
        .on_click(|_| open_left());
    toolbar
        .add_tool("folder-open", i18n::t("Open Right"))
        .on_click(|_| open_right());
    toolbar
        .add_tool("refresh", i18n::t("Reload"))
        .on_click(|_| refresh());
    toolbar.add_separator();

    toolbar
        .add_tool("arrow-back-up", i18n::t("Undo"))
        .on_click(|_| undo());
    toolbar
        .add_tool("arrow-forward-up", i18n::t("Redo"))
        .on_click(|_| redo());
    toolbar.add_separator();

    toolbar
        .add_tool("chevrons-left", i18n::t("Previous Hunk"))
        .on_click(|_| navigate_prev());
    toolbar
        .add_tool("chevrons-right", i18n::t("Next Hunk"))
        .on_click(|_| navigate_next());
    toolbar.add_separator();

    toolbar
        .add_tool("arrow-bar-to-right", i18n::t("Merge Right"))
        .on_click(|_| merge_hunk_to_right());
    toolbar
        .add_tool("arrow-bar-to-left", i18n::t("Merge Left"))
        .on_click(|_| merge_hunk_to_left());
    toolbar
        .add_tool("trash", i18n::t("Delete Left"))
        .on_click(|_| delete_hunk_left());
    toolbar
        .add_tool("trash", i18n::t("Delete Right"))
        .on_click(|_| delete_hunk_right());
    toolbar.add_separator();

    toolbar
        .add_tool("device-floppy", i18n::t("Save Left"))
        .on_click(|_| save_left());
    toolbar
        .add_tool("device-floppy", i18n::t("Save Right"))
        .on_click(|_| save_right());
    toolbar.add_separator();

    let btn_font_up = toolbar.add_icon_button("A+");
    btn_font_up.set_size(32, 30);
    btn_font_up.set_tooltip(i18n::t("Increase Font Size"));
    btn_font_up.on_click(|_| increase_font_size());

    let btn_font_down = toolbar.add_icon_button("A-");
    btn_font_down.set_size(32, 30);
    btn_font_down.set_tooltip(i18n::t("Decrease Font Size"));
    btn_font_down.on_click(|_| decrease_font_size());

    toolbar.add_separator();

    toolbar.add_label("+0  −0  ~0")
}

pub(crate) fn menu(win: &anyui::Window) {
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
}

pub(crate) fn file_info(win: &anyui::Window) -> (anyui::Label, anyui::Label) {
    let tc = anyui::theme::colors();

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

    (left_info_label, right_info_label)
}
