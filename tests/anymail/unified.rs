// SPDX-License-Identifier: MIT
//! Two local accounts on a disposable disk. No network or account credentials.
#![no_std]
#![no_main]

#[path = "../../apps/anymail/src/mail/base64.rs"]
pub mod base64;
#[path = "../../apps/anymail/src/storage/maildir.rs"]
mod maildir;
#[path = "../../apps/anymail/src/mail/message.rs"]
pub mod message;
#[path = "../../apps/anymail/src/mail/mime.rs"]
mod mime;
#[path = "../../apps/anymail/src/mail/quoted_printable.rs"]
mod quoted_printable;
#[path = "../../apps/anymail/src/mail/rfc2047.rs"]
mod rfc2047;
#[path = "../../apps/anymail/src/mail/rfc2822.rs"]
pub mod rfc2822;
#[path = "../../apps/anymail/src/mail/unified.rs"]
mod unified;

mod mail {
    pub use crate::{base64, message, rfc2822};
}

mod applog {
    pub fn error(_: &str, text: &str) {
        anyos_std::println!("{}", text);
    }
}

use message::{FLAG_FLAGGED, FLAG_SEEN};
anyos_std::entry!(main);

fn main() {
    let base = alloc::format!("/tmp/unified-{}", anyos_std::process::getpid());
    let accounts = ["00000001", "00000002"];
    let index = |id: &str| maildir::index_path(&base, id, "INBOX");
    let body = |id: &str| maildir::message_path(&base, id, "INBOX", 42);
    for (i, id) in accounts.into_iter().enumerate() {
        assert!(maildir::ensure_dirs(&base, id));
        let raw = alloc::format!(
            "From: sender-{id}@example.invalid\r\nTo: shared@example.invalid\r\n\
             Subject: Copy {id}\r\nMessage-ID: <shared@example.invalid>\r\n\
             Content-Type: text/plain; charset=utf-8\r\n\r\nBody {id}\r\n"
        );
        let mut row = mime::parse_headers_only(raw.as_bytes());
        row.uid = 42;
        row.date = alloc::format!("2026-01-0{} 10:00:00", i + 1);
        row.flags = FLAG_FLAGGED;
        maildir::save_index(&index(id), &[row]);
        maildir::save_message(&body(id), raw.as_bytes());
    }
    let mut rows = unified::collect(accounts.into_iter(), |id| maildir::load_index(&index(id)));
    assert_eq!(rows.len(), 2);
    for (row, expected) in rows.iter().zip(accounts.into_iter().rev()) {
        let owner = unified::owner(row, accounts.into_iter()).unwrap();
        let data = maildir::load_message(&body(accounts[owner])).unwrap();
        assert_eq!(row.uid, 42);
        assert_eq!(row.message_id, "<shared@example.invalid>");
        let full = unified::from_row(mime::parse_message(&data), row);
        assert_eq!(full.summary.message_id, row.message_id);
        assert_eq!(full.summary.subject, alloc::format!("Copy {expected}"));
        assert_eq!(
            full.summary.from.address,
            alloc::format!("sender-{expected}@example.invalid")
        );
        assert_eq!(full.text_body.trim(), alloc::format!("Body {expected}"));
        // Switch to the other mailbox, then remove the originating account.
        let other = 1 - owner;
        assert_eq!(
            unified::sender(Some(&full), other, accounts.into_iter()),
            Some(owner)
        );
        assert_eq!(
            unified::sender(Some(&full), 0, [accounts[other]].into_iter()),
            None
        );
    }
    let uids = unified::selected_uids(&rows, &[0], accounts[1]);
    assert_eq!(uids.as_slice(), &[42]);
    unified::apply_flag(&mut rows, accounts[1], &uids, FLAG_SEEN, true);
    assert!(rows[0].is_seen() && !rows[1].is_seen());
    // Selection in the combined view must not update either stored index.
    for id in accounts {
        let saved = maildir::load_index(&index(id));
        assert_eq!(saved.len(), 1);
        assert!(saved[0].is_flagged());
        assert!(!saved[0].is_seen());
        assert!(saved[0].inbox_account.is_none());
    }
    // A read flag changed after the headers arrived. Only account A's
    // attachment bit may change, even though B has the same UID and Message-ID.
    let mut stale = maildir::load_index(&index(accounts[0])).remove(0);
    let mut current = stale.clone();
    current.flags |= FLAG_SEEN;
    current.preview = "unchanged".into();
    maildir::save_index(&index(accounts[0]), &[current]);
    let file = mime::parse_message(b"Content-Disposition: attachment; filename=x.txt\r\n\r\nX");
    assert!(maildir::update_attachment_flag(&base, accounts[0], "INBOX", &stale, &file));
    let saved = maildir::load_index(&index(accounts[0])).remove(0);
    assert!(saved.has_attachment() && saved.is_seen() && saved.is_flagged());
    assert_eq!(saved.preview, "unchanged");
    assert_eq!(maildir::load_index(&index(accounts[1]))[0].flags, FLAG_FLAGGED);

    let plain = mime::parse_message(b"Content-Type: text/plain\r\n\r\nText");
    assert!(maildir::update_attachment_flag(&base, accounts[0], "INBOX", &saved, &plain));
    stale.uid += 1;
    assert!(!maildir::update_attachment_flag(&base, accounts[0], "INBOX", &stale, &file));
    assert_eq!(maildir::load_index(&index(accounts[0]))[0].flags, FLAG_FLAGGED | FLAG_SEEN);
    unified::apply_attachment(&mut rows, Some(accounts[0]), 42, file.body_flags(0));
    for row in &rows {
        let second = row.inbox_account.as_deref() == Some(accounts[1]);
        assert_eq!(row.is_seen(), second);
        assert!(row.is_flagged());
        assert_eq!(row.has_attachment(), !second);
    }
    anyos_std::println!("MAIL_ATTACHMENT_FLAGS_OK");
    anyos_std::println!("MAIL_UNIFIED_OK");
}
