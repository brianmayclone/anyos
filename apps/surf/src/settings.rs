// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Settings dialog for Surf.

use anyos_std::i18n;
use libanyui_client as ui_lib;
use ui_lib::Widget;

use crate::{address, config};
use crate::state;

pub fn open_settings() {
    let st = state();

    let win = ui_lib::Window::new(i18n::t("Settings"), -1, -1, 500, 386);

    // ── General section ──
    let panel = ui_lib::View::new();
    panel.set_dock(ui_lib::DOCK_FILL);

    let lbl_homepage = ui_lib::Label::new(i18n::t("Homepage:"));
    lbl_homepage.set_position(16, 22);
    lbl_homepage.set_size(112, 22);
    panel.add(&lbl_homepage);

    let homepage_field = ui_lib::TextField::new();
    homepage_field.set_position(134, 16);
    homepage_field.set_size(350, 28);
    homepage_field.set_placeholder("https://www.example.com");
    homepage_field.set_text(&st.config.homepage);
    panel.add(&homepage_field);

    let lbl_hint = ui_lib::Label::new(i18n::t("Shown in the address bar when it is empty."));
    lbl_hint.set_position(134, 50);
    lbl_hint.set_size(350, 18);
    lbl_hint.set_font_size(11);
    panel.add(&lbl_hint);

    // ── Search ──
    let lbl_search = ui_lib::Label::new(i18n::t("Search engine:"));
    lbl_search.set_position(16, 86);
    lbl_search.set_size(112, 22);
    panel.add(&lbl_search);

    let mut names: alloc::vec::Vec<&str> = address::ENGINES.iter().map(|e| e.1).collect();
    names.push(i18n::t("Custom Address"));
    names.push(i18n::t("Do not search"));
    let engines = ui_lib::DropDown::new(&names.join("|"));
    engines.set_position(134, 80);
    engines.set_size(350, 28);
    let selected = match st.config.search_engine.as_str() {
        address::CUSTOM => address::ENGINES.len(),
        address::OFF => address::ENGINES.len() + 1,
        name => address::ENGINES.iter().position(|e| e.0 == name).unwrap_or(0),
    };
    engines.set_selected_index(selected as u32);
    panel.add(&engines);

    let search_field = ui_lib::TextField::new();
    search_field.set_position(134, 136);
    search_field.set_size(350, 28);
    search_field.set_placeholder("https://www.example.com/search?q=%s");
    search_field.set_text(&st.config.search_url);
    search_field.set_visible(selected == address::ENGINES.len());
    panel.add(&search_field);
    let chk_suggest = ui_lib::Checkbox::new(i18n::t("Show suggestions of the search engine while typing"));
    chk_suggest.set_position(134, 139);
    chk_suggest.set_size(350, 22);
    chk_suggest.set_state(st.config.search_suggestions as u32);
    let suggests = |engine: usize| address::ENGINES.get(engine).is_some_and(|e| address::suggestions(e.0).is_some());
    chk_suggest.set_visible(suggests(selected));
    panel.add(&chk_suggest);
    engines.on_selection_changed(move |e| {
        let custom = e.index as usize == address::ENGINES.len();
        chk_suggest.set_visible(suggests(e.index as usize));
        search_field.set_visible(custom);
        if custom {
            search_field.focus();
        }
    });

    let lbl_search_hint = ui_lib::Label::new(i18n::t("Used for entries that are not an address."));
    lbl_search_hint.set_position(134, 114);
    lbl_search_hint.set_size(350, 18);
    lbl_search_hint.set_font_size(11);
    panel.add(&lbl_search_hint);

    // ── Content section ──
    let lbl_section = ui_lib::Label::new(i18n::t("Content"));
    lbl_section.set_position(16, 182);
    lbl_section.set_size(425, 22);
    panel.add(&lbl_section);

    let chk_js = ui_lib::Checkbox::new(i18n::t("Enable JavaScript"));
    chk_js.set_position(16, 207);
    chk_js.set_size(425, 22);
    chk_js.set_state(if st.config.js_enabled { 1 } else { 0 });
    panel.add(&chk_js);

    let lbl_js_hint = ui_lib::Label::new(i18n::t("Changes take effect on the next page load."));
    lbl_js_hint.set_position(42, 236);
    lbl_js_hint.set_size(405, 18);
    lbl_js_hint.set_font_size(11);
    panel.add(&lbl_js_hint);

    let btn_data = ui_lib::Button::new(i18n::t("Delete Website Data"));
    btn_data.set_position(16, 270);
    btn_data.set_size(200, 28);
    btn_data.on_click(|_| {
        ui_lib::MessageBox::confirm(
            i18n::t("Delete the data of all websites?"),
            i18n::t("You will be signed out everywhere. The start page forgets the sites you visited."),
            i18n::t("Delete"),
            || {
                crate::cookie_file::delete_all(&state().cookies);
                crate::start_page::forget_visits();
            },
        );
    });
    panel.add(&btn_data);

    // ── Buttons ──
    let btn_bar = ui_lib::View::new();
    btn_bar.set_dock(ui_lib::DOCK_BOTTOM);
    btn_bar.set_size(0, 44);
    win.add(&btn_bar);
    win.add(&panel);

    let btn_save = ui_lib::Button::new(i18n::t("Save"));
    btn_save.set_position(404, 8);
    btn_save.set_size(80, 28);
    btn_bar.add(&btn_save);

    let btn_cancel = ui_lib::Button::new(i18n::t("Cancel"));
    btn_cancel.set_position(316, 8);
    btn_cancel.set_size(80, 28);
    btn_bar.add(&btn_cancel);

    let win_id = win.id();

    btn_save.on_click(move |_| {
        let st = state();
        let new_homepage = config::get_field_text(&homepage_field);
        st.config.homepage = new_homepage.clone();
        st.config.js_enabled = chk_js.get_state() != 0;
        let engine = engines.selected_index() as usize;
        st.config.search_engine = alloc::string::String::from(match engine.checked_sub(address::ENGINES.len()) {
            None => address::ENGINES[engine].0,
            Some(0) => address::CUSTOM,
            Some(_) => address::OFF,
        });
        st.config.search_suggestions = chk_suggest.get_state() != 0;
        st.config.search_url = config::get_field_text(&search_field);
        config::save(&st.config, &st.bookmarks);

        // Update URL bar placeholder.
        if new_homepage.is_empty() {
            st.url_field.set_placeholder(i18n::t("Search or enter address"));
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
