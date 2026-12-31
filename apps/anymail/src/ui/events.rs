// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Main window commands, menu items and keyboard shortcuts.

use crate::{
    app, confirm_remove_account, export_selected_message, html_view, internet, layout,
    mark_message_flag, msgview, on_archive, on_delete, on_get_mail, on_mark_junk,
    open_account_add, open_account_setup, open_contacts, open_local_storage, rules,
    run_filters_now, save_selected_attachment, settings, ComposeMode, FLAG_FLAGGED, FLAG_SEEN,
};
use super::{
    compose::open_compose, list::{open_column_chooser, select_relative_message},
    logview, preview::{open_selected, print_active, zoom, zoom_active, OpenKind},
};
use libanyui_client as anyui;
use libanyui_client::Widget;

pub(crate) fn install_menu(win: &anyui::Window) -> anyui::MenuBar {
    let t = anyos_std::i18n::t;
    let mut mb = anyui::MenuBarBuilder::new()
        .menu(t("File"))
        .item_with_icon(1, t("Check Mail"), 0, "refresh")
        .separator()
        .item_with_keys(34, t("Print…"), &alloc::format!("{}+P", t("Ctrl")), 0)
        .separator()
        .item(30, t("Settings..."), 0)
        .separator()
        .item(2, t("Quit"), 0)
        .end_menu()
        .menu(t("Message"))
        .item_with_icon(10, t("Compose"), 0, "edit")
        .item(11, t("Reply"), 0)
        .item(32, t("Reply All"), 0)
        .item_with_icon(12, t("Forward message"), 0, "mail-forward")
        .item(19, t("Edit as New"), 0)
        .separator()
        .item(14, t("Open in New Tab"), 0)
        .item(15, t("Open in New Window"), 0)
        .item(16, t("View Source"), 0)
        .item(18, t("Export Message..."), 0)
        .item(31, t("Save Attachment..."), 0)
        .item(17, t("Close Tab"), 0)
        .separator()
        .item(33, t("Move to Archive"), anyui::MENU_FLAG_DISABLED)
        .separator()
        .item(13, t("Delete"), anyui::MENU_FLAG_DISABLED)
        .end_menu()
        .menu(t("View"))
        .item(40, t("Layout: Folders | List above Preview"), 0)
        .item(41, t("Layout: Folders | List | Preview"), 0)
        .item(42, t("Layout: List above Preview (no folders)"), 0)
        .item(43, t("Layout: Folders | List (no preview)"), 0)
        .separator()
        .item(48, t("Inbox Categories"), 0)
        .item(44, t("Columns..."), 0)
        .separator()
        .item(45, t("Zoom In"), 0)
        .item(46, t("Zoom Out"), 0)
        .item(47, t("Actual Size"), 0)
        .end_menu()
        .menu(t("Tools"))
        .item(20, t("Account Settings"), 0)
        .item(28, t("Add Account"), 0)
        .item(21, t("Address Book"), 0)
        .separator()
        .item(22, t("Filters"), 0)
        .item(23, t("Run Filters Now"), 0)
        .item(24, t("Filter Log"), 0)
        .separator()
        .item(25, t("Local Storage"), 0)
        .item(27, t("Log Viewer"), 0)
        .separator()
        .item(29, t("Remove Account"), 0)
        .end_menu();
    anyui::set_about_text(
        "anyMail\nVersion 1.0\n\nThe mail client of anyOS.\nIMAP, POP3, SMTP, Exchange (EWS) and Microsoft 365 (Graph).\nMultiple accounts, OAuth2, offline storage, filter rules,\nsearch, address book and HTML mail.\n\nTest account: test@anyos (local test mail server).\n\nCopyright (c) 2024-2026 Mike Strathmann",
    );
    let menu_data = mb.build();
    let menu_bar = anyui::MenuBar::set(win.id(), menu_data);
    menu_bar.on_item(|e| match e.item_id {
        1 => on_get_mail(),
        2 => anyui::quit(),
        34 => print_active(),
        10 => open_compose(ComposeMode::New),
        11 => open_compose(ComposeMode::Reply),
        12 => open_compose(ComposeMode::Forward),
        32 => open_compose(ComposeMode::ReplyAll),
        33 => on_archive(),
        13 => on_delete(),
        14 => open_selected(OpenKind::Tab),
        15 => {
            if !msgview::detach_active_tab() {
                open_selected(OpenKind::Window);
            }
        }
        16 => open_selected(OpenKind::Source),
        17 => {
            msgview::close_active_tab();
        }
        18 => export_selected_message(),
        19 => open_compose(ComposeMode::EditAsNew),
        31 => save_selected_attachment(),
        40..=43 => layout::apply(layout::Layout::from_index(e.item_id - 40), true),
        48 => super::filters::change_categories(!app().filters.categories),
        44 => open_column_chooser(),
        45 => zoom_active(10),
        46 => zoom_active(-10),
        47 => zoom_active(0),
        20 => open_account_setup(false),
        30 => settings::open(settings::Page::Accounts),
        28 => open_account_add(),
        29 => confirm_remove_account(),
        21 => open_contacts(),
        22 => rules::dialog::open(),
        23 => run_filters_now(),
        24 => rules::review::open_log(),
        25 => open_local_storage(),
        27 => logview::open(),
        _ => {}
    });
    menu_bar
}

