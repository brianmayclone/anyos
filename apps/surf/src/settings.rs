// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Settings dialog for Surf.

use anyos_std::i18n;
use libanyui_client as ui_lib;
use ui_lib::Widget;

use crate::config;
use crate::state;

pub fn open_settings() {
    let st = state();

    let win = ui_lib::Window::new(i18n::t("Settings"), -1, -1, 460, 240);

    // ── General section ──
    let panel = ui_lib::View::new();
    panel.set_dock(ui_lib::DOCK_FILL);

    let lbl_homepage = ui_lib::Label::new(i18n::t("Homepage:"));
    lbl_homepage.set_position(16, 22);
    lbl_homepage.set_size(90, 22);
    panel.add(&lbl_homepage);

    let homepage_field = ui_lib::TextField::new();
    homepage_field.set_position(110, 16);
    homepage_field.set_size(334, 28);
    homepage_field.set_placeholder("https://www.example.com");
    homepage_field.set_text(&st.config.homepage);
    panel.add(&homepage_field);

    let lbl_hint = ui_lib::Label::new(i18n::t("Shown in the address bar when it is empty."));
    lbl_hint.set_position(110, 50);
    lbl_hint.set_size(330, 18);
    lbl_hint.set_font_size(11);
    panel.add(&lbl_hint);

    // ── Content section ──
    let lbl_section = ui_lib::Label::new(i18n::t("Content"));
    lbl_section.set_position(16, 86);
    lbl_section.set_size(425, 22);
    panel.add(&lbl_section);

    let chk_js = ui_lib::Checkbox::new(i18n::t("Enable JavaScript"));
    chk_js.set_position(16, 111);
    chk_js.set_size(425, 22);
    chk_js.set_state(if st.config.js_enabled { 1 } else { 0 });
    panel.add(&chk_js);

    let lbl_js_hint = ui_lib::Label::new(i18n::t("Changes take effect on the next page load."));
    lbl_js_hint.set_position(42, 140);
    lbl_js_hint.set_size(405, 18);
    lbl_js_hint.set_font_size(11);
    panel.add(&lbl_js_hint);

    // ── Buttons ──
    let btn_bar = ui_lib::View::new();
    btn_bar.set_dock(ui_lib::DOCK_BOTTOM);
    btn_bar.set_size(0, 44);
    win.add(&btn_bar);
    win.add(&panel);

    let btn_save = ui_lib::Button::new(i18n::t("Save"));
    btn_save.set_position(364, 8);
    btn_save.set_size(80, 28);
    btn_bar.add(&btn_save);

    let btn_cancel = ui_lib::Button::new(i18n::t("Cancel"));
    btn_cancel.set_position(276, 8);
    btn_cancel.set_size(80, 28);
    btn_bar.add(&btn_cancel);

    let win_id = win.id();

    btn_save.on_click(move |_| {
        let st = state();
        let new_homepage = config::get_field_text(&homepage_field);
        st.config.homepage = new_homepage.clone();
        st.config.js_enabled = chk_js.get_state() != 0;
        config::save(&st.config, &st.bookmarks);

        // Update URL bar placeholder.
        if new_homepage.is_empty() {
            st.url_field.set_placeholder(i18n::t("Enter URL..."));
        } else {
            st.url_field.set_placeholder(&new_homepage);
        }

        ui_lib::Window::from_id(win_id).destroy();
    });

    btn_cancel.on_click(move |_| {
        ui_lib::Window::from_id(win_id).destroy();
    });

    win.on_close(|_| {});
}
