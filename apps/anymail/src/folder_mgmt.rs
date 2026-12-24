// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Folder management of the sidebar: order of the folders (kept in
//! `<mail dir>/folder_order.conf`), new folder, delete folder.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::protocol::imap::SpecialUse;
use crate::ui::style;

pub(crate) const BUILTIN: [&str; 6] = ["INBOX", "Sent", "Drafts", "Archive", "Trash", "Spam"];

/// Folders the server reported besides the standard ones: (account id, name, use).
static mut EXTRA: Vec<(String, String, SpecialUse)> = Vec::new();

fn extra() -> &'static mut Vec<(String, String, SpecialUse)> {
    unsafe { &mut *core::ptr::addr_of_mut!(EXTRA) }
}

/// Replace the server folders of an account.
pub(crate) fn set_extra(account_id: &str, list: Vec<(String, SpecialUse)>) {
    extra().retain(|(id, _, _)| id != account_id);
    for (name, su) in list {
        extra().push((String::from(account_id), name, su));
    }
}

pub(crate) fn extra_of(account_id: &str) -> Vec<(String, SpecialUse)> {
    extra().iter().filter(|(id, _, _)| id == account_id).map(|(_, n, s)| (n.clone(), *s)).collect()
}

fn order_path(base: &str) -> String {
    format!("{}/folder_order.conf", base)
}

fn load_orders(base: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    if let Ok(text) = anyos_std::fs::read_to_string(&order_path(base)) {
        for line in text.lines() {
            let mut parts = line.split('\t');
            if let Some(id) = parts.next() {
                if !id.is_empty() {
                    out.push((String::from(id), parts.map(String::from).collect()));
                }
            }
        }
    }
    out
}

fn save_order(base: &str, account_id: &str, names: &[String]) {
    let mut all = load_orders(base);
    all.retain(|(id, _)| id != account_id);
    all.push((String::from(account_id), names.to_vec()));
    let mut s = String::new();
    for (id, list) in &all {
        s.push_str(id);
        for n in list {
            s.push('\t');
            s.push_str(n);
        }
        s.push('\n');
    }
    let _ = anyos_std::fs::write_bytes(&order_path(base), s.as_bytes());
}

/// Sort `entries` by the order the user chose (unknown folders keep their place at the end).
pub(crate) fn apply_order(base: &str, account_id: &str, entries: &mut Vec<(String, SpecialUse)>) {
    let order = load_orders(base).into_iter().find(|(id, _)| id == account_id).map(|(_, l)| l).unwrap_or_default();
    if order.is_empty() {
        return;
    }
    entries.sort_by_key(|(n, _)| order.iter().position(|o| o == n).unwrap_or(usize::MAX));
}

fn is_builtin(name: &str) -> bool {
    BUILTIN.iter().any(|b| b.eq_ignore_ascii_case(name))
}

/// Rebuild the tree and select `account`/`folder` again.
fn rebuild_and_select(account: usize, folder: &str) {
    crate::populate_folder_tree();
    let a = crate::app();
    if let Some(node) = a.folders.iter().find(|f| f.account_idx == account && f.folder_name == folder).map(|f| f.node_id) {
        a.folder_tree.set_selected(node);
    }
}

/// Move the selected folder up (`delta` = -1) or down (+1) among its siblings.
pub(crate) fn move_current(delta: i32) {
    let a = crate::app();
    let acct = a.current_account;
    let Some(account) = a.config.accounts.get(acct) else { return };
    let id = account.id.clone();
    let cur = a.current_folder.clone();
    let mut names: Vec<String> = a.folders.iter().filter(|f| f.account_idx == acct).map(|f| f.folder_name.clone()).collect();
    let Some(pos) = names.iter().position(|n| *n == cur) else { return };
    let new_pos = pos as i32 + delta;
    if new_pos < 0 || new_pos as usize >= names.len() {
        return;
    }
    names.swap(pos, new_pos as usize);
    save_order(&a.base_dir, &id, &names);
    rebuild_and_select(acct, &cur);
}

// ── New folder ──────────────────────────────────────────────────────────────

