// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Common layer for the Exchange backends (EWS and Microsoft Graph).
//!
//! Both protocols implement [`Backend`]. The rest of anyMail only talks to
//! the free functions at the bottom of this file, which translate the local
//! numeric UIDs / folder names into the opaque server IDs (see
//! `storage::remote_map`).
//!
//! Local folder names follow the IMAP convention used everywhere else in
//! anyMail: `INBOX`, `Sent`, `Drafts`, `Trash`, `Spam`, `Archive`; any other
//! folder is named by its path (`Parent/Child`).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::mail::base64;
use crate::protocol::imap::SpecialUse;
use crate::storage::account::{Account, IncomingProtocol};
use crate::storage::remote_map::{self, MessageMap};

/// A folder on the server.
#[derive(Clone)]
pub struct RemoteFolder {
    /// Local name (`INBOX`, `Sent`, ... or `Parent/Child`).
    pub name: String,
    /// Opaque server id.
    pub id: String,
    pub special: SpecialUse,
    pub has_children: bool,
}

/// A message listing entry (no body).
#[derive(Clone)]
pub struct RemoteMsg {
    pub id: String,
    pub seen: bool,
    pub flagged: bool,
}

/// Operations every Exchange protocol has to provide.
pub trait Backend {
    fn list_folders(&mut self) -> Result<Vec<RemoteFolder>, String>;
    /// Newest `limit` messages of a folder (newest first) and the folder total.
    fn list_messages(&mut self, folder_id: &str, limit: u32) -> Result<(Vec<RemoteMsg>, u32), String>;
    /// Complete RFC 822 source of a message.
    fn fetch_mime(&mut self, id: &str) -> Result<Vec<u8>, String>;
    fn set_seen(&mut self, id: &str, seen: bool) -> Result<(), String>;
    fn set_flagged(&mut self, id: &str, flagged: bool) -> Result<(), String>;
    /// Move a message; returns its new id (ids change on a move).
    fn move_item(&mut self, id: &str, dest_folder_id: &str) -> Result<String, String>;
    /// Store a message in the drafts folder.
    fn save_draft(&mut self, mime: &[u8]) -> Result<(), String>;
    /// Send a message. The server files the copy in "Sent Items" itself.
    fn send(&mut self, mime: &[u8]) -> Result<(), String>;
}

/// Does `account` use one of the Exchange protocols?
pub fn is_exchange(account: &Account) -> bool {
    matches!(account.incoming_protocol, IncomingProtocol::Ews | IncomingProtocol::Graph)
}

/// Open a backend for `account`.
pub fn connect(account: &Account) -> Result<Box<dyn Backend>, String> {
    match account.incoming_protocol {
        IncomingProtocol::Graph => Ok(Box::new(super::graph::GraphBackend::new(account)?)),
        IncomingProtocol::Ews => Ok(Box::new(super::ews::EwsBackend::new(account)?)),
        _ => Err(String::from(anyos_std::i18n::t("Not an Exchange account."))),
    }
}

// ── HTTP helpers ───────────────────────────────────────────────────────────

/// `Authorization` header for `account` (OAuth bearer token or HTTP Basic).
pub fn auth_header(account: &Account) -> Result<String, String> {
    if account.is_oauth() {
        let token = crate::oauth::access_token(account)?;
        Ok(format!("Authorization: Bearer {}", token))
    } else {
        let user = if account.incoming_user.is_empty() { &account.email } else { &account.incoming_user };
        if account.incoming_pass.is_empty() {
            return Err(String::from(anyos_std::i18n::t("No password set for this account.")));
        }
        let raw = format!("{}:{}", user, account.incoming_pass);
        Ok(format!("Authorization: Basic {}", base64::encode_str(raw.as_bytes())))
    }
}

