// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Mailbox tree construction, folder selection and context menu.

use crate::{
    app, confirm_remove_account, folder_mgmt, load_folder_messages, load_unified_inbox,
    maildir, on_get_mail, open_account_add, state::FolderInfo, storage, tc,
    trigger_folder_sync, ComposeMode, SpecialUse,
};
use super::{compose::open_compose, style};
use anyos_std::{String, Vec};
use libanyui_client as anyui;

fn folder_menu() -> anyui::ContextMenu {
    let t = anyos_std::i18n::t;
    anyui::ContextMenu::new(&anyos_std::format!(
        "{}|@refresh\x1f{}|-|@edit\x1f{}|-|{}|-|{}|{}|{}|-|{}|{}",
        t("Refresh Folder"), t("Check Mail"), t("Compose"), t("Add Account"),
        t("New Folder..."), t("Move Folder Up"), t("Move Folder Down"),
        t("Delete Folder"), t("Remove Account"),
    ))
}

pub(crate) fn build(background: u32, text: u32) -> (anyui::TreeView, anyui::ContextMenu) {
    let tree = anyui::TreeView::new(200, 600);
    tree.set_color(background);
    tree.set_text_color(text);
    tree.set_row_height(22);
    let menu = folder_menu();
    tree.set_context_menu(&menu);
    (tree, menu)
}

/// Mailbox navigation and account management.
pub(crate) fn build_panel(
    colors: &anyui::theme::ThemeColors,
    tr: fn(&str) -> &str,
    on_add: fn(),
) -> (anyui::View, anyui::TreeView, anyui::ContextMenu) {
    let panel = anyui::View::new();
    panel.set_color(colors.sidebar_bg);

    let head = anyui::View::new();
    head.set_dock(anyui::DOCK_TOP);
    head.set_size(220, 56);
    head.set_color(colors.sidebar_bg);
    panel.add(&head);
    let title = anyui::Label::new(tr("Mailboxes"));
    title.set_position(15, 19);
    title.set_size(116, 25);
    title.set_text_color(colors.text_secondary);
    title.set_font(1);
    title.set_font_size(14);
    head.add(&title);
    let add = anyui::IconButton::new("");
    add.set_dock(anyui::DOCK_RIGHT);
    add.set_margin(0, 12, 4, 12);
    add.set_size(30, 30);
    add.set_flat_style(true);
    add.set_system_icon("plus", anyui::IconType::Outline, colors.text_secondary, 18);
    add.set_tooltip(tr("Add Account"));
    add.on_click(move |_| on_add());
    head.add(&add);

    let tree = anyui::TreeView::new(220, 500);
    tree.set_dock(anyui::DOCK_FILL);
    tree.set_color(colors.sidebar_bg);
    tree.set_text_color(colors.text);
    tree.set_row_height(34);
    let menu = folder_menu();
    tree.set_context_menu(&menu);
    panel.add(&tree);
    (panel, tree, menu)
}

pub(crate) fn bind(folder_tree: &anyui::TreeView, folder_ctx_menu: &anyui::ContextMenu) {
    folder_tree.on_selection_changed(|e| {
        on_folder_selected(e.index);
    });

    folder_ctx_menu.on_item_click(|e| match e.index {
        0 => {
            load_folder_messages();
            let a = app();
            trigger_folder_sync(a.current_account, &a.current_folder.clone());
        }
        1 => on_get_mail(),
        3 => open_compose(ComposeMode::New),
        5 => open_account_add(),
        7 => folder_mgmt::new_folder_dialog(),
        8 => folder_mgmt::move_current(-1),
        9 => folder_mgmt::move_current(1),
        11 => folder_mgmt::delete_current(),
        12 => confirm_remove_account(),
        _ => {}
    });
}

