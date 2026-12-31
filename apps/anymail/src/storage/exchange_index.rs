// SPDX-License-Identifier: MIT
//! Keep Exchange IDs behind the local folder transaction.
use super::{maildir, remote_map::MessageMap};
use crate::mail::message::MessageSummary;

/// Reserve the UID even on rejection, but only link a server item after
/// the summary and the complete MIME body were committed together.
pub fn store(
    base: &str,
    account: &str,
    folder: &str,
    map: &mut MessageMap,
    remote_id: &str,
    summary: MessageSummary,
    raw: &[u8],
) -> Option<MessageSummary> {
    if map.contains_remote(remote_id) {
        return None;
    }
    let uid = map.reserve_uid()?;
    let saved = maildir::save_new_message(base, account, folder, summary, raw, Some(uid))?;
    map.replace(uid, remote_id);
    Some(saved)
}

/// A rejected refresh must leave the old bodies and remote IDs reachable.
pub fn refresh(
    base: &str,
    account: &str,
    folder: &str,
    map: &mut MessageMap,
    retained: &[MessageSummary],
    gone: &[u32],
) -> bool {
    if !maildir::save_index(&maildir::index_path(base, account, folder), retained) {
        return false;
    }
    for &uid in gone {
        map.remove(uid);
        maildir::delete_message(&maildir::message_path(base, account, folder, uid));
    }
    map.save();
    true
}