/// Perform an HTTPS request and require a 2xx answer.
pub fn http(
    method: &str,
    url: &str,
    body: &[u8],
    content_type: &str,
    headers: &str,
) -> Result<Vec<u8>, String> {
    let resp = libhttp_client::request_with_headers(url, method, body, content_type, headers);
    let status = libhttp_client::last_status();
    match resp {
        Some(data) if (200..300).contains(&status) => Ok(data),
        // Empty 2xx answers (202 Accepted, 204 No Content) can come back as `None`.
        None if (200..300).contains(&status) && libhttp_client::last_error() == 0 => Ok(Vec::new()),
        other => {
            let detail = other
                .map(|d| String::from_utf8_lossy(&d).chars().take(300).collect::<String>())
                .unwrap_or_default();
            Err(match status {
                401 | 403 => anyos_std::i18n::tf("Access denied (HTTP {}). Check the credentials or sign in again. {}", &[&status, &detail]),
                0 => String::from(anyos_std::i18n::t("Could not reach the server.")),
                _ => format!("HTTP {}: {}", status, detail),
            })
        }
    }
}

/// Percent-encode a value for use inside a URL path or query.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3 / 2);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Escape text for XML content/attributes.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

// ── Account-level operations used by the UI ────────────────────────────────

/// Check that the account can sign in and read its folders.
pub fn test(account: &Account) -> Result<(), String> {
    let mut b = connect(account)?;
    b.list_folders().map(|_| ())
}

fn folder_id_for(base: &str, account: &Account, backend: &mut Box<dyn Backend>, folder: &str) -> Result<String, String> {
    if let Some(id) = remote_map::folder_id(base, &account.id, folder) {
        return Ok(id);
    }
    // Folder table not synced yet (or folder unknown): refresh it once.
    let folders = backend.list_folders()?;
    store_folders(base, &account.id, &folders);
    remote_map::folder_id(base, &account.id, folder)
        .ok_or_else(|| anyos_std::i18n::tf("Folder {} does not exist on the server.", &[&folder]))
}

/// Persist the folder table (name -> server id).
pub fn store_folders(base: &str, account_id: &str, folders: &[RemoteFolder]) {
    let pairs: Vec<(String, String)> =
        folders.iter().map(|f| (f.name.clone(), f.id.clone())).collect();
    remote_map::save_folders(base, account_id, &pairs);
}

/// Mirror a read/flagged change to the server.
pub fn apply_flag(
    account: &Account,
    base: &str,
    uid: u32,
    flag_seen: bool,
    set: bool,
) -> Result<(), String> {
    let map = MessageMap::load(base, &account.id);
    let Some(id) = map.remote_id(uid).map(String::from) else {
        return Err(String::from(anyos_std::i18n::t("Message is not linked to a server item.")));
    };
    let mut b = connect(account)?;
    if flag_seen {
        b.set_seen(&id, set)
    } else {
        b.set_flagged(&id, set)
    }
}

/// Mirror a folder move to the server.
pub fn move_message(
    account: &Account,
    base: &str,
    uid: u32,
    to_folder: &str,
) -> Result<(), String> {
    let mut map = MessageMap::load(base, &account.id);
    let Some(id) = map.remote_id(uid).map(String::from) else {
        return Err(String::from(anyos_std::i18n::t("Message is not linked to a server item.")));
    };
    let mut b = connect(account)?;
    let dest = folder_id_for(base, account, &mut b, to_folder)?;
    let new_id = b.move_item(&id, &dest)?;
    if !new_id.is_empty() {
        map.replace(uid, &new_id);
        map.save();
    }
    Ok(())
}

/// Store a draft on the server.
pub fn save_draft(account: &Account, mime: &[u8]) -> Result<(), String> {
    connect(account)?.save_draft(mime)
}

/// Send a message through the Exchange server.
pub fn send(account: &Account, mime: &[u8]) -> Result<(), String> {
    connect(account)?.send(mime)
}

/// Reserve a UID for a message created locally (sent copy, draft). UIDs of an
/// Exchange account are unique across all folders, which keeps the server id
/// lookup unambiguous.
pub fn alloc_local_uid(base: &str, account_id: &str) -> u32 {
    let mut map = MessageMap::load(base, account_id);
    let uid = map.insert(remote_map::LOCAL_ONLY);
    map.save();
    uid
}

/// Short protocol label for the UI.
pub fn label(account: &Account) -> &'static str {
    match account.incoming_protocol {
        IncomingProtocol::Graph => "Microsoft Graph",
        IncomingProtocol::Ews => "Exchange (EWS)",
        _ => "",
    }
}
