// SPDX-License-Identifier: MIT
//! Manual moves within one account. Check the entire selection before
//! sending a server command or changing the first local message.

use crate::mail::message::MessageSummary;
use crate::maildir;
use alloc::{string::String, vec::Vec};

pub(crate) struct Destination<'a> {
    pub base: &'a str,
    pub account: &'a str,
    pub from: &'a str,
    pub to: &'a str,
}

impl Destination<'_> {
    pub fn move_selected(
        &self,
        rows: &mut Vec<MessageSummary>,
        uids: &[u32],
        extra_flags: u32,
        remote_batch: impl FnOnce() -> Result<(), String>,
        mut remote_item: impl FnMut(u32) -> Result<(), String>,
    ) -> Result<(), String> {
        let conflict = || {
            String::from(anyos_std::i18n::t(
                "Cannot move message. Check the target folder for a conflicting message.",
            ))
        };
        if uids.is_empty() || self.from.eq_ignore_ascii_case(self.to) {
            return Err(conflict());
        }
        let mut selected = Vec::with_capacity(uids.len());
        for (i, &uid) in uids.iter().enumerate() {
            let mut matching = rows.iter().filter(|row| row.uid == uid);
            let mut row = matching.next().ok_or_else(conflict)?.clone();
            if matching.next().is_some()
                || uids[..i].contains(&uid)
                || !maildir::move_target_free(self.base, self.account, self.from, self.to, uid)
            {
                return Err(conflict());
            }
            row.flags |= extra_flags;
            selected.push(row);
        }
        remote_batch()?;
        for row in selected {
            // Exchange confirms each item separately. Keep confirmed moves
            // in the local index even if the next request fails.
            remote_item(row.uid)?;
            if !maildir::move_to_free_slot(self.base, self.account, self.from, self.to, &row) {
                return Err(conflict());
            }
            rows.retain(|m| m.uid != row.uid);
        }
        Ok(())
    }
}