pub(crate) fn new_folder_dialog() {
    let a = crate::app();
    if a.current_account >= a.config.accounts.len() {
        crate::set_status(anyos_std::i18n::t("No account selected"));
        return;
    }
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    let win = anyui::Window::new(t("New Folder"), -1, -1, 380, 170);
    win.set_color(colors.window_bg);
    win.add(&style::text(t("Folder name:"), 20, 18, 340, 13, colors.text, true));
    let field = anyui::TextField::new();
    field.set_position(20, 48);
    field.set_size(340, 28);
    win.add(&field);
    let msg = style::text("", 20, 82, 340, 12, colors.text, false);
    msg.set_mark(anyui::Mark::Warning);
    win.add(&msg);
    let cancel = style::Pill::new(&win, 150, 116, 100, 32, t("Cancel"), style::Kind::Secondary);
    let ok = style::Pill::new(&win, 260, 116, 100, 32, t("Create"), style::Kind::Primary);
    let w = win.clone();
    cancel.on_click(move |_| w.destroy());
    let w = win.clone();
    ok.on_click(move |_| {
        let name = crate::get_widget_text(&field);
        match create_folder(name.trim()) {
            Ok(()) => w.destroy(),
            Err(e) => msg.set_text(&e),
        }
    });
}

fn create_folder(name: &str) -> Result<(), String> {
    let t = anyos_std::i18n::t;
    let a = crate::app();
    let acct = a.current_account;
    let account = a.config.accounts.get(acct).ok_or_else(|| String::from(t("No account selected")))?.clone();
    if !crate::storage::local::valid_folder_name(name) {
        return Err(String::from(t("Invalid or existing folder name.")));
    }
    if is_builtin(name)
        || a.folders.iter().any(|f| f.account_idx == acct && f.folder_name.eq_ignore_ascii_case(name))
    {
        return Err(String::from(t("Invalid or existing folder name.")));
    }
    if account.is_local() {
        if !crate::storage::local::add_folder(&a.base_dir, &account.id, name) {
            return Err(String::from(t("Invalid or existing folder name.")));
        }
    } else {
        let mut client = crate::connect_imap_client(&account)?;
        let r = client.create_folder(name);
        client.logout();
        if let Err(e) = r {
            return Err(format!("{}", e));
        }
        extra().push((account.id.clone(), String::from(name), SpecialUse::None));
        let _ = crate::storage::local::add_folder(&a.base_dir, &account.id, name);
    }
    let cur = a.current_folder.clone();
    rebuild_and_select(acct, &cur);
    crate::set_status(t("Folder created."));
    Ok(())
}

// ── Delete folder ───────────────────────────────────────────────────────────

pub(crate) fn delete_current() {
    let a = crate::app();
    let t = anyos_std::i18n::t;
    let acct = a.current_account;
    let Some(account) = a.config.accounts.get(acct) else {
        crate::set_status(t("No account selected"));
        return;
    };
    let name = a.current_folder.clone();
    if is_builtin(&name) {
        crate::set_status(t("Standard folders cannot be deleted."));
        return;
    }
    let colors = crate::tc();
    let win = anyui::Window::new(t("Delete Folder"), -1, -1, 440, 160);
    win.set_color(colors.window_bg);
    win.add(&style::text(&format!("{} \"{}\"?", t("Delete the folder"), name), 20, 20, 400, 13, colors.text, true));
    win.add(&style::text(
        t("Messages in a local folder are no longer shown; on a server the folder is deleted there."),
        20,
        50,
        400,
        12,
        colors.text_secondary,
        false,
    ));
    let cancel = style::Pill::new(&win, 220, 106, 100, 32, t("Cancel"), style::Kind::Secondary);
    let ok = style::Pill::new(&win, 330, 106, 90, 32, t("Delete"), style::Kind::Danger);
    let w = win.clone();
    cancel.on_click(move |_| w.destroy());
    let w = win.clone();
    ok.on_click(move |_| {
        delete_folder(acct, &name);
        w.destroy();
    });
}

fn delete_folder(acct: usize, name: &str) {
    let t = anyos_std::i18n::t;
    let a = crate::app();
    let Some(account) = a.config.accounts.get(acct).cloned() else { return };
    if !account.is_local() {
        match crate::connect_imap_client(&account) {
            Ok(mut client) => {
                let r = client.delete_folder(name);
                client.logout();
                if let Err(e) = r {
                    crate::set_status(&format!("{}: {}", t("Delete failed"), e));
                    return;
                }
            }
            Err(e) => {
                crate::set_status(&format!("{}: {}", t("Delete failed"), e));
                return;
            }
        }
    }
    let _ = crate::storage::local::remove_folder(&a.base_dir, &account.id, name);
    extra().retain(|(id, n, _)| !(id == &account.id && n == name));
    // Select the INBOX of the account afterwards.
    a.current_folder = String::from("INBOX");
    rebuild_and_select(acct, "INBOX");
    crate::set_status(t("Folder deleted."));
}