/// Delete targets the selected mailbox rows, never the active message tab.
pub(crate) fn update_delete(a: &crate::state::AppState) {
    let enabled = a.current_account < a.config.accounts.len()
        && a.selected_msg_idx.is_some_and(|i| i < a.messages.len())
        && !msgview::tab_in_front();
    a.row_menu.set_text(&super::list::row_items(enabled, a.current_folder == "Trash", super::list::marks(a)));
    let flags = if enabled { 0 } else { anyui::MENU_FLAG_DISABLED };
    a.menu_bar.update_item(13, flags);
    let archive = if a.current_folder == "Archive" { anyui::MENU_FLAG_DISABLED } else { flags };
    a.menu_bar.update_item(33, archive);
    a.mailbar.enable_actions(enabled, archive == 0);
}

pub(crate) fn bind_toolbar(menu: &anyui::ContextMenu) {
    menu.on_item_click(move |e| match e.index {
        0 => super::filters::change_categories(!app().filters.categories),
        1 => on_mark_junk(),
        2 => open_contacts(),
        4 => open_account_add(),
        5 => settings::open(settings::Page::Filters),
        6 => settings::open(settings::Page::Accounts),
        7 => internet::manage(),
        _ => {}
    });
}

pub(crate) fn bind_window(win: &anyui::Window) {
    win.on_theme_changed(|_| {
        super::list::color_selection(&app().msg_grid);
        super::filters::fit(app(), true);
        super::list::refresh_grid();
    });
    win.on_key_down(|e| {
        if e.keycode==anyui::KEY_ESCAPE {app().suggestions.hide();return;}
        if e.ctrl() {
            let c = e.char_code;
            if (c == b'c' as u32 || c == b'C' as u32) && !e.shift() {
                html_view::copy_any_selection();
            } else if c == b'p' as u32 || c == b'P' as u32 {
                print_active();
            } else if c == b'n' as u32 || c == b'N' as u32 {
                open_compose(ComposeMode::New);
            } else if c == b'r' as u32 || c == b'R' as u32 {
                if e.shift() {
                    open_compose(ComposeMode::ReplyAll);
                } else {
                    open_compose(ComposeMode::Reply);
                }
            } else if c == b'f' as u32 || c == b'F' as u32 {
                app().mailbar.search.focus();
            } else if c == b'm' as u32 || c == b'M' as u32 {
                on_get_mail();
            } else if c == b'w' as u32 || c == b'W' as u32 {
                msgview::close_active_tab();
            } else if e.keycode == anyui::KEY_TAB {
                msgview::cycle_tab(if e.shift() { -1 } else { 1 });
            } else if c == b'u' as u32 || c == b'U' as u32 {
                open_selected(OpenKind::Source);
            } else if let Some(delta) = zoom::key(c) {
                zoom_active(delta);
            }
        } else {
            let k = e.keycode;
            let c = e.char_code;
            if c == b'r' as u32 || c == b'R' as u32 {
                open_compose(ComposeMode::Reply);
            } else if k == anyui::KEY_F5 {
                on_get_mail();
            } else if k == anyui::KEY_F2 {
                open_account_setup(false);
            } else if msgview::tab_in_front() {
                // The selected row belongs to the hidden mailbox, not the reader.
                return;
            } else if c == b'j' as u32 || c == b'J' as u32 || k == anyui::KEY_DOWN {
                select_relative_message(1);
            } else if c == b'k' as u32 || c == b'K' as u32 || k == anyui::KEY_UP {
                select_relative_message(-1);
            } else if c == b'a' as u32 || c == b'A' as u32 {
                on_archive();
            } else if c == b's' as u32 || c == b'S' as u32 {
                if let Some(idx) = app().selected_msg_idx {
                    let set = idx < app().messages.len() && !app().messages[idx].is_flagged();
                    mark_message_flag(idx, FLAG_FLAGGED, set);
                }
            } else if c == b'u' as u32 || c == b'U' as u32 {
                if let Some(idx) = app().selected_msg_idx {
                    mark_message_flag(idx, FLAG_SEEN, false);
                }
            } else if k == anyui::KEY_ENTER {
                open_selected(OpenKind::Tab);
            } else if k == anyui::KEY_DELETE {
                on_delete();
            }
        }
    });

    win.on_close(|_| {
        anyui::quit();
    });
}
