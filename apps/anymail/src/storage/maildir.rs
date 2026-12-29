// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Local mail storage with libdb-backed indexes and message bodies.
//!
//! Directory structure:
//!   $HOME/.anymail/accounts/<id>/mailindex.db
//!   $HOME/.anymail/accounts/<id>/<folder>/index.json   (legacy import only)

use crate::mail::base64;
use crate::mail::message::{FullMessage, MessageSummary};
use crate::mail::rfc2822::EmailAddress;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::Value;
use libdb_client::Database;

const MAX_DB_TEXT: usize = 240;
const MESSAGE_CHUNK_SIZE: usize = 3000;

/// Collapse repeated slashes and a trailing slash (`//.anymail` -> `/.anymail`).
/// The home directory of the administrator is `/`, which otherwise produces
/// `//.anymail`.
pub fn normalize_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut prev_slash = false;
    for c in path.chars() {
        if c == '/' {
            if prev_slash {
                continue;
            }
            prev_slash = true;
        } else {
            prev_slash = false;
        }
        out.push(c);
    }
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

pub fn prepare_base_dir(preferred: Option<&str>, fallback: &str) -> Option<String> {
    let preferred = preferred.map(normalize_path);
    let preferred = preferred.as_deref();
    let fallback = normalize_path(fallback);
    let fallback = fallback.as_str();
    let mut candidates = Vec::new();
    if let Some(path) = preferred {
        if !path.is_empty() {
            candidates.push(String::from(path));
        }
    }
    if candidates.iter().all(|path| path != fallback) {
        candidates.push(String::from(fallback));
    }
    if let Some(folder) = anyos_std::user_dirs::private_temp() {
        candidates.push(alloc::format!("{folder}/.anymail"));
    }

    for candidate in candidates {
        if validate_base_dir(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Ensure the directory structure exists for an account.
pub fn ensure_dirs(base: &str, account_id: &str) -> bool {
    if !validate_base_dir(base) {
        return false;
    }

    let acct_dir = alloc::format!("{}/accounts/{}", base, account_id);
    if !mkdir_recursive(&acct_dir) {
        return false;
    }

    validate_db(base, account_id)
}

/// Get the path for a folder's index file.
pub fn index_path(base: &str, account_id: &str, folder: &str) -> String {
    alloc::format!(
        "{}/accounts/{}/{}/index.json",
        base,
        account_id,
        sanitize_folder(folder)
    )
}

/// Get the path for a message's .eml file.
pub fn message_path(base: &str, account_id: &str, folder: &str, uid: u32) -> String {
    alloc::format!(
        "{}/accounts/{}/{}/messages/{}.eml",
        base,
        account_id,
        sanitize_folder(folder),
        uid
    )
}

/// Load the message index for a folder.
pub fn load_index(path: &str) -> Vec<MessageSummary> {
    let (base, account_id, folder) = match parse_index_path(path) {
        Some(parts) => parts,
        None => return load_legacy_index_json(path),
    };

    let Some(db) = open_db(base, account_id) else {
        return load_legacy_index_json(path);
    };

    if is_folder_empty(&db, folder) {
        let legacy = load_legacy_index_json(path);
        if !legacy.is_empty() {
            // Keep the JSON authoritative if even one row cannot be imported.
            let imported = message_transaction(&db, || {
                legacy.iter().all(|msg| insert_summary(&db, folder, msg).is_ok())
            });
            if imported {
                let migrated = alloc::format!("{}.migrated", path);
                let _ = anyos_std::fs::rename(path, &migrated);
            }
            return legacy;
        }
    }

    let sql = alloc::format!(
        "SELECT uid, message_id, from_name, from_addr, subject, date, size FROM msg_head WHERE folder = {}",
        sql_text(folder)
    );
    let Ok(head_rows) = db.query(&sql) else {
        return Vec::new();
    };

    let mut messages = Vec::new();
    for row in 0..head_rows.row_count() {
        let mut msg = MessageSummary::new();
        msg.uid = head_rows.get_int(row, 0).unwrap_or(0).max(0) as u32;
        msg.message_id = head_rows.get_text(row, 1).unwrap_or_default();
        msg.from = EmailAddress::with_name(
            &head_rows.get_text(row, 2).unwrap_or_default(),
            &head_rows.get_text(row, 3).unwrap_or_default(),
        );
        msg.subject = head_rows.get_text(row, 4).unwrap_or_default();
        msg.date = head_rows.get_text(row, 5).unwrap_or_default();
        msg.size = head_rows.get_int(row, 6).unwrap_or(0).max(0) as u64;
        messages.push(msg);
    }

    let meta_sql = alloc::format!(
        "SELECT uid, flags, in_reply_to, references_hdr, preview, category, to_list FROM msg_meta WHERE folder = {}",
        sql_text(folder)
    );
    if let Ok(meta_rows) = db.query(&meta_sql) {
        for row in 0..meta_rows.row_count() {
            let uid = meta_rows.get_int(row, 0).unwrap_or(0).max(0) as u32;
            if let Some(msg) = messages.iter_mut().find(|m| m.uid == uid) {
                msg.flags = meta_rows.get_int(row, 1).unwrap_or(0).max(0) as u32;
                msg.in_reply_to = meta_rows.get_text(row, 2).unwrap_or_default();
                msg.references = meta_rows.get_text(row, 3).unwrap_or_default();
                msg.preview = meta_rows.get_text(row, 4).unwrap_or_default();
                msg.category = meta_rows.get_text(row, 5).unwrap_or_default();
                msg.to = deserialize_addresses(&meta_rows.get_text(row, 6).unwrap_or_default());
            }
        }
    }

    for msg in &mut messages {
        if msg.category.is_empty() {
            msg.category = classify_message(msg, folder);
        }
    }

    messages.sort_by_cached_key(|m| (core::cmp::Reverse(crate::mail::rfc2822::sort_key(&m.date)), core::cmp::Reverse(m.uid)));
    messages
}

/// Insert the head and meta rows of one message.
fn insert_summary(db: &Database, folder: &str, msg: &MessageSummary) -> Result<(), String> {
    let category = if msg.category.is_empty() {
        classify_message(msg, folder)
    } else {
        truncate_text(&msg.category)
    };
    let head_sql = alloc::format!(
        "INSERT INTO msg_head (folder, uid, message_id, from_name, from_addr, subject, date, size) VALUES ({}, {}, {}, {}, {}, {}, {}, {})",
        sql_text(folder),
        msg.uid,
        sql_text(&msg.message_id),
        sql_text(&msg.from.name),
        sql_text(&msg.from.address),
        sql_text(&msg.subject),
        sql_text(&msg.date),
        msg.size as u64
    );
    db.exec(&head_sql)?;

    let meta_sql = alloc::format!(
        "INSERT INTO msg_meta (folder, uid, flags, in_reply_to, references_hdr, preview, category, to_list) VALUES ({}, {}, {}, {}, {}, {}, {}, {})",
        sql_text(folder),
        msg.uid,
        msg.flags as u32,
        sql_text(&msg.in_reply_to),
        sql_text(&msg.references),
        sql_text(&msg.preview),
        sql_text(&category),
        sql_text(&serialize_addresses(&msg.to))
    );
    db.exec(&meta_sql)?;
    Ok(())
}

/// Add messages to the index of a folder without rewriting the rest.
/// The caller makes sure none of the UIDs is stored yet.
pub fn append_index(path: &str, messages: &[MessageSummary]) -> bool {
    messages.is_empty() || write_index(path, messages, false)
}

/// UIDs of a folder whose body is stored locally (sorted).
pub fn cached_body_uids(base: &str, account_id: &str, folder: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let Some(db) = open_db(base, account_id) else { return out };
    let sql = alloc::format!(
        "SELECT uid FROM msg_body_chunk WHERE folder = {} AND chunk_idx = 0",
        sql_text(folder)
    );
    if let Ok(rows) = db.query(&sql) {
        for r in 0..rows.row_count() {
            out.push(rows.get_int(r, 0).unwrap_or(0).max(0) as u32);
        }
    }
    out.sort_unstable();
    out
}

/// Store the list preview of a message (known once its body was read).
pub fn update_preview(base: &str, account_id: &str, folder: &str, uid: u32, preview: &str) {
    let Some(db) = open_db(base, account_id) else { return };
    let _ = db.exec(&alloc::format!(
        "UPDATE msg_meta SET preview = {} WHERE folder = {} AND uid = {}",
        sql_text(preview),
        sql_text(folder),
        uid
    ));
}

/// A user may have changed read or star flags since the header fetch.
/// Match the previous flags in the write and retry once with the current row.
pub fn update_attachment_flag(
    base: &str,
    account_id: &str,
    folder: &str,
    row: &MessageSummary,
    full: &FullMessage,
) -> bool {
    let Some(db) = open_db(base, account_id) else { return false };
    let key = alloc::format!("folder = {} AND uid = {}", sql_text(folder), row.uid);
    let write = |flags| {
        let next = full.body_flags(flags);
        db.exec(&alloc::format!(
            "UPDATE msg_meta SET flags = {} WHERE {} AND flags = {}", next, key, flags
        ))
    };
    match write(row.flags) {
        Ok(0) => {}
        Ok(_) => return true,
        Err(_) => return false,
    }
    let Ok(rows) = db.query(&alloc::format!("SELECT flags FROM msg_meta WHERE {}", key)) else {
        return false;
    };
    if rows.row_count() != 1 { return false; }
    let Some(flags) = rows.get_int(0, 0).and_then(|v| u32::try_from(v).ok()) else {
        return false;
    };
    flags == full.body_flags(flags) || matches!(write(flags), Ok(n) if n > 0)
}

/// Replace or remove one previously verified draft. Keep its index and
/// body in one transaction, including when a write fails halfway through.
pub fn change_draft(
    base: &str, account: &str, uid: u32, replacement: Option<(&MessageSummary, &[u8])>,
) -> bool {
    if replacement.is_some_and(|(row, raw)| row.uid != uid || raw.is_empty()) {
        return false;
    }
    let Some(db) = open_db(base, account) else { return false };
    let folder = "Drafts";
    let key = alloc::format!("folder = {} AND uid = {}", sql_text(folder), uid);
    let remove = |table| db.exec(&alloc::format!("DELETE FROM {} WHERE {}", table, key));
    let ok = message_transaction(&db, || {
        matches!(remove("msg_head"), Ok(1))
            && matches!(remove("msg_meta"), Ok(1))
            && remove("msg_body").is_ok()
            && remove("msg_body_chunk").is_ok()
            && match replacement {
                Some((row, raw)) => stage_message(&db, folder, row, raw),
                None => true,
            }
    });
    if !ok { return false; }
    let _ = anyos_std::fs::unlink(&message_path(base, account, folder, uid));
    true
}

/// Keep the summary and body together even if only one INSERT fails.
fn message_transaction(db: &Database, write: impl FnOnce() -> bool) -> bool {
    if db.exec("BEGIN").is_err() { return false; }
    if !write() || db.exec("COMMIT").is_err() {
        let _ = db.exec("ROLLBACK");
        return false;
    }
    true
}

fn stage_message(db: &Database, folder: &str, row: &MessageSummary, raw: &[u8]) -> bool {
    let encoded = base64::encode_str(raw);
    insert_summary(db, folder, row).is_ok()
        && stage_verified_chunks(db, folder, row.uid, &encoded)
}

/// Save the message index for a folder.
pub fn save_index(path: &str, messages: &[MessageSummary]) -> bool {
    write_index(path, messages, true)
}

fn write_index(path: &str, messages: &[MessageSummary], replace: bool) -> bool {
    let Some((base, account_id, folder)) = parse_index_path(path) else { return false };
    let Some(db) = open_db(base, account_id) else { return false };
    let saved = message_transaction(&db, || {
        if replace {
            for table in ["msg_head", "msg_meta"] {
                let sql = alloc::format!("DELETE FROM {table} WHERE folder = {}", sql_text(folder));
                if db.exec(&sql).is_err() { return false; }
            }
        }
        messages.iter().all(|msg| insert_summary(&db, folder, msg).is_ok())
    });
    if !saved {
        crate::applog::error("", "Mail index: failed to store message list");
    }
    saved
}

/// Save a raw message to disk.
pub fn save_message(path: &str, data: &[u8]) {
    if let Some((base, account_id, folder, uid)) = parse_message_path(path) {
        if let Some(db) = open_db(base, account_id) {
            let encoded = base64::encode_str(data);
            if store_message_chunks(&db, folder, uid, &encoded) {
                if path_exists(path) {
                    let _ = anyos_std::fs::unlink(path);
                }
                return;
            }
        }
    }

    if let Some(parent) = parent_dir(path) {
        let _ = mkdir_recursive(parent);
    }
    let _ = anyos_std::fs::write_bytes(path, data);
}

/// Load a raw message from disk.
pub fn load_message(path: &str) -> Option<Vec<u8>> {
    if let Some((base, account_id, folder, uid)) = parse_message_path(path) {
        if let Some(db) = open_db(base, account_id) {
            if let Some(encoded) = load_message_chunks(&db, folder, uid) {
                return Some(base64::decode_str(&encoded));
            }
            if let Some(encoded) = load_legacy_db_message(&db, folder, uid) {
                // Retire only the exact source we read. A failed conversion must
                // leave no partial chunks that would shadow it on the next open.
                let imported = message_transaction(&db, || {
                    rows_free(&db, folder, uid, &["msg_body_chunk"])
                        && stage_verified_chunks(&db, folder, uid, &encoded)
                        && matches!(db.exec(&alloc::format!(
                            "DELETE FROM msg_body WHERE folder = {} AND uid = {} AND raw_message = {}",
                            sql_text(folder), uid, sql_text_unbounded(&encoded)
                        )), Ok(1))
                });
                if !imported {
                    crate::applog::error("", "Mail index: legacy message conversion failed");
                }
                return Some(base64::decode_str(&encoded));
            }

            // A failed lookup does not prove that the database slot is free.
            // Never write the fallback bytes back over their only source.
            let raw = anyos_std::fs::read_to_vec(path).ok()?;
            let encoded = base64::encode_str(&raw);
            let imported = message_transaction(&db, || {
                rows_free(&db, folder, uid, &["msg_body", "msg_body_chunk"])
                    && stage_verified_chunks(&db, folder, uid, &encoded)
            });
            if imported {
                let _ = anyos_std::fs::unlink(path);
            }
            return Some(raw);
        }
    }
    anyos_std::fs::read_to_vec(path).ok()
}

/// Delete a message file from disk.
pub fn delete_message(path: &str) {
    if let Some((base, account_id, folder, uid)) = parse_message_path(path) {
        if let Some(db) = open_db(base, account_id) {
            let _ = db.exec(&alloc::format!(
                "DELETE FROM msg_body WHERE folder = {} AND uid = {}",
                sql_text(folder),
                uid
            ));
            let _ = db.exec(&alloc::format!(
                "DELETE FROM msg_body_chunk WHERE folder = {} AND uid = {}",
                sql_text(folder),
                uid
            ));
            let _ = db.flush();
        }
    }
    anyos_std::fs::unlink(path);
}

/// Result of [`prune_bodies`].
pub struct PruneReport {
    pub removed: u32,
    pub freed_bytes: u64,
    /// Bytes of cached bodies that remain.
    pub kept_bytes: u64,
}

/// Remove cached message bodies (the list entries stay; bodies are fetched
/// again on demand). Bodies older than `cutoff` (`YYYY-MM-DD`) go first,
/// then the oldest ones until at most `max_bytes` remain (0 = no limit).
/// `Drafts` and `Sent` are never touched.
pub fn prune_bodies(base: &str, account_id: &str, max_bytes: u64, cutoff: Option<&str>) -> PruneReport {
    let mut rep = PruneReport { removed: 0, freed_bytes: 0, kept_bytes: 0 };
    let Some(db) = open_db(base, account_id) else { return rep };
    let Ok(cached) = db.query("SELECT folder, uid FROM msg_body_chunk WHERE chunk_idx = 0") else {
        return rep;
    };
    let mut have: Vec<(String, u32)> = Vec::new();
    for r in 0..cached.row_count() {
        have.push((
            cached.get_text(r, 0).unwrap_or_default(),
            cached.get_int(r, 1).unwrap_or(0).max(0) as u32,
        ));
    }
    let Ok(heads) = db.query("SELECT folder, uid, size, date FROM msg_head") else {
        return rep;
    };
    // (date, folder, uid, size) of cached bodies
    let mut list: Vec<(String, String, u32, u64)> = Vec::new();
    for r in 0..heads.row_count() {
        let folder = heads.get_text(r, 0).unwrap_or_default();
        let uid = heads.get_int(r, 1).unwrap_or(0).max(0) as u32;
        if folder == "Drafts" || folder == "Sent" || !have.iter().any(|(f, u)| *f == folder && *u == uid) {
            continue;
        }
        let size = heads.get_int(r, 2).unwrap_or(0).max(0) as u64;
        list.push((heads.get_text(r, 3).unwrap_or_default(), folder, uid, size.max(1)));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    let mut total: u64 = list.iter().map(|e| e.3).sum();
    for (date, folder, uid, size) in &list {
        let too_old = cutoff.map_or(false, |c| date.as_str() < c);
        let too_big = max_bytes > 0 && total > max_bytes;
        if !too_old && !too_big {
            if max_bytes == 0 {
                break;
            }
            continue;
        }
        let _ = db.exec(&alloc::format!(
            "DELETE FROM msg_body_chunk WHERE folder = {} AND uid = {}",
            sql_text(folder),
            uid
        ));
        let _ = db.exec(&alloc::format!(
            "DELETE FROM msg_body WHERE folder = {} AND uid = {}",
            sql_text(folder),
            uid
        ));
        total = total.saturating_sub(*size);
        rep.removed += 1;
        rep.freed_bytes += *size;
    }
    if rep.removed > 0 {
        let _ = db.flush();
    }
    rep.kept_bytes = total;
    rep
}

/// `date` (`YYYY-MM-DD...`) moved back by `days`; None if unparsable.
pub fn date_minus_days(date: &str, days: u32) -> Option<String> {
    let y: i64 = date.get(0..4)?.parse().ok()?;
    let m: i64 = date.get(5..7)?.parse().ok()?;
    let d: i64 = date.get(8..10)?.parse().ok()?;
    // days since civil epoch (Howard Hinnant)
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let z = era * 146097 + doe - 719468 - days as i64;
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut yr = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dd = doy - (153 * mp + 2) / 5 + 1;
    let mm = if mp < 10 { mp + 3 } else { mp - 9 };
    if mm <= 2 {
        yr += 1;
    }
    Some(alloc::format!("{:04}-{:02}-{:02}", yr, mm, dd))
}

/// UIDs are folder-local. Check all representations, including a partial
/// download without a header. Never treat a failed lookup as an empty slot.
pub fn move_target_free(base: &str, account: &str, from: &str, to: &str, uid: u32) -> bool {
    let source = sanitize_folder(from);
    let target = sanitize_folder(to);
    if source.eq_ignore_ascii_case(&target) || sql_text(&source) == sql_text(&target) {
        return false;
    }
    open_db(base, account).is_some_and(|db| slot_free(&db, base, account, to, uid))
}

fn slot_free(db: &Database, base: &str, account: &str, to: &str, uid: u32) -> bool {
    // A legacy index must be imported before we can safely append a row.
    for path in [index_path(base, account, to), message_path(base, account, to, uid)] {
        if !matches!(anyos_std::fs::lstat_result(&path, &mut [0; 7]), Err(anyos_std::error::Error::NotFound)) {
            return false;
        }
    }
    rows_free(db, &sanitize_folder(to), uid, &["msg_head", "msg_meta", "msg_body", "msg_body_chunk"])
}

fn rows_free(db: &Database, folder: &str, uid: u32, tables: &[&str]) -> bool {
    for table in tables {
        let sql = alloc::format!(
            "SELECT uid FROM {} WHERE folder = {} AND uid = {} LIMIT 1",
            table, sql_text(folder), uid
        );
        if !db.query(&sql).is_ok_and(|rows| rows.row_count() == 0) {
            return false;
        }
    }
    true
}

/// Insert a local rule copy without replacing any existing rows or files.
/// A failed target write must stop the caller before it deletes the source.
pub fn copy_to_new_slot(
    base: &str, account: &str, to: &str, msg: MessageSummary, raw: &[u8],
) -> Option<MessageSummary> {
    save_new_message(base, account, to, msg, raw, None)
}

/// Exchange assigns local IDs across folders. Other accounts allocate a
/// folder-local ID. In both cases an existing body owns its slot.
pub fn save_new_message(
    base: &str, account: &str, to: &str, msg: MessageSummary, raw: &[u8], assigned: Option<u32>,
) -> Option<MessageSummary> {
    insert_new_message(base, account, to, msg, raw, assigned, false)
}

/// The POP3 inbox stores a stable server UIDL in the message ID field.
pub fn save_inbox_once(
    base: &str, account: &str, msg: MessageSummary, raw: &[u8],
) -> Option<MessageSummary> {
    insert_new_message(base, account, "INBOX", msg, raw, None, true)
}

fn insert_new_message(
    base: &str, account: &str, to: &str, mut msg: MessageSummary, raw: &[u8],
    assigned: Option<u32>, unique_id: bool,
) -> Option<MessageSummary> {
    let index = index_path(base, account, to);
    if path_exists(&index) {
        // Preserve the normal index migration before choosing the next UID.
        let _ = load_index(&index);
    }
    let db = open_db(base, account)?;
    let folder = sanitize_folder(to);
    msg.uid = match assigned {
        Some(0) => return None,
        Some(uid) => uid,
        None => {
            let rows = db.query(&alloc::format!(
                "SELECT uid FROM msg_head WHERE folder = {} ORDER BY uid DESC LIMIT 1",
                sql_text(&folder)
            )).ok()?;
            let last = if rows.row_count() == 0 { 0 } else { u32::try_from(rows.get_int(0, 0)?).ok()? };
            last.checked_add(1)?
        }
    };
    if !slot_free(&db, base, account, to, msg.uid) {
        return None;
    }
    msg.category = classify_message(&msg, to);
    message_transaction(&db, || {
        if unique_id {
            let sql = alloc::format!(
                "SELECT message_id FROM msg_head WHERE folder = {} AND message_id = {}",
                sql_text(&folder), sql_text(&msg.message_id)
            );
            // libdb matches text without ASCII case. POP3 UIDLs are case-sensitive.
            let Ok(rows) = db.query(&sql) else { return false };
            for i in 0..rows.row_count() {
                let Some(id) = rows.get_text_small(i, 0) else { return false };
                if id == msg.message_id { return false; }
            }
        }
        stage_message(&db, &folder, &msg, raw)
    }).then_some(msg)
}

/// Recheck after remote work. Only the caller removes the source index row.
pub fn move_to_free_slot(
    base: &str, account: &str, from: &str, to: &str, msg: &MessageSummary,
) -> bool {
    if !move_target_free(base, account, from, to, msg.uid) {
        return false;
    }
    let old_path = message_path(base, account, from, msg.uid);
    let new_path = message_path(base, account, to, msg.uid);
    let legacy = match anyos_std::fs::lstat_result(&old_path, &mut [0; 7]) {
        Ok(_) => true,
        Err(anyos_std::error::Error::NotFound) => false,
        Err(_) => return false,
    };
    if legacy && !parent_dir(&new_path).is_some_and(mkdir_recursive) {
        return false;
    }
    let Some(db) = open_db(base, account) else { return false };
    let target = sanitize_folder(to);
    let mut row = msg.clone();
    row.category = classify_message(&row, to);
    if insert_summary(&db, &target, &row).is_err()
        || move_body_rows(&db, &sanitize_folder(from), &target, row.uid).is_err()
    {
        return false;
    }
    !legacy || anyos_std::fs::rename(&old_path, &new_path) == 0
}

fn move_body_rows(db: &Database, from: &str, to: &str, uid: u32) -> Result<(), String> {
    for table in ["msg_body", "msg_body_chunk"] {
        db.exec(&alloc::format!(
            "UPDATE {} SET folder = {} WHERE folder = {} AND uid = {}",
            table, sql_text(to), sql_text(from), uid
        ))?;
    }
    db.flush()
}

pub fn search_messages(
    base: &str,
    account_id: &str,
    folder: Option<&str>,
    query: &str,
) -> Vec<MessageSummary> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let Some(db) = open_db(base, account_id) else {
        return Vec::new();
    };

    let needle = sql_like_pattern(trimmed);
    let folder_filter = if let Some(folder) = folder {
        alloc::format!(" AND folder = {}", sql_text(folder))
    } else {
        String::new()
    };

    let head_sql = alloc::format!(
        "SELECT uid, folder, message_id, from_name, from_addr, subject, date, size FROM msg_head WHERE (subject LIKE {} OR from_name LIKE {} OR from_addr LIKE {}){}",
        needle, needle, needle, folder_filter
    );
    let meta_sql = alloc::format!(
        "SELECT uid, folder, flags, in_reply_to, references_hdr, preview, category, to_list FROM msg_meta WHERE (preview LIKE {} OR references_hdr LIKE {} OR to_list LIKE {}){}",
        needle, needle, needle, folder_filter
    );

    let mut messages = Vec::new();
    if let Ok(head_rows) = db.query(&head_sql) {
        for row in 0..head_rows.row_count() {
            let mut msg = MessageSummary::new();
            let folder_name = head_rows.get_text(row, 1).unwrap_or_default();
            msg.uid = head_rows.get_int(row, 0).unwrap_or(0).max(0) as u32;
            msg.message_id = head_rows.get_text(row, 2).unwrap_or_default();
            msg.from = EmailAddress::with_name(
                &head_rows.get_text(row, 3).unwrap_or_default(),
                &head_rows.get_text(row, 4).unwrap_or_default(),
            );
            msg.subject = head_rows.get_text(row, 5).unwrap_or_default();
            msg.date = head_rows.get_text(row, 6).unwrap_or_default();
            msg.size = head_rows.get_int(row, 7).unwrap_or(0).max(0) as u64;
            msg.category = classify_message(&msg, &folder_name);
            messages.push(msg);
        }
    }

    if let Ok(meta_rows) = db.query(&meta_sql) {
        for row in 0..meta_rows.row_count() {
            let uid = meta_rows.get_int(row, 0).unwrap_or(0).max(0) as u32;
            let folder_name = meta_rows.get_text(row, 1).unwrap_or_default();
            if let Some(msg) = messages.iter_mut().find(|m| m.uid == uid) {
                msg.flags = meta_rows.get_int(row, 2).unwrap_or(0).max(0) as u32;
                msg.in_reply_to = meta_rows.get_text(row, 3).unwrap_or_default();
                msg.references = meta_rows.get_text(row, 4).unwrap_or_default();
                msg.preview = meta_rows.get_text(row, 5).unwrap_or_default();
                msg.category = meta_rows
                    .get_text(row, 6)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| classify_message(msg, &folder_name));
                msg.to = deserialize_addresses(&meta_rows.get_text(row, 7).unwrap_or_default());
            }
        }
    }

    messages.sort_by_cached_key(|m| (core::cmp::Reverse(crate::mail::rfc2822::sort_key(&m.date)), core::cmp::Reverse(m.uid)));
    messages
}

pub fn classify_message(message: &MessageSummary, folder: &str) -> String {
    let folder_upper = to_upper(folder);
    if folder_upper == "SPAM" || message.is_junk() {
        return String::from("Junk");
    }
    if folder_upper == "TRASH" {
        return String::from("Trash");
    }
    if folder_upper == "SENT" {
        return String::from("Sent");
    }
    if folder_upper == "DRAFTS" {
        return String::from("Drafts");
    }
    if folder_upper == "ARCHIVE" {
        return String::from("Archive");
    }

    let mut haystack = to_lower(&message.subject);
    haystack.push(' ');
    haystack.push_str(&to_lower(&message.preview));
    haystack.push(' ');
    haystack.push_str(&to_lower(&message.from.address));
    haystack.push(' ');
    haystack.push_str(&to_lower(&message.from.name));

    if contains_any(
        &haystack,
        &[
            "invoice",
            "receipt",
            "payment",
            "order",
            "shipment",
            "tracking",
            "renewal",
            "refund",
            "subscription",
            "statement",
            "bill",
        ],
    ) {
        return String::from("Transactions");
    }
    if contains_any(
        &haystack,
        &[
            "newsletter",
            "sale",
            "discount",
            "offer",
            "promo",
            "deal",
            "coupon",
            "marketing",
            "launch",
            "shop now",
        ],
    ) {
        return String::from("Promotions");
    }
    if contains_any(
        &haystack,
        &[
            "update",
            "digest",
            "notification",
            "alert",
            "summary",
            "activity",
            "news",
            "security",
            "password",
            "sign-in",
            "signin",
        ],
    ) {
        return String::from("Updates");
    }
    String::from("Primary")
}

/// Sanitize folder name for use as directory name (replace / with _).
fn sanitize_folder(folder: &str) -> String {
    let mut s = String::with_capacity(folder.len());
    for c in folder.chars() {
        match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => s.push('_'),
            _ => s.push(c),
        }
    }
    s
}

fn open_db(base: &str, account_id: &str) -> Option<Database> {
    if !libdb_client::init() {
        crate::applog::error("", "Mail index: libdb could not be loaded");
        return None;
    }
    if !validate_base_dir(base) {
        crate::applog::error("", &alloc::format!("Mail index: storage folder {} is not writable", base));
        return None;
    }
    let path = normalize_path(&alloc::format!("{}/accounts/{}/mailindex.db", base, account_id));
    if let Some(parent) = parent_dir(&path) {
        if !mkdir_recursive(parent) {
            crate::applog::error("", &alloc::format!("Mail index: cannot create {}", parent));
            return None;
        }
    }
    // A transient open error is not evidence of corruption. Local accounts
    // may have no remote copy, so never unlink or truncate an existing index.
    let Some(db) = Database::open(&path) else {
        let reason = Database::last_open_error();
        crate::applog::error("", &alloc::format!("Mail index: open failed: {}", reason));
        anyos_std::println!("anyMail: index open failed: {}", reason);
        return None;
    };
    if let Err(e) = create_schema(&db) {
        crate::applog::error("", &alloc::format!("Mail index: schema setup failed: {}", e));
        return None;
    }
    Some(db)
}

fn create_schema(db: &Database) -> Result<(), String> {
    exec_schema(
        db,
        "CREATE TABLE msg_head (folder TEXT, uid INTEGER, message_id TEXT, from_name TEXT, from_addr TEXT, subject TEXT, date TEXT, size INTEGER)",
    )?;
    exec_schema(
        db,
        "CREATE TABLE msg_meta (folder TEXT, uid INTEGER, flags INTEGER, in_reply_to TEXT, references_hdr TEXT, preview TEXT, category TEXT, to_list TEXT)",
    )?;
    exec_schema(
        db,
        "CREATE TABLE msg_body (folder TEXT, uid INTEGER, raw_message TEXT)",
    )?;
    exec_schema(
        db,
        "CREATE TABLE msg_body_chunk (folder TEXT, uid INTEGER, chunk_idx INTEGER, raw_chunk TEXT)",
    )?;
    Ok(())
}

fn exec_schema(db: &Database, sql: &str) -> Result<(), String> {
    match db.exec(sql) {
        Ok(_) => Ok(()),
        Err(err) if err.contains("already exists") => Ok(()),
        Err(err) => Err(err),
    }
}

fn validate_base_dir(base: &str) -> bool {
    if base.is_empty() {
        return false;
    }
    if !mkdir_recursive(base) {
        return false;
    }
    let accounts_dir = alloc::format!("{}/accounts", base);
    if !mkdir_recursive(&accounts_dir) {
        return false;
    }
    let probe = alloc::format!("{}/.write_probe", base);
    if anyos_std::fs::write_bytes(&probe, b"ok").is_err() {
        return false;
    }
    let _ = anyos_std::fs::unlink(&probe);
    true
}

fn validate_db(base: &str, account_id: &str) -> bool {
    let path = alloc::format!("{}/accounts/{}/mailindex.db", base, account_id);
    let Some(db) = open_db(base, account_id) else {
        return false;
    };
    if db.query("SELECT uid FROM msg_head LIMIT 1").is_err() {
        return false;
    }
    if db.query("SELECT uid FROM msg_meta LIMIT 1").is_err() {
        return false;
    }
    if db.query("SELECT uid FROM msg_body LIMIT 1").is_err() {
        return false;
    }
    if db.query("SELECT uid FROM msg_body_chunk LIMIT 1").is_err() {
        return false;
    }
    if db.flush().is_err() {
        return false;
    }
    path_exists(&path)
}

fn path_exists(path: &str) -> bool {
    let mut stat_buf = [0u32; 7];
    anyos_std::fs::stat(path, &mut stat_buf) == 0
}

fn mkdir_recursive(path: &str) -> bool {
    if path.is_empty() || path == "/" {
        return true;
    }
    if path_exists(path) {
        return true;
    }

    let mut current = String::new();
    if path.starts_with('/') {
        current.push('/');
    }

    for part in path.split('/') {
        if part.is_empty() {
            continue;
        }
        if !current.is_empty() && !current.ends_with('/') {
            current.push('/');
        }
        current.push_str(part);
        if path_exists(&current) {
            continue;
        }
        if anyos_std::fs::mkdir(&current) != 0 && !path_exists(&current) {
            return false;
        }
    }
    path_exists(path)
}

fn parent_dir(path: &str) -> Option<&str> {
    let slash = path.rfind('/')?;
    if slash == 0 {
        Some("/")
    } else {
        Some(&path[..slash])
    }
}

fn parse_index_path(path: &str) -> Option<(&str, &str, &str)> {
    let marker = "/accounts/";
    let start = path.find(marker)?;
    let base = &path[..start];
    let rest = &path[start + marker.len()..];
    let slash1 = rest.find('/')?;
    let account_id = &rest[..slash1];
    let rest = &rest[slash1 + 1..];
    let slash2 = rest.find('/')?;
    let folder = &rest[..slash2];
    Some((base, account_id, folder))
}

fn parse_message_path(path: &str) -> Option<(&str, &str, &str, u32)> {
    let marker = "/accounts/";
    let start = path.find(marker)?;
    let base = &path[..start];
    let rest = &path[start + marker.len()..];
    let slash1 = rest.find('/')?;
    let account_id = &rest[..slash1];
    let rest = &rest[slash1 + 1..];
    let slash2 = rest.find('/')?;
    let folder = &rest[..slash2];
    let rest = &rest[slash2 + 1..];
    let msg_marker = "messages/";
    let msg_start = rest.find(msg_marker)?;
    let file = &rest[msg_start + msg_marker.len()..];
    let uid_text = file.strip_suffix(".eml")?;
    let uid = uid_text.parse().ok()?;
    Some((base, account_id, folder, uid))
}

fn is_folder_empty(db: &Database, folder: &str) -> bool {
    let sql = alloc::format!(
        "SELECT uid FROM msg_head WHERE folder = {} LIMIT 1",
        sql_text(folder)
    );
    db.query(&sql).is_ok_and(|result| result.row_count() == 0)
}

fn load_legacy_index_json(path: &str) -> Vec<MessageSummary> {
    let fd = anyos_std::fs::open(path, 0);
    if fd == u32::MAX {
        return Vec::new();
    }

    let mut buf = alloc::vec![0u8; 256 * 1024];
    let mut total = 0usize;
    loop {
        let mut chunk = [0u8; 4096];
        let n = anyos_std::fs::read(fd, &mut chunk);
        if n == 0 || n == u32::MAX {
            break;
        }
        let n = n as usize;
        if total + n > buf.len() {
            break;
        }
        buf[total..total + n].copy_from_slice(&chunk[..n]);
        total += n;
    }
    anyos_std::fs::close(fd);

    let text = match core::str::from_utf8(&buf[..total]) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let json = match Value::parse(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };

    let mut messages = Vec::new();
    if let Some(arr) = json["messages"].as_array() {
        for item in arr {
            let mut msg = MessageSummary::new();
            msg.uid = item["uid"].as_i64().unwrap_or(0) as u32;
            msg.message_id = String::from(item["message_id"].as_str().unwrap_or(""));
            msg.from = EmailAddress::with_name(
                item["from_name"].as_str().unwrap_or(""),
                item["from_addr"].as_str().unwrap_or(""),
            );
            msg.subject = String::from(item["subject"].as_str().unwrap_or(""));
            msg.date = String::from(item["date"].as_str().unwrap_or(""));
            msg.size = item["size"].as_i64().unwrap_or(0) as u64;
            msg.flags = item["flags"].as_i64().unwrap_or(0) as u32;
            msg.category = String::from(item["category"].as_str().unwrap_or(""));
            msg.in_reply_to = String::from(item["in_reply_to"].as_str().unwrap_or(""));
            msg.references = String::from(item["references"].as_str().unwrap_or(""));
            msg.preview = String::from(item["preview"].as_str().unwrap_or(""));
            messages.push(msg);
        }
    }
    messages
}

fn serialize_addresses(addresses: &[EmailAddress]) -> String {
    let mut out = String::new();
    for (idx, addr) in addresses.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if !addr.name.is_empty() {
            out.push_str(&addr.name);
            out.push('<');
            out.push_str(&addr.address);
            out.push('>');
        } else {
            out.push_str(&addr.address);
        }
    }
    truncate_text(&out)
}

