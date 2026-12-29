// SPDX-License-Identifier: MIT
//! Resolve a displayed message to its mailbox for search, preview and export.
//! Search uses only the location. Opening a message may fetch missing content,
//! and parsing keeps the row's account even when two mailboxes share a UID.

use crate::mail::{
    message::{FullMessage, MessageSummary},
    unified,
};
use crate::state::AppState;
use crate::storage::{account::Account, maildir};
use alloc::vec::Vec;

/// Resolve the same mailbox for preview, opening, export and body search.
pub(crate) fn location<'a>(
    a: &'a AppState,
    msg: &MessageSummary,
) -> Option<(&'a Account, &'a str)> {
    let accounts = &a.config.accounts;
    if a.current_account == usize::MAX {
        let index = unified::owner(msg, accounts.iter().map(|acc| acc.id.as_str()))?;
        Some((&accounts[index], "INBOX"))
    } else {
        Some((accounts.get(a.current_account)?, &a.current_folder))
    }
}

/// Use the stored MIME content for the index, before any display-only decryption.
pub(crate) fn cache_download(
    base: &str, account_id: &str, folder: &str, row: &MessageSummary, raw: &[u8],
) -> FullMessage {
    let full = crate::mail::mime::parse_message(raw);
    maildir::save_message(&maildir::message_path(base, account_id, folder, row.uid), raw);
    if full.body_flags(row.flags) != row.flags {
        maildir::update_attachment_flag(base, account_id, folder, row, &full);
    }
    full
}

pub(crate) fn bytes(a: &mut AppState, idx: usize) -> Option<Vec<u8>> {
    let msg = a.messages.get(idx)?;
    let (account, folder) = location(a, msg)?;
    let path = maildir::message_path(&a.base_dir, &account.id, folder, msg.uid);
    if let Some(raw) = maildir::load_message(&path) {
        return Some(raw);
    }
    let raw = crate::fetch_body_on_demand(account, folder, msg.uid)?;
    let full = cache_download(&a.base_dir, &account.id, folder, msg, &raw);
    // Marking a message read can immediately save the whole folder again.
    let flags = full.body_flags(msg.flags);
    if flags != msg.flags {
        unified::apply_attachment(&mut a.all_messages, msg.inbox_account.as_deref(), msg.uid, flags);
        a.messages[idx].flags = flags;
    }
    Some(raw)
}

pub(crate) fn parse(raw: &[u8], row: &MessageSummary) -> FullMessage {
    unified::from_row(crate::secure::parse_message(raw), row)
}
