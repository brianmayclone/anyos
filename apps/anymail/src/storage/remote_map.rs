// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Mapping between local numeric UIDs and the opaque string IDs used by
//! Exchange (EWS) and Microsoft Graph.
//!
//! The local cache (index + message store) is keyed by `u32` UIDs. Exchange
//! identifies items and folders with long opaque strings, so every account
//! keeps two small text files next to its mail database:
//!
//! * `remote_msgs.map`    — `uid<TAB>remote item id`, UIDs unique per account
//! * `remote_folders.map` — `local name<TAB>remote folder id`
//!
//! UIDs are never reused inside an account, so a message keeps its UID when it
//! moves between folders (the local store does the same).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Placeholder id of messages that only exist locally (sent copies, drafts).
pub const LOCAL_ONLY: &str = "-";

fn msgs_path(base: &str, account_id: &str) -> String {
    format!("{}/accounts/{}/remote_msgs.map", base, account_id)
}

fn folders_path(base: &str, account_id: &str) -> String {
    format!("{}/accounts/{}/remote_folders.map", base, account_id)
}

fn read_pairs(path: &str) -> Vec<(String, String)> {
    let Ok(bytes) = anyos_std::fs::read_to_vec(path) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('\t') {
            if !k.is_empty() && !v.is_empty() {
                out.push((String::from(k), String::from(v)));
            }
        }
    }
    out
}

fn write_pairs(path: &str, pairs: &[(String, String)]) -> bool {
    let mut text = String::new();
    for (k, v) in pairs {
        text.push_str(k);
        text.push('\t');
        text.push_str(v);
        text.push('\n');
    }
    anyos_std::fs::write_bytes(path, text.as_bytes()).is_ok()
}

/// UID ↔ remote item id table of one account.
pub struct MessageMap {
    path: String,
    entries: Vec<(u32, String)>,
    next_uid: u32,
    dirty: bool,
}

impl MessageMap {
    pub fn load(base: &str, account_id: &str) -> Self {
        let path = msgs_path(base, account_id);
        let mut entries = Vec::new();
        let mut max = 0u32;
        for (k, v) in read_pairs(&path) {
            if let Ok(uid) = k.parse::<u32>() {
                max = max.max(uid);
                entries.push((uid, v));
            }
        }
        Self { path, entries, next_uid: max.saturating_add(1), dirty: false }
    }

    /// Server id of `uid`; `None` for unknown and local-only messages.
    pub fn remote_id(&self, uid: u32) -> Option<&str> {
        self.entries
            .iter()
            .find(|(u, _)| *u == uid)
            .map(|(_, r)| r.as_str())
            .filter(|r| *r != LOCAL_ONLY)
    }

    pub fn uid_of(&self, remote_id: &str) -> Option<u32> {
        self.entries.iter().find(|(_, r)| r == remote_id).map(|(u, _)| *u)
    }

    pub fn contains_remote(&self, remote_id: &str) -> bool {
        self.entries.iter().any(|(_, r)| r == remote_id)
    }

    pub fn reserve_uid(&mut self) -> Option<u32> {
        let uid = self.next_uid;
        self.next_uid = uid.checked_add(1)?;
        self.dirty = true;
        Some(uid)
    }

    /// Allocate a fresh UID for `remote_id`.
    pub fn insert(&mut self, remote_id: &str) -> u32 {
        let Some(uid) = self.reserve_uid() else { return 0 };
        self.entries.push((uid, String::from(remote_id)));
        uid
    }

    /// Point an existing UID at a new remote id (after a server-side move).
    pub fn replace(&mut self, uid: u32, remote_id: &str) {
        match self.entries.iter_mut().find(|(u, _)| *u == uid) {
            Some(e) => e.1 = String::from(remote_id),
            None => self.entries.push((uid, String::from(remote_id))),
        }
        self.next_uid = self.next_uid.max(uid.saturating_add(1));
        self.dirty = true;
    }

    pub fn remove(&mut self, uid: u32) {
        self.entries.retain(|(u, _)| *u != uid);
        self.dirty = true;
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut pairs: Vec<(String, String)> =
            self.entries.iter().map(|(u, r)| (format!("{}", u), r.clone())).collect();
        // Older readers also derive the next UID from the largest entry.
        // Preserve that bound after a rejected insert or removal of the last UID.
        let last = self.next_uid - 1;
        if last != 0 && !self.entries.iter().any(|(uid, _)| *uid >= last) {
            pairs.push((format!("{}", last), String::from(LOCAL_ONLY)));
        }
        if write_pairs(&self.path, &pairs) {
            self.dirty = false;
        } else {
            crate::applog::error("", "Could not save Exchange message IDs");
        }
    }
}

/// Replace the stored folder table of an account.
pub fn save_folders(base: &str, account_id: &str, folders: &[(String, String)]) {
    write_pairs(&folders_path(base, account_id), folders);
}

/// Remote folder id of a local folder name.
pub fn folder_id(base: &str, account_id: &str, name: &str) -> Option<String> {
    read_pairs(&folders_path(base, account_id))
        .into_iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v)
}
