// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Snooze: a message disappears from its folder and returns, marked as
//! unread, at the chosen time. The message itself stays where it is (so it
//! also works for IMAP folders without a "Snoozed" folder on the server); only
//! the list hides it.

use anyos_std::format;

use crate::extras::{self, Snoozed};
use crate::mail::message::FLAG_SEEN;
use crate::storage::maildir;
use crate::{app, outbox, set_status};

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

/// Ask when, then hide the selected message until then.
pub(crate) fn start() {
    let a = app();
    let Some(idx) = a.selected_msg_idx else {
        set_status(t("Select a message to snooze first."));
        return;
    };
    let Some(m) = a.messages.get(idx) else { return };
    let Some(acc) = a.config.accounts.get(a.current_account) else { return };
    let (uid, subject) = (m.uid, m.subject.clone());
    let (account_id, folder) = (acc.id.clone(), a.current_folder.clone());
    crate::dialogs::pick_time(t("Snooze"), t("Show this message again:"), t("Snooze"), move |at| {
        let x = extras::get();
        x.snoozed.retain(|s| !(s.uid == uid && s.account_id == account_id && s.folder == folder));
        x.snoozed.push(Snoozed {
            account_id: account_id.clone(),
            folder: folder.clone(),
            uid,
            until: at,
            subject: subject.clone(),
        });
        x.save();
        let a = app();
        a.selected_msg_idx = None;
        a.current_full_msg = None;
        crate::ui::msgpane::clear(a.preview_pane);
        crate::apply_filters();
        set_status(&format!("{} {}", t("Snoozed until"), outbox::when_text(at)));
    });
}

/// Bring a snoozed message back now.
pub(crate) fn wake(uid: u32, account_id: &str, folder: &str, notify: bool) {
    let x = extras::get();
    let Some(pos) = x
        .snoozed
        .iter()
        .position(|s| s.uid == uid && s.account_id == account_id && s.folder == folder)
    else {
        return;
    };
    let entry = x.snoozed.remove(pos);
    x.save();

    let a = app();
    // Mark it unread so it stands out again.
    let idx_path = maildir::index_path(&a.base_dir, account_id, folder);
    let mut list = maildir::load_index(&idx_path);
    if let Some(m) = list.iter_mut().find(|m| m.uid == uid) {
        m.flags &= !FLAG_SEEN;
        maildir::save_index(&idx_path, &list);
    }
    let showing = a.config.accounts.get(a.current_account).map_or(false, |acc| acc.id == account_id)
        && a.current_folder == folder;
    if showing {
        crate::load_folder_messages();
    }
    if notify {
        anyui_notify(&entry.subject);
    }
}

fn anyui_notify(subject: &str) {
    let body = if subject.is_empty() { t("(No subject)") } else { subject };
    let mut cut = body.len().min(120);
    while !body.is_char_boundary(cut) {
        cut -= 1;
    }
    libanyui_client::show_notification(t("Snoozed message"), &body[..cut], None, 6000);
}

/// Wake what is due. Called every 20 seconds.
pub(crate) fn tick() {
    let x = extras::get();
    if x.snoozed.is_empty() {
        return;
    }
    let now = outbox::now();
    let due: alloc::vec::Vec<Snoozed> = x.snoozed.iter().filter(|s| s.until <= now).cloned().collect();
    for s in due {
        wake(s.uid, &s.account_id, &s.folder, true);
    }
}
