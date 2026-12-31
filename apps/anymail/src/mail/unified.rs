// SPDX-License-Identifier: MIT
//! Account identity for rows of the combined INBOX view.

use super::message::{FullMessage, MessageSummary};
use alloc::vec::Vec;

pub fn collect<'a>(
    accounts: impl Iterator<Item = &'a str>,
    mut load: impl FnMut(&str) -> Vec<MessageSummary>,
) -> Vec<MessageSummary> {
    let mut messages = Vec::new();
    for id in accounts {
        let mut rows = load(id);
        for row in &mut rows {
            row.inbox_account = Some(id.into());
        }
        messages.append(&mut rows);
    }
    messages.sort_by_cached_key(|row| core::cmp::Reverse(super::rfc2822::sort_key(&row.date)));
    messages
}

/// UIDs are local to one mailbox. A removed account must not fall back
/// to another inbox, even if both copies have the same Message-ID.
pub fn owner<'a>(
    row: &MessageSummary,
    mut accounts: impl Iterator<Item = &'a str>,
) -> Option<usize> {
    let source = row.inbox_account.as_deref()?;
    accounts.position(|id| id == source)
}

/// The folder index supplies the local UID and account, not the MIME headers.
pub fn from_row(mut full: FullMessage, row: &MessageSummary) -> FullMessage {
    full.summary.uid = row.uid;
    full.summary.inbox_account = row.inbox_account.clone();
    full
}

/// Replies to combined inbox rows must keep their owner after the user
/// changes mailboxes. If that account no longer exists, cancel the reply.
pub fn sender<'a>(
    source: Option<&FullMessage>,
    current: usize,
    accounts: impl Iterator<Item = &'a str>,
) -> Option<usize> {
    match source {
        Some(full) if full.summary.inbox_account.is_some() => owner(&full.summary, accounts),
        _ => Some(current),
    }
}

/// Keep local read and star changes when a body replaces a header hint.
pub fn apply_attachment(rows: &mut [MessageSummary], owner: Option<&str>, uid: u32, flags: u32) {
    use super::message::FLAG_HAS_ATTACHMENT;
    for row in rows {
        if row.uid == uid && row.inbox_account.as_deref() == owner {
            row.flags = (row.flags & !FLAG_HAS_ATTACHMENT) | (flags & FLAG_HAS_ATTACHMENT);
        }
    }
}

pub fn selected_uids(rows: &[MessageSummary], indices: &[usize], account: &str) -> Vec<u32> {
    indices
        .iter()
        .filter_map(|&index| rows.get(index))
        .filter(|m| m.inbox_account.as_deref() == Some(account))
        .map(|m| m.uid)
        .collect()
}

pub fn apply_flag(rows: &mut [MessageSummary], account: &str, uids: &[u32], flag: u32, set: bool) {
    for row in rows {
        if row.inbox_account.as_deref() == Some(account) && uids.contains(&row.uid) {
            if set {
                row.flags |= flag;
            } else {
                row.flags &= !flag;
            }
        }
    }
}
