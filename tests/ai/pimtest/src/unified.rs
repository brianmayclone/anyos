// SPDX-License-Identifier: MIT
//! Two local copies with the same identifiers but different senders and contents.
use super::{call, mail::message::MessageSummary, maildir, object, storage, string, Check, Client};
use alloc::format;

pub const ACCOUNTS: [&str; 2] = ["east@example.invalid", "west@example.invalid"];

pub fn create_second(c: &mut Client) -> Check<()> {
    let result = call(
        c,
        "mail_create_local",
        object([("email", string(ACCOUNTS[1]))]),
    )?;
    if result["created"].as_bool() != Some(true) || result["local"].as_bool() != Some(true) {
        return Err("second local account");
    }
    Ok(())
}

pub fn mailbox(seed: bool) -> Check<()> {
    let s = storage::schema();
    let base = s
        .read_external_ref("state/mail_store_ref")
        .filter(|p| !p.is_empty())
        .ok_or("store")?;
    if s.read_i64("config/accounts_count") != Some(2) {
        return Err("account count");
    }
    for (i, email) in ACCOUNTS.iter().enumerate() {
        let field = |key| s.read_string(&format!("config/accounts/{i}/{key}"));
        if field("email").as_deref() != Some(*email)
            || field("incoming_protocol").as_deref() != Some("local")
        {
            return Err("unexpected account");
        }
        let id = field("id").filter(|v| !v.is_empty()).ok_or("account ID")?;
        let path = maildir::index_path(&base, &id, "INBOX");
        let body = maildir::message_path(&base, &id, "INBOX", 42);
        let mut row = MessageSummary::new();
        row.uid = 42;
        row.message_id = "<shared@example.invalid>".into();
        row.from.address = format!("sender{i}@example.invalid");
        row.subject = format!("Copy {i}");
        row.date = ["2026-01-02 00:15:00 +0200", "2026-01-01 23:30:00 +0000"][i].into();
        let raw = format!("From: {}\r\nTo: {email}\r\nMessage-ID: {}\r\nSubject: {}\r\nDate: {}\r\n\r\nPrivate body {i}\r\n",
            row.from.address, row.message_id, row.subject, ["2 Jan 2026 00:15:00 +0200","1 Jan 2026 23:30:00 +0000"][i]);
        if seed {
            if !maildir::load_index(&path).is_empty() || maildir::load_message(&body).is_some() {
                return Err("nonempty fixture");
            }
            maildir::save_message(&body, raw.as_bytes());
            if !maildir::save_index(&path, core::slice::from_ref(&row)) {
                return Err("save index");
            }
        }
        let rows = maildir::load_index(&path);
        if rows.len() != 1
            || rows[0].uid != 42
            || rows[0].message_id != row.message_id
            || rows[0].subject != row.subject
            || rows[0].flags != row.flags
            || maildir::load_message(&body).as_deref() != Some(raw.as_bytes())
        {
            return Err("unified inbox changed");
        }
        anyos_std::println!(
            "pim: {} UID 42 flags {} original verified",
            email,
            row.flags
        );
    }
    Ok(())
}