pub(crate) fn populate_folder_tree() {
    let a = app();
    a.folder_tree.clear();
    a.folders.clear();

    if a.config.accounts.is_empty() {
        let root = a
            .folder_tree
            .add_root(anyos_std::i18n::t("No accounts configured"));
        a.folder_tree.set_node_style(root, 0);
        return;
    }

    if a.config.accounts.len() > 1 {
        let unified = a.folder_tree.add_root(anyos_std::i18n::t("Unified Inbox"));
        style::tree_icon(&a.folder_tree, unified, "inbox", tc().accent);
        a.folder_tree.set_node_style(unified, 1);
        a.folders.push(FolderInfo {
            account_idx: usize::MAX,
            folder_name: String::from("Unified Inbox"),
            special_use: SpecialUse::Inbox,
            node_id: unified,
        });
    }

    for (acct_idx, account) in a.config.accounts.iter().enumerate() {
        let acct_label = if account.display_name.is_empty() {
            account.email.clone()
        } else {
            account.display_name.clone()
        };
        let root = a.folder_tree.add_root(&acct_label);
        style::tree_icon(&a.folder_tree, root, if account.is_local() { "database" } else { "mail" }, tc().text_secondary);
        a.folder_tree.set_node_style(root, 1); // bold
        a.folder_tree.set_expanded(root, true);

        // Ensure local dirs
        maildir::ensure_dirs(&a.base_dir, &account.id);

        // Standard folders, folders the user created and folders the server
        // reported, in the order the user arranged them.
        let special_uses = [
            SpecialUse::Inbox,
            SpecialUse::Sent,
            SpecialUse::Drafts,
            SpecialUse::Archive,
            SpecialUse::Trash,
            SpecialUse::Spam,
        ];
        let mut entries: Vec<(String, SpecialUse)> = Vec::new();
        for (i, name) in folder_mgmt::BUILTIN.iter().enumerate() {
            entries.push((String::from(*name), special_uses[i]));
        }
        for name in storage::local::folders(&a.base_dir, &account.id) {
            if !entries.iter().any(|(n, _)| *n == name) {
                entries.push((name, SpecialUse::None));
            }
        }
        for (name, su) in folder_mgmt::extra_of(&account.id) {
            if !entries.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                entries.push((name, su));
            }
        }
        folder_mgmt::apply_order(&a.base_dir, &account.id, &mut entries);

        for (name, su) in entries {
            let node_id = a.folder_tree.add_child(root, folder_title(&name));
            style::tree_icon(&a.folder_tree, node_id, style::folder_glyph(&name), tc().accent);
            a.folders.push(FolderInfo {
                account_idx: acct_idx,
                folder_name: name,
                special_use: su,
                node_id,
            });
        }
    }
    select_current(a);
}

/// Rebuilding a tree clears the visual selection even when the mailbox stays open.
pub(crate) fn select_current(a: &crate::state::AppState) {
    if let Some(node) = a.folders.iter().find(|f|
        f.account_idx == a.current_account && f.folder_name == a.current_folder
    ) {
        if a.folder_tree.selected() != node.node_id {
            a.folder_tree.set_selected(node.node_id);
        }
    }
}

/// The standard folders in the language of the user. Others keep their name.
pub(crate) fn folder_title(name: &str) -> &str {
    let key = match folder_mgmt::BUILTIN.iter().position(|b| b.eq_ignore_ascii_case(name)) {
        Some(0) => "Inbox",
        Some(1) => "Sent",
        Some(2) => "Drafts",
        // The bare translation key "Archive" is a verb in several languages.
        Some(3) => return match anyos_std::i18n::t("Archive folder") {
            "Archive folder" => "Archive",
            translated => translated,
        },
        Some(4) => "Trash",
        _ => return name,
    };
    anyos_std::i18n::t(key)
}

fn on_folder_selected(node_idx: u32) {
    // Find the folder info matching this tree node
    let a = app();
    for fi in &a.folders {
        if fi.node_id == node_idx {
            let acct_idx = fi.account_idx;
            let folder_name = fi.folder_name.clone();
            if acct_idx == usize::MAX {
                load_unified_inbox();
                return;
            }
            a.current_account = acct_idx;
            a.current_folder = folder_name.clone();
            a.has_more_messages = false;
            a.loading_more = false;
            // Load from local cache immediately
            load_folder_messages();
            // Then trigger background fetch for fresh data
            trigger_folder_sync(acct_idx, &folder_name);
            return;
        }
    }
}
