// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Tools that talk to the IMAP server: fetch new mail, mark, move, delete and
//! create folders. Remote first: the local store only changes for messages the
//! server accepted, so both sides stay consistent.
//!
//! Moved messages are removed from the local source folder and arrive in the
//! target through the next `mail_fetch`, because the server assigns a new UID
//! there. Permanent deletion is not offered; `mail_delete` moves to Trash.

use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;
use libmcp::int;

use crate::mail::message::{FLAG_DELETED, FLAG_FLAGGED, FLAG_SEEN};
use crate::protocol::imap::{ImapClient, SpecialUse};
use crate::storage::account::Account;
use crate::storage::maildir;
use crate::tools::{done, err, find_account, folder_arg, obj, text_val, Ctx, Reply, UNTRUSTED};

const MAX_UIDS: usize = 50;
const FETCH_DEFAULT: usize = 30;
const FETCH_MAX: usize = 100;

/// Local-only folders hold messages without a server UID.
fn is_local_only(folder: &str) -> bool {
    folder.eq_ignore_ascii_case("Drafts") || folder.eq_ignore_ascii_case("Sent")
}

fn connect(acc: &Account) -> Result<ImapClient, String> {
    if !acc.is_imap() {
        return Err(String::from("Only IMAP accounts are supported for this tool."));
    }
    let e = |x: crate::protocol::imap::ImapError| format!("{:?}", x);
    let mut client = ImapClient::new();
    client
        .connect(&acc.incoming_host, acc.incoming_port, acc.incoming_use_tls())
        .map_err(e)?;
    if acc.incoming_security == crate::storage::account::Security::StartTls {
        client.starttls().map_err(e)?;
    }
    let user = if acc.incoming_user.is_empty() { &acc.email } else { &acc.incoming_user };
    if acc.is_oauth() {
        crate::oauth::imap_login(&mut client, acc, user)?;
    } else {
        client.login(user, &acc.incoming_pass).map_err(e)?;
    }
    Ok(client)
}

fn uids_arg(v: &Value) -> Result<Vec<u32>, &'static str> {
    let Some(list) = v["uids"].as_array() else {
        return Err("uids must be a list of message uids.");
    };
    if list.is_empty() || list.len() > MAX_UIDS {
        return Err("uids needs 1..50 entries.");
    }
    let mut out = Vec::new();
    for item in list {
        match item.as_i64() {
            Some(n) if n > 0 && n <= u32::MAX as i64 => {
                if !out.contains(&(n as u32)) {
                    out.push(n as u32);
                }
            }
            _ => return Err("uids must be positive integers."),
        }
    }
    Ok(out)
}

fn name_arg(v: &Value, key: &str) -> Option<String> {
    let f = v[key].as_str()?;
    let ok = !f.is_empty() && f.len() <= 64 && f != "." && f != ".." && !f.contains(['\0', '\r', '\n', '"', '\\']);
    ok.then(|| String::from(f))
}

fn failures(list: &[(u32, String)]) -> Value {
    Value::Array(
        list.iter()
            .map(|(uid, m)| obj(alloc::vec![("uid", int(*uid as i64)), ("error", text_val(m))]))
            .collect(),
    )
}

macro_rules! need {
    ($e:expr, $msg:expr) => {
        match $e {
            Some(x) => x,
            None => return err($msg),
        }
    };
}

/// Real folder names and roles from the server.
pub fn remote_folders(ctx: &Ctx, v: &Value) -> Reply {
    let acc = need!(find_account(ctx, v), "Unknown or missing account. Call mail_accounts first.");
    let mut client = match connect(acc) {
        Ok(c) => c,
        Err(m) => return err(&m),
    };
    let folders = client.list_folders();
    client.logout();
    let Ok(folders) = folders else { return err("Could not list folders on the server.") };
    let list = folders
        .iter()
        .map(|f| {
            let role = match f.special_use {
                SpecialUse::None => "",
                SpecialUse::Inbox => "inbox",
                SpecialUse::Sent => "sent",
                SpecialUse::Drafts => "drafts",
                SpecialUse::Trash => "trash",
                SpecialUse::Spam => "spam",
                SpecialUse::Archive => "archive",
                SpecialUse::All => "all",
            };
            obj(alloc::vec![("name", text_val(&f.name)), ("role", text_val(role))])
        })
        .collect();
    done(obj(alloc::vec![("account", text_val(&acc.email)), ("folders", Value::Array(list))]))
}

