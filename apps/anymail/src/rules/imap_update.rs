// SPDX-License-Identifier: MIT
//! Apply or undo an IMAP filter action before changing the local index.

use crate::mail::message::{FLAG_FLAGGED, FLAG_SEEN};
use crate::protocol::imap::{ImapClient, ImapError};
use crate::storage::account::Account;
use alloc::{string::String, vec::Vec};

pub(super) fn update(
    client: &mut ImapClient,
    uid: u32,
    flags: u32,
    undo: bool,
    destination: Option<&str>,
) -> Result<(), ImapError> {
    // Send one STORE so the two marks cannot succeed or fail independently.
    // The move operation owns the deletion flag.
    let marks = match (flags & FLAG_SEEN != 0, flags & FLAG_FLAGGED != 0) {
        (true, true) => r"\Seen \Flagged",
        (true, false) => r"\Seen",
        (false, true) => r"\Flagged",
        (false, false) => "",
    };
    if !marks.is_empty() {
        let action = if undo { "-FLAGS" } else { "+FLAGS" };
        client.store_flags(uid, action, marks)?;
    }
    if let Some(folder) = destination {
        client.move_message(uid, folder)?;
    }
    Ok(())
}

/// Check rule destinations against the server's LIST names.
pub(super) fn ensure_folder(
    client: &mut ImapClient,
    known: Option<&mut Vec<String>>,
    account: &Account,
    name: &str,
    create: bool,
) -> bool {
    // If LIST failed, let the actual copy or move report the result.
    let Some(known) = known else { return true };
    let remote = account.remote_folder(name);
    if known.iter().any(|f| f.eq_ignore_ascii_case(&remote)) {
        return true;
    }
    if !create || client.create_folder(&remote).is_err() {
        return false;
    }
    known.push(remote);
    true
}

/// A rule can name either the local standard folder or its server name.
pub(super) fn same_folder(account: &Account, source: &str, target: &str) -> bool {
    source.eq_ignore_ascii_case(target)
        || (remote_source(account, source)
            && account.remote_folder(source) == account.remote_folder(target))
}

/// Rule moves from Sent and Drafts use local indexes even on IMAP accounts.
pub(super) fn remote_source(account: &Account, folder: &str) -> bool {
    account.is_imap() && !matches!(folder, "Drafts" | "Sent")
}
