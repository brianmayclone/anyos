// SPDX-License-Identifier: MIT
//! Apply or undo an IMAP filter action before changing the local index.

use crate::mail::message::{FLAG_FLAGGED, FLAG_SEEN};
use crate::protocol::imap::{ImapClient, ImapError};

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