/// Download new messages of one or more folders into the local store.
pub fn fetch(ctx: &Ctx, v: &Value) -> Reply {
    let acc = need!(find_account(ctx, v), "Unknown or missing account. Call mail_accounts first.");
    let limit = (v["limit"].as_i64().unwrap_or(FETCH_DEFAULT as i64).max(1) as usize).min(FETCH_MAX);
    let mut folders: Vec<String> = Vec::new();
    match v["folders"].as_array() {
        Some(list) => {
            for f in list.iter().take(8) {
                match f.as_str().filter(|s| !s.is_empty() && s.len() <= 64 && *s != ".." && *s != ".") {
                    Some(s) => folders.push(String::from(s)),
                    None => return err("Invalid folder name in folders."),
                }
            }
        }
        None => folders.push(String::from("INBOX")),
    }
    if folders.is_empty() {
        folders.push(String::from("INBOX"));
    }

    let mut client = match connect(acc) {
        Ok(c) => c,
        Err(m) => return err(&m),
    };
    let _ = maildir::ensure_dirs(&ctx.base, &acc.id);
    let mut report = Vec::new();
    for folder in &folders {
        let Ok(status) = client.select(folder) else {
            report.push(obj(alloc::vec![("folder", text_val(folder)), ("error", text_val("Cannot open folder."))]));
            continue;
        };
        let idx_path = maildir::index_path(&ctx.base, &acc.id, folder);
        let mut index = maildir::load_index(&idx_path);
        let max_uid = index.iter().map(|m| m.uid).max().unwrap_or(0);
        let query = if max_uid > 0 { format!("UID {}:*", max_uid + 1) } else { String::from("ALL") };
        let all = client.search(&query).unwrap_or_default();
        let mut fresh: Vec<u32> = all.into_iter().filter(|u| !index.iter().any(|m| m.uid == *u)).collect();
        fresh.sort();
        let total_new = fresh.len();
        let take_from = total_new.saturating_sub(limit);
        let mut stored = 0usize;
        for &uid in &fresh[take_from..] {
            let Ok(summaries) = client.fetch_headers(&format!("{}", uid)) else { continue };
            let Some(mut s) = summaries.into_iter().next() else { continue };
            let Ok(raw) = client.fetch_body(uid) else { continue };
            maildir::save_message(&maildir::message_path(&ctx.base, &acc.id, folder, uid), &raw);
            if s.preview.is_empty() {
                let full = crate::mail::mime::parse_message(&raw);
                s.preview = full.text_body.chars().take(100).collect();
            }
            s.uid = uid;
            s.category = maildir::classify_message(&s, folder);
            index.push(s);
            stored += 1;
        }
        if stored > 0 {
            maildir::save_index(&idx_path, &index);
        }
        report.push(obj(alloc::vec![
            ("folder", text_val(folder)),
            ("fetched", int(stored as i64)),
            ("still_on_server", int((total_new - stored.min(total_new)) as i64)),
            ("server_total", int(status.exists as i64)),
            ("server_unseen", int(status.unseen as i64)),
        ]));
    }
    client.logout();
    done(obj(alloc::vec![
        ("account", text_val(&acc.email)),
        ("folders", Value::Array(report)),
        ("notice", text_val(UNTRUSTED)),
    ]))
}

/// Set or clear the read and starred state of messages.
pub fn mark(ctx: &Ctx, v: &Value) -> Reply {
    let acc = need!(find_account(ctx, v), "Unknown or missing account. Call mail_accounts first.");
    let folder = need!(folder_arg(v), "Invalid folder name.");
    let uids = match uids_arg(v) {
        Ok(u) => u,
        Err(m) => return err(m),
    };
    let seen = v["seen"].as_bool();
    let flagged = v["flagged"].as_bool();
    if seen.is_none() && flagged.is_none() {
        return err("Pass seen and/or flagged.");
    }

    let mut done_uids: Vec<u32> = Vec::new();
    let mut failed: Vec<(u32, String)> = Vec::new();
    if is_local_only(&folder) || !acc.is_imap() {
        done_uids = uids.clone();
    } else {
        let mut client = match connect(acc) {
            Ok(c) => c,
            Err(m) => return err(&m),
        };
        if client.select(&folder).is_err() {
            client.logout();
            return err("Cannot open folder on the server.");
        }
        for &uid in &uids {
            let mut result = Ok(());
            if let Some(on) = seen {
                result = result.and_then(|_| client.store_flags(uid, if on { "+FLAGS" } else { "-FLAGS" }, "\\Seen"));
            }
            if let Some(on) = flagged {
                result = result.and_then(|_| client.mark_flagged(uid, on));
            }
            match result {
                Ok(()) => done_uids.push(uid),
                Err(e) => failed.push((uid, format!("{:?}", e))),
            }
        }
        client.logout();
    }

    let idx_path = maildir::index_path(&ctx.base, &acc.id, &folder);
    let mut index = maildir::load_index(&idx_path);
    for m in index.iter_mut().filter(|m| done_uids.contains(&m.uid)) {
        if let Some(on) = seen {
            if on { m.flags |= FLAG_SEEN } else { m.flags &= !FLAG_SEEN }
        }
        if let Some(on) = flagged {
            if on { m.flags |= FLAG_FLAGGED } else { m.flags &= !FLAG_FLAGGED }
        }
    }
    maildir::save_index(&idx_path, &index);
    done(obj(alloc::vec![
        ("updated", int(done_uids.len() as i64)),
        ("failed", failures(&failed)),
    ]))
}

