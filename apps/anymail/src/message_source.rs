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

pub(crate) fn bytes(a: &AppState, msg: &MessageSummary) -> Option<Vec<u8>> {
    let (account, folder) = location(a, msg)?;
    let path = maildir::message_path(&a.base_dir, &account.id, folder, msg.uid);
    maildir::load_message(&path).or_else(|| crate::fetch_body_on_demand(account, folder, msg.uid))
}

pub(crate) fn parse(raw: &[u8], row: &MessageSummary) -> FullMessage {
    unified::from_row(crate::secure::parse_message(raw), row)
}
