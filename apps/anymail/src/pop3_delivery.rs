// SPDX-License-Identifier: MIT
//! A POP3 number identifies a message only for the current session.
//! Keep the stable UIDL in the index and allocate the local UID independently.

use crate::mail::{message::MessageSummary, mime};
use crate::maildir;

pub fn valid_id(number: u32, uidl: &str) -> bool {
    number != 0 && (1..=70).contains(&uidl.len()) && uidl.bytes().all(|b| b.is_ascii_graphic())
}

pub fn deliver(
    base: &str, account: &str, number: u32, uidl: &str, raw: &[u8],
    leave_on_server: bool, delete: impl FnOnce(u32),
) -> Option<MessageSummary> {
    if !valid_id(number, uidl) || raw.is_empty() {
        return None;
    }
    let mut row = mime::parse_headers_only(raw);
    row.message_id = uidl.into();
    row.size = raw.len() as u64;
    mime::parse_message(raw).update_summary(&mut row);

    // QUIT commits prior DELE requests, even if a later download fails.
    let saved = maildir::save_inbox_once(base, account, row, raw)?;
    if !leave_on_server {
        delete(number);
    }
    Some(saved)
}