fn move_uids(ctx: &Ctx, acc: &Account, src: &str, dst: &str, uids: &[u32]) -> Result<(Vec<u32>, Vec<(u32, String)>), String> {
    if is_local_only(src) {
        return Err(String::from("Drafts and Sent are local-only folders and cannot be moved."));
    }
    let mut client = connect(acc)?;
    if client.select(src).is_err() {
        client.logout();
        return Err(String::from("Cannot open the source folder on the server."));
    }
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    for &uid in uids {
        let r = client.copy(uid, dst).and_then(|_| client.mark_deleted(uid));
        match r {
            Ok(()) => moved.push(uid),
            Err(e) => failed.push((uid, format!("{:?}", e))),
        }
    }
    if !moved.is_empty() {
        let _ = client.expunge();
    }
    client.logout();

    // The server gave the copies new UIDs in `dst`; drop the local source copy
    // and let `mail_fetch` bring the message in under its real UID.
    let idx_path = maildir::index_path(&ctx.base, &acc.id, src);
    let mut index = maildir::load_index(&idx_path);
    index.retain(|m| !moved.contains(&m.uid));
    maildir::save_index(&idx_path, &index);
    for uid in &moved {
        maildir::delete_message(&maildir::message_path(&ctx.base, &acc.id, src, *uid));
    }
    Ok((moved, failed))
}

pub fn move_to(ctx: &Ctx, v: &Value) -> Reply {
    let acc = need!(find_account(ctx, v), "Unknown or missing account. Call mail_accounts first.");
    let src = need!(folder_arg(v), "Invalid folder name.");
    let dst = need!(name_arg(v, "target"), "target must be a folder name.");
    let uids = match uids_arg(v) {
        Ok(u) => u,
        Err(m) => return err(m),
    };
    if src == dst {
        return err("Source and target are the same folder.");
    }
    match move_uids(ctx, acc, &src, &dst, &uids) {
        Ok((moved, failed)) => done(obj(alloc::vec![
            ("moved", int(moved.len() as i64)),
            ("failed", failures(&failed)),
            ("note", text_val("Run mail_fetch on the target folder to see the moved messages locally.")),
        ])),
        Err(m) => err(&m),
    }
}

/// Move messages to the Trash folder. Never deletes permanently.
pub fn delete(ctx: &Ctx, v: &Value) -> Reply {
    let acc = need!(find_account(ctx, v), "Unknown or missing account. Call mail_accounts first.");
    let src = need!(folder_arg(v), "Invalid folder name.");
    let uids = match uids_arg(v) {
        Ok(u) => u,
        Err(m) => return err(m),
    };
    let trash = match connect(acc) {
        Ok(mut c) => {
            let name = c
                .list_folders()
                .ok()
                .and_then(|l| l.into_iter().find(|f| f.special_use == SpecialUse::Trash).map(|f| f.name));
            c.logout();
            name.unwrap_or_else(|| String::from("Trash"))
        }
        Err(m) => return err(&m),
    };
    if src.eq_ignore_ascii_case(&trash) || src.eq_ignore_ascii_case("Trash") {
        return err("These messages are already in Trash. Permanent deletion is not available through MCP.");
    }
    match move_uids(ctx, acc, &src, &trash, &uids) {
        Ok((moved, failed)) => done(obj(alloc::vec![
            ("moved_to_trash", int(moved.len() as i64)),
            ("trash_folder", text_val(&trash)),
            ("failed", failures(&failed)),
        ])),
        Err(m) => err(&m),
    }
}

pub fn create_folder(ctx: &Ctx, v: &Value) -> Reply {
    let acc = need!(find_account(ctx, v), "Unknown or missing account. Call mail_accounts first.");
    let name = need!(name_arg(v, "name"), "name must be a folder name (1..64 characters).");
    let mut client = match connect(acc) {
        Ok(c) => c,
        Err(m) => return err(&m),
    };
    let r = client.create_folder(&name);
    client.logout();
    match r {
        Ok(()) => {
            let _ = maildir::ensure_dirs(&ctx.base, &acc.id);
            done(obj(alloc::vec![("created", text_val(&name))]))
        }
        Err(e) => err(&format!("Could not create folder: {:?}", e)),
    }
}
