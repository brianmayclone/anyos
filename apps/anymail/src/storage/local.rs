// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Local storage accounts: folders created by the user (`<base>/local_folders.json`)
//! and helpers to create such an account.

use anyos_std::json::Value;
use anyos_std::{String, Vec};

use super::account::{Account, IncomingProtocol};

fn path(base: &str) -> String {
    alloc::format!("{}/local_folders.json", base)
}

fn load_all(base: &str) -> Value {
    anyos_std::fs::read_to_string(&path(base))
        .ok()
        .and_then(|t| Value::parse(&t).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(Value::new_object)
}

pub fn folders(base: &str, account_id: &str) -> Vec<String> {
    load_all(base)[account_id]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// A folder name that is safe as a path component and IMAP-neutral.
pub fn valid_folder_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n.len() <= 64
        && n == name
        && !n.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | '"' | '*' | '?' | '<' | '>' | '|' | ':'))
        && n != "."
        && n != ".."
}

/// Adds a folder; `true` if it is new. Names are matched case-insensitively.
pub fn add_folder(base: &str, account_id: &str, name: &str) -> bool {
    if !valid_folder_name(name) {
        return false;
    }
    let mut existing = folders(base, account_id);
    let builtin = ["INBOX", "Sent", "Drafts", "Archive", "Trash", "Spam"];
    if existing.iter().any(|f| f.eq_ignore_ascii_case(name)) || builtin.iter().any(|f| f.eq_ignore_ascii_case(name)) {
        return false;
    }
    existing.push(String::from(name));
    let mut root = load_all(base);
    let mut arr = Value::new_array();
    for f in &existing {
        arr.push(f.as_str().into());
    }
    root.set(account_id, arr);
    let _ = anyos_std::fs::write_bytes(&path(base), root.to_json_string().as_bytes());
    true
}

/// New storage-only account named `name`.
pub fn new_account(name: &str) -> Account {
    let mut acc = Account::new();
    acc.incoming_protocol = IncomingProtocol::Local;
    acc.display_name = String::from(name);
    acc.email = alloc::format!("{}@local.storage", name.to_lowercase().replace(' ', "-"));
    acc.id = Account::generate_id(&acc.email);
    acc.incoming_port = 0;
    acc
}

/// Removes a user-created folder from the list; `true` if it existed.
pub fn remove_folder(base: &str, account_id: &str, name: &str) -> bool {
    let mut existing = folders(base, account_id);
    let before = existing.len();
    existing.retain(|f| f != name);
    if existing.len() == before {
        return false;
    }
    let mut root = load_all(base);
    let mut arr = Value::new_array();
    for f in &existing {
        arr.push(f.as_str().into());
    }
    root.set(account_id, arr);
    let _ = anyos_std::fs::write_bytes(&path(base), root.to_json_string().as_bytes());
    true
}
