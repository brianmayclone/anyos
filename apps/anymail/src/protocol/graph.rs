// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Microsoft Graph mail backend (REST/JSON, Exchange Online / Microsoft 365).
//!
//! Needs an OAuth2 sign-in with the scopes `Mail.ReadWrite`, `Mail.Send` and
//! `offline_access` (see `oauth::Provider::MicrosoftGraph`).
//!
//! Messages are transferred as complete RFC 822 sources (`GET .../$value`,
//! `POST /me/sendMail` with a base64 MIME body), so the local cache looks
//! exactly like the one of an IMAP account.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::Value;

use super::exchange::{auth_header, http, url_encode, Backend, RemoteFolder, RemoteMsg};
use super::imap::SpecialUse;
use crate::mail::base64;
use crate::storage::account::Account;

const BASE: &str = "https://graph.microsoft.com/v1.0/me";
/// Graph returns at most this many items per page for message listings.
const PAGE: u32 = 100;
/// How deep sub-folders are followed.
const MAX_DEPTH: u32 = 3;

/// Well-known folder name, local name, special use.
const WELL_KNOWN: [(&str, &str, SpecialUse); 6] = [
    ("inbox", "INBOX", SpecialUse::Inbox),
    ("sentitems", "Sent", SpecialUse::Sent),
    ("drafts", "Drafts", SpecialUse::Drafts),
    ("deleteditems", "Trash", SpecialUse::Trash),
    ("junkemail", "Spam", SpecialUse::Spam),
    ("archive", "Archive", SpecialUse::Archive),
];

pub struct GraphBackend {
    account: Account,
}

impl GraphBackend {
    pub fn new(account: &Account) -> Result<Self, String> {
        if account.oauth_provider != libentra::Provider::MicrosoftGraph.id() {
            return Err(anyos_std::i18n::t("Microsoft 365 requires Microsoft Entra sign-in.").into());
        }
        Ok(Self { account: account.clone() })
    }

    fn headers(&self) -> Result<String, String> {
        Ok(format!("{}\nAccept: application/json", auth_header(&self.account)?))
    }

    fn get_json(&self, url: &str) -> Result<Value, String> {
        // Pagination links originate in the response. Check before acquiring a token.
        if !url.starts_with("https://graph.microsoft.com/") || url.chars().any(char::is_control) {
            return Err(anyos_std::i18n::t("Unexpected Microsoft Graph endpoint.").into());
        }
        let body = http("GET", url, &[], "", &self.headers()?)?;
        let text = String::from_utf8_lossy(&body);
        Value::parse(&text).map_err(|_| String::from(anyos_std::i18n::t("Invalid answer from Microsoft Graph.")))
    }

    fn send_json(&self, method: &str, url: &str, json: &str) -> Result<Vec<u8>, String> {
        http(method, url, json.as_bytes(), "application/json", &self.headers()?)
    }

    /// Collect the children of `parent_id`, naming them `prefix/<name>`.
    fn collect_children(
        &self,
        parent_id: &str,
        prefix: &str,
        depth: u32,
        out: &mut Vec<RemoteFolder>,
    ) -> Result<(), String> {
        let mut url = format!(
            "{}/mailFolders/{}/childFolders?$top={}&$select=id,displayName,childFolderCount",
            BASE,
            url_encode(parent_id),
            PAGE
        );
        loop {
            let json = self.get_json(&url)?;
            if let Some(items) = json["value"].as_array() {
                for item in items {
                    let id = item["id"].as_str().unwrap_or("");
                    let name = item["displayName"].as_str().unwrap_or("");
                    if id.is_empty() || name.is_empty() {
                        continue;
                    }
                    let full = format!("{}/{}", prefix, name);
                    let children = item["childFolderCount"].as_i64().unwrap_or(0) > 0;
                    out.push(RemoteFolder {
                        name: full.clone(),
                        id: String::from(id),
                        special: SpecialUse::None,
                        has_children: children,
                    });
                    if children && depth < MAX_DEPTH {
                        let _ = self.collect_children(id, &full, depth + 1, out);
                    }
                }
            }
            match json["@odata.nextLink"].as_str() {
                Some(next) if !next.is_empty() => url = String::from(next),
                _ => break,
            }
        }
        Ok(())
    }
}