fn deserialize_addresses(text: &str) -> Vec<EmailAddress> {
    let mut result = Vec::new();
    for line in text.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(open) = trimmed.rfind('<') {
            if trimmed.ends_with('>') && open < trimmed.len() - 1 {
                result.push(EmailAddress::with_name(
                    trimmed[..open].trim(),
                    &trimmed[open + 1..trimmed.len() - 1],
                ));
                continue;
            }
        }
        result.push(EmailAddress::new(trimmed));
    }
    result
}

fn sql_text(text: &str) -> String {
    sql_text_impl(text, true)
}

fn sql_text_unbounded(text: &str) -> String {
    sql_text_impl(text, false)
}

fn sql_text_impl(text: &str, truncate: bool) -> String {
    let mut out = String::from("'");
    let source = if truncate {
        truncate_text(text)
    } else {
        String::from(text)
    };
    for c in source.chars() {
        if c == '\'' {
            out.push('\'');
            out.push('\'');
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

fn store_message_chunks(db: &Database, folder: &str, uid: u32, encoded: &str) -> bool {
    // A partial write would take precedence over the complete file fallback.
    let key = alloc::format!("folder = {} AND uid = {}", sql_text(folder), uid);
    message_transaction(db, || {
        db.exec(&alloc::format!("DELETE FROM msg_body WHERE {key}")).is_ok()
            && db.exec(&alloc::format!("DELETE FROM msg_body_chunk WHERE {key}")).is_ok()
            && stage_verified_chunks(db, folder, uid, encoded)
    })
}

fn stage_verified_chunks(db: &Database, folder: &str, uid: u32, encoded: &str) -> bool {
    stage_message_chunks(db, folder, uid, encoded)
        && load_message_chunks(db, folder, uid).as_deref() == Some(encoded)
}

/// Leave flushing to the caller so an enclosing transaction can roll back.
fn stage_message_chunks(db: &Database, folder: &str, uid: u32, encoded: &str) -> bool {
    if encoded.is_empty() {
        return db.exec(&alloc::format!(
            "INSERT INTO msg_body_chunk (folder, uid, chunk_idx, raw_chunk) VALUES ({}, {}, 0, '')",
            sql_text(folder),
            uid
        )).is_ok();
    }

    let mut chunk_idx = 0usize;
    let mut start = 0usize;
    while start < encoded.len() {
        let mut end = (start + MESSAGE_CHUNK_SIZE).min(encoded.len());
        while end > start && !encoded.is_char_boundary(end) {
            end -= 1;
        }
        if end == start {
            return false;
        }
        let chunk = &encoded[start..end];
        let sql = alloc::format!(
            "INSERT INTO msg_body_chunk (folder, uid, chunk_idx, raw_chunk) VALUES ({}, {}, {}, {})",
            sql_text(folder),
            uid,
            chunk_idx,
            sql_text_unbounded(chunk)
        );
        if db.exec(&sql).is_err() {
            return false;
        }
        chunk_idx += 1;
        start = end;
    }

    true
}

fn load_message_chunks(db: &Database, folder: &str, uid: u32) -> Option<String> {
    let sql = alloc::format!(
        "SELECT chunk_idx, raw_chunk FROM msg_body_chunk WHERE folder = {} AND uid = {} ORDER BY chunk_idx ASC",
        sql_text(folder),
        uid
    );
    let rows = db.query(&sql).ok()?;
    if rows.row_count() == 0 {
        return None;
    }

    let mut encoded = String::new();
    for row in 0..rows.row_count() {
        encoded.push_str(&rows.get_text_small(row, 1)?);
    }
    Some(encoded)
}

fn load_legacy_db_message(db: &Database, folder: &str, uid: u32) -> Option<String> {
    let sql = alloc::format!(
        "SELECT raw_message FROM msg_body WHERE folder = {} AND uid = {} LIMIT 1",
        sql_text(folder),
        uid
    );
    let rows = db.query(&sql).ok()?;
    if rows.row_count() == 0 {
        return None;
    }
    rows.get_text(0, 0)
}

fn sql_like_pattern(text: &str) -> String {
    let mut escaped = String::new();
    for c in truncate_text(text).chars() {
        match c {
            '\'' => {
                escaped.push('\'');
                escaped.push('\'');
            }
            '%' => {
                escaped.push('\\');
                escaped.push('%');
            }
            '_' => {
                escaped.push('\\');
                escaped.push('_');
            }
            _ => escaped.push(c),
        }
    }
    alloc::format!("'%{}%'", escaped)
}

fn truncate_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if out.len() + ch.len_utf8() > MAX_DB_TEXT {
            break;
        }
        out.push(ch);
    }
    out
}

fn contains_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| text.contains(needle))
}

fn to_lower(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'A' && c <= 'Z' {
            r.push((c as u8 + 32) as char);
        } else {
            r.push(c);
        }
    }
    r
}

fn to_upper(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'a' && c <= 'z' {
            r.push((c as u8 - 32) as char);
        } else {
            r.push(c);
        }
    }
    r
}