impl Backend for GraphBackend {
    fn list_folders(&mut self) -> Result<Vec<RemoteFolder>, String> {
        // Resolve the well-known folders first; they get their IMAP-style names.
        let mut out: Vec<RemoteFolder> = Vec::new();
        for (wk, local, special) in WELL_KNOWN.iter() {
            let url = format!("{}/mailFolders/{}?$select=id,childFolderCount", BASE, wk);
            match self.get_json(&url) {
                Ok(json) => {
                    if let Some(id) = json["id"].as_str() {
                        out.push(RemoteFolder {
                            name: String::from(*local),
                            id: String::from(id),
                            special: *special,
                            has_children: json["childFolderCount"].as_i64().unwrap_or(0) > 0,
                        });
                    }
                }
                // A missing well-known folder (e.g. no archive) is fine, but a
                // failure on the inbox means the sign-in or the scopes are wrong.
                Err(e) if *wk == "inbox" => return Err(e),
                Err(_) => {}
            }
        }

        // Top-level folders that are not one of the well-known ones.
        let mut url = format!(
            "{}/mailFolders?$top={}&$select=id,displayName,childFolderCount",
            BASE, PAGE
        );
        let known: Vec<String> = out.iter().map(|f| f.id.clone()).collect();
        let mut top: Vec<(String, String, bool)> = Vec::new();
        loop {
            let json = self.get_json(&url)?;
            if let Some(items) = json["value"].as_array() {
                for item in items {
                    let id = String::from(item["id"].as_str().unwrap_or(""));
                    let name = String::from(item["displayName"].as_str().unwrap_or(""));
                    let children = item["childFolderCount"].as_i64().unwrap_or(0) > 0;
                    if !id.is_empty() && !name.is_empty() {
                        top.push((id, name, children));
                    }
                }
            }
            match json["@odata.nextLink"].as_str() {
                Some(next) if !next.is_empty() => url = String::from(next),
                _ => break,
            }
        }
        for (id, name, children) in top {
            if known.contains(&id) {
                continue;
            }
            out.push(RemoteFolder {
                name: name.clone(),
                id: id.clone(),
                special: SpecialUse::None,
                has_children: children,
            });
            if children {
                let _ = self.collect_children(&id, &name, 1, &mut out);
            }
        }

        // Sub-folders of the well-known folders (INBOX/Projects, ...).
        let wk_folders: Vec<(String, String)> = out
            .iter()
            .filter(|f| f.special != SpecialUse::None && f.has_children)
            .map(|f| (f.id.clone(), f.name.clone()))
            .collect();
        for (id, name) in wk_folders {
            let _ = self.collect_children(&id, &name, 1, &mut out);
        }
        Ok(out)
    }

    fn list_messages(&mut self, folder_id: &str, limit: u32) -> Result<(Vec<RemoteMsg>, u32), String> {
        let fid = url_encode(folder_id);
        let total = self
            .get_json(&format!("{}/mailFolders/{}?$select=totalItemCount", BASE, fid))
            .ok()
            .and_then(|j| j["totalItemCount"].as_i64())
            .unwrap_or(0)
            .max(0) as u32;

        let mut out: Vec<RemoteMsg> = Vec::new();
        let mut url = format!(
            "{}/mailFolders/{}/messages?$select=id,isRead,flag&$orderby=receivedDateTime%20desc&$top={}",
            BASE,
            fid,
            limit.min(PAGE).max(1)
        );
        loop {
            let json = self.get_json(&url)?;
            if let Some(items) = json["value"].as_array() {
                for item in items {
                    let id = item["id"].as_str().unwrap_or("");
                    if id.is_empty() {
                        continue;
                    }
                    out.push(RemoteMsg {
                        id: String::from(id),
                        seen: item["isRead"].as_bool().unwrap_or(false),
                        flagged: item["flag"]["flagStatus"].as_str() == Some("flagged"),
                    });
                }
            }
            if out.len() as u32 >= limit {
                break;
            }
            match json["@odata.nextLink"].as_str() {
                Some(next) if !next.is_empty() => url = String::from(next),
                _ => break,
            }
        }
        out.truncate(limit as usize);
        Ok((out, total))
    }

    fn fetch_mime(&mut self, id: &str) -> Result<Vec<u8>, String> {
        let url = format!("{}/messages/{}/$value", BASE, url_encode(id));
        http("GET", &url, &[], "", &auth_header(&self.account)?)
    }

    fn set_seen(&mut self, id: &str, seen: bool) -> Result<(), String> {
        let url = format!("{}/messages/{}", BASE, url_encode(id));
        let body = if seen { "{\"isRead\":true}" } else { "{\"isRead\":false}" };
        self.send_json("PATCH", &url, body).map(|_| ())
    }

    fn set_flagged(&mut self, id: &str, flagged: bool) -> Result<(), String> {
        let url = format!("{}/messages/{}", BASE, url_encode(id));
        let body = if flagged {
            "{\"flag\":{\"flagStatus\":\"flagged\"}}"
        } else {
            "{\"flag\":{\"flagStatus\":\"notFlagged\"}}"
        };
        self.send_json("PATCH", &url, body).map(|_| ())
    }

    fn move_item(&mut self, id: &str, dest_folder_id: &str) -> Result<String, String> {
        let url = format!("{}/messages/{}/move", BASE, url_encode(id));
        let body = format!("{{\"destinationId\":\"{}\"}}", json_escape(dest_folder_id));
        let resp = self.send_json("POST", &url, &body)?;
        let text = String::from_utf8_lossy(&resp);
        let new_id = Value::parse(&text)
            .ok()
            .and_then(|j| j["id"].as_str().map(String::from))
            .unwrap_or_default();
        Ok(new_id)
    }

    fn save_draft(&mut self, mime: &[u8]) -> Result<(), String> {
        let url = format!("{}/messages", BASE);
        let body = base64::encode_str(mime);
        http("POST", &url, body.as_bytes(), "text/plain", &auth_header(&self.account)?).map(|_| ())
    }

    fn send(&mut self, mime: &[u8]) -> Result<(), String> {
        let url = format!("{}/sendMail", BASE);
        let body = base64::encode_str(mime);
        http("POST", &url, body.as_bytes(), "text/plain", &auth_header(&self.account)?).map(|_| ())
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
