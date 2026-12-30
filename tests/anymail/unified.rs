// SPDX-License-Identifier: MIT
//! Two local accounts on a disposable disk. No network or account credentials.
#![no_std]
#![no_main]

#[path = "../../apps/anymail/src/mail/base64.rs"]
pub mod base64;
#[path = "../../apps/anymail/src/storage/maildir.rs"]
mod maildir;
#[path = "../../apps/anymail/src/storage/remote_map.rs"]
mod remote_map;
#[path = "../../apps/anymail/src/storage/exchange_index.rs"]
mod exchange_index;
#[path = "exchange_index.rs"]
mod exchange_test;
#[path = "../../apps/anymail/src/move_batch.rs"]
mod move_batch;
#[path = "../../apps/anymail/src/pop3_delivery.rs"]
mod pop3_delivery;
#[path = "pop3_delivery.rs"]
mod pop3_test;
mod pop3_wire;
use pop3_wire as protocol;
#[path = "../../apps/anymail/src/ui/message_drag.rs"]
mod message_drag;
#[path = "../../apps/anymail/src/mail/message.rs"]
pub mod message;
#[path = "../../apps/anymail/src/mail/mime.rs"]
pub mod mime;
#[path = "../../apps/anymail/src/mail/quoted_printable.rs"]
mod quoted_printable;
#[path = "../../apps/anymail/src/mail/rfc2047.rs"]
mod rfc2047;
#[path = "../../apps/anymail/src/mail/rfc2822.rs"]
pub mod rfc2822;
#[path = "../../apps/anymail/src/mail/unified.rs"]
mod unified;

mod mail {
    pub use crate::{base64, message, mime, rfc2822};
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
        // The second account is newer in UTC despite the earlier local date.
        row.date = ["2026-01-02 00:15:00 +0200", "2026-01-01 23:30:00 +0000"][i].into();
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
    assert_eq!(rows[0].date, "2026-01-01 23:30:00 +0000");
    assert_eq!(rows[1].date, "2026-01-02 00:15:00 +0200");
    anyos_std::println!("MAIL_UNIFIED_UTC_OK");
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
    check_move_slots(&base, accounts[0]);
    check_batch_moves(&base, accounts[1]);
    check_copy_slot(&base, accounts[0]);
    check_new_messages(&base);
    check_draft_changes(&base);
    check_new_message_retry(&base);
    check_legacy_index(&base);
    check_body_import(&base);
    check_db_body_import(&base);
    check_body_write(&base);
    check_index_batches(&base);
    exchange_test::check(&base);
    pop3_test::check(&base);
    pop3_wire::check();
    pop3_wire::check_lists();
    pop3_wire::check_rows();
    anyos_std::println!("MAIL_POP3_ROWS_OK");
    pop3_wire::check_stat();
    anyos_std::println!("MAIL_POP3_STAT_OK");
    anyos_std::println!("MAIL_POP3_LISTS_OK");
    check_pop3_bytes(&base);
    anyos_std::println!("MAIL_UNIFIED_OK");
}

fn check_move_slots(base: &str, account: &str) {
    let path = |folder, uid| maildir::message_path(base, account, folder, uid);
    let index = |folder| maildir::index_path(base, account, folder);
    let raw = |name: &str| alloc::format!(
        "Message-ID: <{name}@example.invalid>\r\nSubject: {name}\r\n\r\n{}",
        name.repeat(3000)
    );
    let first = raw("First");
    let other = raw("Other");
    for (folder, data, flags) in [("First", &first, FLAG_SEEN), ("Other", &other, FLAG_FLAGGED)] {
        let mut row = mime::parse_headers_only(data.as_bytes());
        row.uid = 42;
        row.flags = flags;
        maildir::save_message(&path(folder, 42), data.as_bytes());
        maildir::save_index(&index(folder), &[row]);
    }
    for (source, dest) in [("First", "Other"), ("Other", "First")] {
        let row = maildir::load_index(&index(source)).remove(0);
        assert!(!maildir::move_target_free(base, account, source, dest, 42));
        assert!(!maildir::move_to_free_slot(base, account, source, dest, &row));
    }
    for (folder, data, flags) in [("First", &first, FLAG_SEEN), ("Other", &other, FLAG_FLAGGED)] {
        let rows = maildir::load_index(&index(folder));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].subject, folder);
        assert_eq!(rows[0].flags, flags);
        assert_eq!(maildir::load_message(&path(folder, 42)).unwrap(), data.as_bytes());
    }
    assert!(!maildir::move_target_free(base, account, "A/B", "A_B", 42));
    maildir::save_message(&path("Partial", 42), other.as_bytes());
    assert!(maildir::load_index(&index("Partial")).is_empty());
    assert!(!maildir::move_target_free(base, account, "First", "Partial", 42));
    assert_eq!(maildir::load_message(&path("Partial", 42)).unwrap(), other.as_bytes());
    let mut row = maildir::load_index(&index("First")).remove(0);
    row.uid = 43;
    maildir::save_message(&path("First", 43), first.as_bytes());
    assert!(maildir::move_target_free(base, account, "First", "Other", 43));
    assert!(maildir::move_to_free_slot(base, account, "First", "Other", &row));
    assert!(maildir::load_message(&path("First", 43)).is_none());
    assert_eq!(maildir::load_index(&index("Other")).len(), 2);
    assert_eq!(maildir::load_message(&path("Other", 43)).unwrap(), first.as_bytes());
    assert_eq!(maildir::load_message(&path("Other", 42)).unwrap(), other.as_bytes());
    anyos_std::println!("MAIL_MOVE_SLOTS_OK");
}

fn check_batch_moves(base: &str, account: &str) {
    let source = "Selection";
    let index = |folder| maildir::index_path(base, account, folder);
    let path = |folder, uid| maildir::message_path(base, account, folder, uid);
    let raw = |uid| alloc::format!("Subject: Source {uid}\r\n\r\n{}", "body".repeat(900));
    for uid in [41, 42] {
        let data = raw(uid);
        let mut row = mime::parse_headers_only(data.as_bytes());
        row.uid = uid;
        row.flags = FLAG_FLAGGED;
        maildir::append_index(&index(source), &[row]);
        maildir::save_message(&path(source, uid), data.as_bytes());
    }
    let old = b"Subject: Existing\r\n\r\nUnrelated";
    let mut existing = mime::parse_headers_only(old);
    existing.uid = 42;
    maildir::append_index(&index("Occupied"), &[existing]);
    maildir::save_message(&path("Occupied", 42), old);
    maildir::save_message(&path("BodyOnly", 42), old);
    let mut rows = maildir::load_index(&index(source));
    for to in ["Occupied", "BodyOnly", source] {
        let dest = move_batch::Destination { base, account, from: source, to };
        assert!(dest.move_selected(&mut rows, &[41, 42], FLAG_SEEN, || panic!(), |_| panic!()).is_err());
        assert_eq!(rows.len(), 2);
        for uid in [41, 42] {
            assert_eq!(maildir::load_message(&path(source, uid)).unwrap(), raw(uid).as_bytes());
        }
        if to != source {
            assert!(maildir::load_message(&path(to, 41)).is_none());
            assert_eq!(maildir::load_message(&path(to, 42)).unwrap(), old);
        }
    }
    assert_eq!(maildir::load_index(&index("Occupied"))[0].subject, "Existing");
    assert!(maildir::load_index(&index("BodyOnly")).is_empty());
    let dest = move_batch::Destination { base, account, from: source, to: "Free" };
    let mut drag = message_drag::MessageDrag::default();
    let selection = |folder: &str, uid| Some(message_drag::Selection {
        account: account.into(), folder: folder.into(), messages: alloc::vec![(uid, "".into())],
    });
    let token = drag.begin(selection(source, 41)).unwrap();
    assert!(!drag.accept(&token, selection(source, 42)));
    let token = drag.begin(selection(source, 41)).unwrap();
    assert!(!drag.accept(&token, selection("Free", 41)));
    let token = drag.begin(selection(source, 41)).unwrap();
    drag.cancel();
    assert!(!drag.accept(&token, selection(source, 41)));
    let token = drag.begin(selection(source, 41)).unwrap();
    assert!(drag.accept(&token, selection(source, 41)));
    anyos_std::println!("MAIL_DRAG_OK");
    for bad in [&[41, 41][..], &[41, 99], &[]] {
        assert!(dest.move_selected(&mut rows, bad, FLAG_SEEN, || panic!(), |_| panic!()).is_err());
    }
    assert!(dest.move_selected(&mut rows, &[41, 42], FLAG_SEEN, || Err("refused".into()), |_| panic!()).is_err());
    assert_eq!(rows.len(), 2);
    assert!(maildir::load_index(&index("Free")).is_empty());
    let mut called = false;
    dest.move_selected(&mut rows, &[41, 42], FLAG_SEEN, || {
        called = true;
        Ok(())
    }, |_| Ok(())).unwrap();
    assert!(called && rows.is_empty());
    maildir::save_index(&index(source), &rows);
    assert!(maildir::load_index(&index(source)).is_empty());
    let moved = maildir::load_index(&index("Free"));
    assert_eq!(moved.len(), 2);
    for uid in [41, 42] {
        let row = moved.iter().find(|row| row.uid == uid).unwrap();
        assert_eq!(row.flags, FLAG_SEEN | FLAG_FLAGGED);
        assert!(maildir::load_message(&path(source, uid)).is_none());
        assert_eq!(maildir::load_message(&path("Free", uid)).unwrap(), raw(uid).as_bytes());
    }
    let partial = move_batch::Destination { base, account, from: "Free", to: "Partial" };
    let mut remaining = moved;
    let mut sent = alloc::vec::Vec::new();
    let result = partial.move_selected(&mut remaining, &[41, 42], 0, || Ok(()), |uid| {
        sent.push(uid);
        if uid == 42 { Err("refused".into()) } else { Ok(()) }
    });
    assert_eq!(result.unwrap_err(), "refused");
    assert_eq!(sent.as_slice(), &[41, 42]);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].uid, 42);
    maildir::save_index(&index("Free"), &remaining);
    for (folder, uid, absent) in [("Free", 42, 41), ("Partial", 41, 42)] {
        let saved = maildir::load_index(&index(folder));
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].uid, uid);
        assert_eq!(saved[0].flags, FLAG_SEEN | FLAG_FLAGGED);
        assert_eq!(maildir::load_message(&path(folder, uid)).unwrap(), raw(uid).as_bytes());
        assert!(maildir::load_message(&path(folder, absent)).is_none());
    }
    anyos_std::println!("MAIL_MOVE_BATCH_OK");
}

fn check_copy_slot(base: &str, account: &str) {
    let path = |folder, uid| maildir::message_path(base, account, folder, uid);
    let index = |folder| maildir::index_path(base, account, folder);
    let folder = "CopyTarget";
    let old = b"Subject: Existing\r\n\r\nUnrelated";
    let mut existing = mime::parse_headers_only(old);
    existing.uid = 42;
    existing.flags = FLAG_FLAGGED;
    maildir::save_index(&index(folder), &[existing.clone()]);
    maildir::save_message(&path(folder, 42), old);

    // The source UID already belongs to another message in the destination.
    let raw = alloc::format!("Subject: Incoming\r\n\r\n{}{}{}", "a".repeat(3000),
        "b".repeat(3000), "c".repeat(3000));
    let mut source = mime::parse_headers_only(raw.as_bytes());
    source.uid = 42;
    source.flags = FLAG_SEEN | FLAG_FLAGGED;
    let copied = maildir::copy_to_new_slot(base, account, folder, source.clone(), raw.as_bytes()).unwrap();
    assert_eq!(copied.uid, 43);
    assert_eq!(copied.flags, source.flags);

    // A cached body without a header still occupies the next UID.
    maildir::save_message(&path(folder, 44), b"partial");
    assert!(maildir::copy_to_new_slot(base, account, folder, source.clone(), raw.as_bytes()).is_none());
    let rows = maildir::load_index(&index(folder));
    assert_eq!(rows.len(), 2);
    for (uid, expected, bytes) in [(42, &existing, old.as_slice()), (43, &source, raw.as_bytes())] {
        let row = rows.iter().find(|r| r.uid == uid).unwrap();
        assert_eq!(row.subject, expected.subject);
        assert_eq!(row.flags, expected.flags);
        assert_eq!(maildir::load_message(&path(folder, uid)).unwrap(), bytes);
    }
    assert_eq!(maildir::load_message(&path(folder, 44)).unwrap(), b"partial");

    let empty = maildir::copy_to_new_slot(base, account, "CopyEmpty", source.clone(), b"").unwrap();
    assert_eq!(empty.uid, 1);
    assert_eq!(maildir::load_index(&index("CopyEmpty"))[0].flags, source.flags);
    assert!(maildir::load_message(&path("CopyEmpty", 1)).unwrap().is_empty());

    existing.uid = u32::MAX;
    maildir::save_index(&index("CopyFull"), &[existing]);
    assert!(maildir::copy_to_new_slot(base, account, "CopyFull", source, raw.as_bytes()).is_none());
    let rows = maildir::load_index(&index("CopyFull"));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].uid, u32::MAX);
    assert!(maildir::load_message(&path("CopyFull", 0)).is_none());
    anyos_std::println!("MAIL_COPY_SLOT_OK");
}

fn check_new_messages(base: &str) {
    for (account, folder, flags) in [
        ("00000003", "Drafts", message::FLAG_DRAFT),
        ("00000004", "Sent", FLAG_SEEN),
    ] {
        assert!(maildir::ensure_dirs(base, account));
        let index = maildir::index_path(base, account, folder);
        let path = |uid| maildir::message_path(base, account, folder, uid);
        let save = |raw: &[u8], assigned| {
            let mut row = mime::parse_headers_only(raw);
            row.flags = flags;
            maildir::save_new_message(base, account, folder, row, raw, assigned)
        };
        let explicit = b"Subject: Assigned\r\n\r\nOriginal";
        let automatic = b"Subject: Automatic\r\n\r\nNew";

        // Even with an empty index, UID 1 may already have a stored body.
        maildir::save_message(&path(1), b"orphan");
        assert!(save(automatic, None).is_none());
        assert!(maildir::load_index(&index).is_empty());
        assert_eq!(maildir::load_message(&path(1)).unwrap(), b"orphan");

        assert!(save(explicit, Some(0)).is_none());
        assert_eq!(save(explicit, Some(72)).unwrap().uid, 72);
        assert!(save(automatic, Some(72)).is_none());
        assert_eq!(save(automatic, None).unwrap().uid, 73);
        let mut last = mime::parse_headers_only(b"Subject: Last\r\n\r\n");
        last.uid = u32::MAX;
        maildir::append_index(&index, &[last]);
        assert!(save(automatic, None).is_none());
        assert!(maildir::load_message(&path(0)).is_none());

        let rows = maildir::load_index(&index);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().any(|m| m.uid == u32::MAX && m.subject == "Last"));
        for (uid, subject, raw) in [
            (72, "Assigned", explicit.as_slice()),
            (73, "Automatic", automatic.as_slice()),
        ] {
            let row = rows.iter().find(|m| m.uid == uid).unwrap();
            assert_eq!(row.subject, subject);
            assert_eq!(row.flags, flags);
            assert_eq!(maildir::load_message(&path(uid)).unwrap(), raw);
        }
        assert_eq!(maildir::load_message(&path(1)).unwrap(), b"orphan");
    }
    let account = "00000005";
    assert!(maildir::ensure_dirs(base, account));
    let index = maildir::index_path(base, account, "Drafts");
    let dir = index.strip_suffix("/index.json").unwrap();
    anyos_std::fs::mkdir(dir);
    anyos_std::fs::write_bytes(&index, br#"{"messages":[{"uid":40,"subject":"Earlier"}]}"#).unwrap();
    let raw = b"Subject: New\r\n\r\nHello";
    let row = mime::parse_headers_only(raw);
    assert_eq!(maildir::save_new_message(base, account, "Drafts", row, raw, None).unwrap().uid, 41);
    let rows = maildir::load_index(&index);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|m| m.uid == 40 && m.subject == "Earlier"));
    anyos_std::println!("MAIL_NEW_MESSAGE_OK");
}

fn check_draft_changes(base: &str) {
    let account = "00000006";
    assert!(maildir::ensure_dirs(base, account));
    let index = maildir::index_path(base, account, "Drafts");
    let raw = b"Subject: Original\r\n\r\nbody";
    for uid in [7, 8] {
        let row = mime::draft_summary(raw, uid, "first".into());
        maildir::save_new_message(base, account, "Drafts", row, raw, Some(uid)).unwrap();
    }
    let edited = b"Subject: Longer subject\r\nMessage-ID: <edited@example.invalid>\r\nTo: a@example.invalid\r\n\r\nnew";
    let row = mime::draft_summary(edited, 7, "second".into());
    assert!(!maildir::change_draft(base, account, 8, Some((&row, edited))));
    assert!(!maildir::change_draft(base, account, 9, None));
    assert!(maildir::change_draft(base, account, 7, Some((&row, edited))));
    let rows = maildir::load_index(&index);
    assert_eq!(rows.len(), 2);
    let saved = rows.iter().find(|r| r.uid == 7).unwrap();
    assert_eq!(saved.subject, row.subject);
    assert_eq!(saved.message_id, row.message_id);
    assert_eq!(saved.to[0].address, "a@example.invalid");
    assert_eq!(saved.date, "second");
    let path = maildir::message_path(base, account, "Drafts", 7);
    assert_eq!(maildir::load_message(&path).unwrap(), edited);
    // Duplicate metadata makes the second DELETE ambiguous. The first
    // DELETE must be rolled back, both on update and on removal.
    let db_path = alloc::format!("{base}/accounts/{account}/mailindex.db");
    let db = libdb_client::Database::open(&db_path).unwrap();
    db.exec("INSERT INTO msg_meta (folder, uid, flags) VALUES ('Drafts', 7, 999)").unwrap();
    db.flush().unwrap();
    drop(db);
    assert!(!maildir::change_draft(base, account, 7, Some((&row, raw))));
    assert!(!maildir::change_draft(base, account, 7, None));
    assert_eq!(maildir::load_message(&path).unwrap(), edited);
    assert_eq!(maildir::load_index(&index).len(), 2);
    let db = libdb_client::Database::open(&db_path).unwrap();
    assert_eq!(db.exec("DELETE FROM msg_meta WHERE folder = 'Drafts' AND uid = 7 AND flags = 999").unwrap(), 1);
    db.flush().unwrap();
    drop(db);
    assert!(maildir::change_draft(base, account, 7, None));
    assert!(!maildir::change_draft(base, account, 7, None));
    assert!(maildir::load_message(&path).is_none());
    let rows = maildir::load_index(&index);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].uid, 8);
    assert_eq!(rows[0].subject, "Original");
    assert_eq!(maildir::load_message(&maildir::message_path(base, account, "Drafts", 8)).unwrap(), raw);
    // A quoted subject must either round-trip or leave the old entry intact.
    let neighbor = b"Subject: Neighbor\r\nMessage-ID: <neighbor@example.invalid>\r\n\r\nuntouched";
    let mut other = mime::draft_summary(neighbor, 9, "fourth".into());
    other.flags |= FLAG_FLAGGED;
    let flags = other.flags;
    maildir::save_new_message(base, account, "Drafts", other, neighbor, Some(9)).unwrap();
    let quoted = b"Subject: Editor's copy\r\n\r\nquoted";
    let row = mime::draft_summary(quoted, 8, "third".into());
    let accepted = maildir::change_draft(base, account, 8, Some((&row, quoted)));
    let rows = maildir::load_index(&index);
    assert_eq!(rows.len(), 2);
    let target = rows.iter().find(|r| r.uid == 8).unwrap();
    assert_eq!(target.subject, if accepted { "Editor's copy" } else { "Original" });
    let other = rows.iter().find(|r| r.uid == 9).unwrap();
    assert_eq!(other.subject, "Neighbor");
    assert_eq!(other.message_id, "<neighbor@example.invalid>");
    assert_eq!(other.date, "fourth");
    assert_eq!(other.flags, flags);
    assert_eq!(maildir::load_message(&maildir::message_path(base, account, "Drafts", 9)).unwrap(), neighbor);
    let body = maildir::load_message(&maildir::message_path(base, account, "Drafts", 8)).unwrap();
    assert_eq!(body, if accepted { quoted.as_slice() } else { raw.as_slice() });
    anyos_std::println!("MAIL_DRAFT_INDEX_OK quoted={} subject={} neighbor={} flags={}",
        accepted, target.subject, other.subject, other.flags);
}

fn check_new_message_retry(base: &str) {
    let account = "00000007";
    assert!(maildir::ensure_dirs(base, account));
    for (folder, assigned) in [("Drafts", None), ("Sent", Some(42)), ("Archive", None)] {
        let uid = assigned.unwrap_or(1);
        let index = maildir::index_path(base, account, folder);
        let path = maildir::message_path(base, account, folder, uid);
        let save = |raw: &[u8]| {
            let row = mime::parse_headers_only(raw);
            if folder == "Archive" {
                maildir::copy_to_new_slot(base, account, folder, row, raw)
            } else {
                maildir::save_new_message(base, account, folder, row, raw, assigned)
            }
        };
        // A database that rejects the quoted field must leave this UID free.
        let quoted = if folder == "Sent" {
            b"Subject: Copy\r\nIn-Reply-To: <o'connor@example.invalid>\r\n\r\ntext".as_slice()
        } else {
            b"Subject: Editor's copy\r\n\r\ntext".as_slice()
        };
        let accepted = save(quoted).is_some();
        let rows = maildir::load_index(&index);
        let body = maildir::load_message(&path);
        let normal = b"Subject: Retry\r\n\r\nnew";
        let retry = if accepted { None } else { save(normal) };
        anyos_std::println!("MAIL_RETRY {} accepted={} rows={} body={} retry={}",
            folder, accepted, rows.len(), body.is_some(), retry.is_some());
        if accepted {
            assert_eq!(rows.len(), 1);
            let expected = mime::parse_headers_only(quoted);
            assert_eq!(rows[0].subject, expected.subject);
            assert_eq!(rows[0].in_reply_to, expected.in_reply_to);
            assert_eq!(body.unwrap(), quoted);
        } else {
            assert!(rows.is_empty() && body.is_none());
            assert_eq!(retry.unwrap().uid, uid);
            let saved = maildir::load_index(&index);
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0].subject, "Retry");
            assert_eq!(maildir::load_message(&path).unwrap(), normal);
        }
    }
    anyos_std::println!("MAIL_RETRY_OK");
}

fn check_legacy_index(base: &str) {
    let account = "00000008";
    assert!(maildir::ensure_dirs(base, account));
    for field in ["subject", "in_reply_to"] {
        let path = maildir::index_path(base, account, field);
        let migrated = alloc::format!("{path}.migrated");
        anyos_std::fs::mkdir(path.strip_suffix("/index.json").unwrap());
        let json = alloc::format!(
            r#"{{"messages":[{{"uid":1,"subject":"First"}},{{"uid":2,"{field}":"O'Brien","flags":21}},{{"uid":3,"subject":"Last"}}]}}"#
        );
        anyos_std::fs::write_bytes(&path, json.as_bytes()).unwrap();
        let first = maildir::load_index(&path);
        let second = maildir::load_index(&path);
        let original = anyos_std::fs::read_to_vec(&path);
        let backup = anyos_std::fs::read_to_vec(&migrated);
        anyos_std::println!("MAIL_LEGACY {} first={} second={} original={} backup={} flags={}",
            field, first.len(), second.len(), original.is_ok(), backup.is_ok(),
            second.iter().find(|r| r.uid == 2).map(|r| r.flags).unwrap_or(0));
        for rows in [&first, &second] {
            assert_eq!(rows.len(), 3);
            assert!(rows.iter().any(|r| r.uid == 1 && r.subject == "First"));
            assert!(rows.iter().any(|r| r.uid == 3 && r.subject == "Last"));
            let row = rows.iter().find(|r| r.uid == 2).unwrap();
            assert_eq!(row.flags, 21);
            assert_eq!(if field == "subject" { &row.subject } else { &row.in_reply_to }, "O'Brien");
        }
        assert_ne!(original.is_ok(), backup.is_ok());
        assert_eq!(original.or(backup).unwrap(), json.as_bytes());
        // A successful import must be complete, a rejected one must be empty.
        let db_path = alloc::format!("{base}/accounts/{account}/mailindex.db");
        let db = libdb_client::Database::open(&db_path).unwrap();
        let imported = anyos_std::fs::read_to_vec(&migrated).is_ok();
        for table in ["msg_head", "msg_meta"] {
            let sql = alloc::format!("SELECT uid FROM {table} WHERE folder = '{field}'");
            assert_eq!(db.query(&sql).unwrap().row_count(), if imported { 3 } else { 0 });
        }
        drop(db);
        if !imported {
            let corrected = json.replace("O'Brien", "OBrien");
            anyos_std::fs::write_bytes(&path, corrected.as_bytes()).unwrap();
            assert_eq!(maildir::load_index(&path).len(), 3);
            assert_eq!(anyos_std::fs::read_to_vec(&migrated).unwrap(), corrected.as_bytes());
            assert!(anyos_std::fs::read_to_vec(&path).is_err());
            let rows = maildir::load_index(&path);
            assert_eq!(rows.len(), 3);
            for uid in 1..=3 {
                assert_eq!(rows.iter().filter(|r| r.uid == uid).count(), 1);
            }
            let row = rows.iter().find(|r| r.uid == 2).unwrap();
            assert_eq!(row.flags, 21);
            assert_eq!(if field == "subject" { &row.subject } else { &row.in_reply_to }, "OBrien");
        }
        // A later legacy file must not replace a populated folder.
        let other = br#"{"messages":[{"uid":2,"subject":"Unrelated"}]}"#;
        let prior = anyos_std::fs::read_to_vec(&migrated).unwrap();
        anyos_std::fs::write_bytes(&path, other).unwrap();
        let rows = maildir::load_index(&path);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.iter().find(|r| r.uid == 2).unwrap().flags, 21);
        assert_eq!(anyos_std::fs::read_to_vec(&path).unwrap(), other);
        assert_eq!(anyos_std::fs::read_to_vec(&migrated).unwrap(), prior);
        anyos_std::println!("MAIL_LEGACY_EXISTING_OK {}", field);
    }
    anyos_std::println!("MAIL_LEGACY_INDEX_OK");
}

fn check_body_import(base: &str) {
    let account = "00000009";
    let dir = alloc::format!("{base}/accounts/{account}");
    let db = alloc::format!("{dir}/mailindex.db");
    let path = maildir::message_path(base, account, "Drafts", 14);
    anyos_std::fs::mkdir(&dir);
    anyos_std::fs::mkdir(&alloc::format!("{dir}/Drafts"));
    anyos_std::fs::mkdir(&alloc::format!("{dir}/Drafts/messages"));
    let raw = alloc::format!("Subject: Stored\r\n\r\n{}end", "abc".repeat(3000));
    anyos_std::fs::write_bytes(&path, raw.as_bytes()).unwrap();
    // A directory in place of the database prevents opening it.
    anyos_std::fs::mkdir(&db);
    let first = maildir::load_message(&path);
    let second = maildir::load_message(&path);
    let original = anyos_std::fs::read_to_vec(&path).ok();
    anyos_std::println!("MAIL_BODY_IMPORT first={} second={} file={}",
        first.is_some(), second.is_some(), original.is_some());
    for bytes in [first, second, original] {
        assert_eq!(bytes.as_deref(), Some(raw.as_bytes()));
    }
    assert_eq!(anyos_std::fs::rename(&db, &alloc::format!("{db}.blocked")), 0);
    assert!(maildir::ensure_dirs(base, account));
    assert_eq!(maildir::load_message(&path).as_deref(), Some(raw.as_bytes()));
    assert!(anyos_std::fs::read_to_vec(&path).is_err());
    assert_eq!(maildir::load_message(&path).as_deref(), Some(raw.as_bytes()));
    anyos_std::println!("MAIL_BODY_IMPORT_OK");
}

// In this disposable database only, reject the second chunk after the first succeeds.
fn block_second_chunk(db: &libdb_client::Database) {
    db.exec("CREATE UNIQUE INDEX one_per_part ON msg_body_chunk (chunk_idx)").unwrap();
    db.exec("INSERT INTO msg_body_chunk (folder, uid, chunk_idx, raw_chunk) VALUES ('Other', 15, 1, 'reserved')").unwrap();
}

fn check_db_body_import(base: &str) {
    let account = "00000010";
    assert!(maildir::ensure_dirs(base, account));
    let path = maildir::message_path(base, account, "Drafts", 14);
    let db_path = alloc::format!("{base}/accounts/{account}/mailindex.db");
    let open = || libdb_client::Database::open(&db_path).unwrap();
    let raw: alloc::vec::Vec<u8> = (0..2401).map(|i| i as u8).collect();
    let encoded = base64::encode_str(&raw);
    let source = "SELECT raw_message FROM msg_body WHERE folder = 'Drafts' AND uid = 14";
    let chunks = "SELECT chunk_idx FROM msg_body_chunk WHERE folder = 'Drafts' AND uid = 14";
    // UIDs are folder-local. A successful migration must retire only the Drafts row.
    let neighbor = base64::encode_str(b"same UID in Sent");
    let check_neighbor = |db: &libdb_client::Database| {
        let rows = db.query("SELECT raw_message FROM msg_body WHERE folder = 'Sent' AND uid = 14").unwrap();
        assert_eq!(rows.row_count(), 1);
        assert_eq!(rows.get_text(0, 0).as_ref(), Some(&neighbor));
    };
    {
        let db = open();
        db.exec(&alloc::format!("INSERT INTO msg_body (folder, uid, raw_message) VALUES ('Drafts', 14, '{encoded}')")).unwrap();
        db.exec(&alloc::format!("INSERT INTO msg_body (folder, uid, raw_message) VALUES ('Sent', 14, '{neighbor}')")).unwrap();
        block_second_chunk(&db);
        db.flush().unwrap();
    }
    for _ in 0..2 {
        let loaded = maildir::load_message(&path);
        let db = open();
        let old = db.query(source).unwrap();
        let count = db.query(chunks).unwrap().row_count();
        anyos_std::println!("MAIL_DB_BODY_IMPORT old={} chunks={}", old.row_count(), count);
        assert_eq!(old.row_count(), 1);
        assert_eq!(old.get_text(0, 0).as_ref(), Some(&encoded));
        assert_eq!(count, 0);
        assert_eq!(loaded.as_deref(), Some(raw.as_slice()));
        check_neighbor(&db);
    }
    {
        let db = open();
        assert_eq!(db.exec("DELETE FROM msg_body_chunk WHERE uid = 15").unwrap(), 1);
        db.flush().unwrap();
    }
    for _ in 0..2 {
        assert_eq!(maildir::load_message(&path).as_deref(), Some(raw.as_slice()));
        let db = open();
        assert_eq!(db.query(source).unwrap().row_count(), 0);
        assert_eq!(db.query(chunks).unwrap().row_count(), 2);
        check_neighbor(&db);
    }
    anyos_std::println!("MAIL_DB_BODY_IMPORT_OK");
}

fn check_body_write(base: &str) {
    for (account, replace) in [("00000011", false), ("00000012", true)] {
        let chunks = "SELECT chunk_idx FROM msg_body_chunk WHERE folder = 'INBOX' AND uid = 16";
        assert!(maildir::ensure_dirs(base, account));
        let path = maildir::message_path(base, account, "INBOX", 16);
        let db_path = alloc::format!("{base}/accounts/{account}/mailindex.db");
        let open = || libdb_client::Database::open(&db_path).unwrap();
        let raw: alloc::vec::Vec<u8> = (0..2401).map(|i| i as u8).collect();
        if replace {
            maildir::save_message(&path, b"old");
            assert_eq!(maildir::load_message(&path).unwrap(), b"old");
        }
        {
            let db = open();
            block_second_chunk(&db);
            db.flush().unwrap();
        }
        maildir::save_message(&path, &raw);
        // A failed replacement leaves the old body visible. For a new UID
        // the complete fallback file must remain readable instead.
        let expected = if replace { &b"old"[..] } else { raw.as_slice() };
        for _ in 0..2 {
            let loaded = maildir::load_message(&path).unwrap();
            let file = anyos_std::fs::read_to_vec(&path).unwrap();
            anyos_std::println!("MAIL_BODY_WRITE replace={} loaded={} file={}", replace, loaded.len(), file.len());
            assert_eq!(loaded.len(), expected.len());
            assert_eq!(loaded, expected);
            assert_eq!(file, raw);
            assert_eq!(open().query(chunks).unwrap().row_count(), if replace { 1 } else { 0 });
        }
        {
            let db = open();
            assert_eq!(db.exec("DELETE FROM msg_body_chunk WHERE uid = 15").unwrap(), 1);
            db.flush().unwrap();
        }
        maildir::save_message(&path, &raw);
        assert!(anyos_std::fs::read_to_vec(&path).is_err());
        assert_eq!(maildir::load_message(&path).unwrap(), raw);
        assert_eq!(open().query(chunks).unwrap().row_count(), 2);
        anyos_std::println!("MAIL_BODY_WRITE_RETRY_OK replace={}", replace);
    }
    anyos_std::println!("MAIL_BODY_WRITE_OK");
}

fn check_pop3_bytes(base: &str) {
    let account = "00000021";
    assert!(maildir::ensure_dirs(base, account));
    let (received, expected) = pop3_wire::sample();
    assert_eq!(received, expected);
    let mut deleted = false;
    let saved = pop3_delivery::deliver(base, account, 7, "wire", &received, false, |num| {
        assert_eq!(num, 7);
        let rows = maildir::load_index(&maildir::index_path(base, account, "INBOX"));
        assert_eq!(rows.len(), 1);
        let path = maildir::message_path(base, account, "INBOX", rows[0].uid);
        assert_eq!(maildir::load_message(&path).unwrap(), expected);
        deleted = true;
    });
    assert!(saved.is_some() && deleted);
    anyos_std::println!("MAIL_POP3_WIRE_OK bytes={}", received.len());
}

fn check_index_batches(base: &str) {
    let row = |uid, subject: &str, flags| {
        let mut m = message::MessageSummary::new();
        m.uid = uid;
        m.subject = subject.into();
        // Exercise the quoted preview that previously rejected the entire IMAP batch.
        m.preview = alloc::format!("Qapla'! {subject}");
        m.flags = flags;
        m
    };
    for (account, table, append) in [
        ("00000013", "msg_head", false), ("00000014", "msg_meta", false),
        ("00000015", "msg_head", true), ("00000016", "msg_meta", true),
    ] {
        assert!(maildir::ensure_dirs(base, account));
        let path = maildir::index_path(base, account, "INBOX");
        let other = maildir::index_path(base, account, "Other");
        let db_path = alloc::format!("{base}/accounts/{account}/mailindex.db");
        let write = if append { maildir::append_index } else { maildir::save_index };
        let old = [row(1, "First", FLAG_SEEN), row(2, "Last", FLAG_FLAGGED)];
        let neighbor = [row(7, "Neighbor", FLAG_SEEN | FLAG_FLAGGED)];
        let blocker = maildir::index_path(base, account, "Blocker");
        assert!(maildir::save_index(&path, &old));
        assert!(maildir::save_index(&other, &neighbor));
        assert!(maildir::save_index(&blocker, &[row(5, "Reserved", 0)]));
        // Reject the middle row in just one table, independently of SQL quoting.
        {
            let db = libdb_client::Database::open(&db_path).unwrap();
            db.exec(&alloc::format!("CREATE UNIQUE INDEX reject_middle ON {table} (uid)")).unwrap();
            db.flush().unwrap();
        }
        let batch = [row(4, "A", FLAG_SEEN | FLAG_FLAGGED), row(5, "B", FLAG_FLAGGED), row(6, "C", FLAG_SEEN)];
        assert!(!write(&path, &batch));
        let matches = |path: &str, expected: &[message::MessageSummary]| {
            let rows = maildir::load_index(path);
            rows.len() == expected.len() && expected.iter().all(|e| rows.iter().any(|r|
                r.uid == e.uid && r.subject == e.subject && r.preview == e.preview && r.flags == e.flags))
        };
        let check_counts = |expected| {
            let db = libdb_client::Database::open(&db_path).unwrap();
            for name in ["msg_head", "msg_meta"] {
                let sql = alloc::format!("SELECT uid FROM {name} WHERE folder = 'INBOX'");
                assert_eq!(db.query(&sql).unwrap().row_count() as usize, expected);
            }
        };
        check_counts(2);
        assert!(matches(&other, &neighbor));
        assert!(matches(&path, &old));
        anyos_std::println!("MAIL_INDEX_BATCH {} append={} original=2", table, append);
        assert!(maildir::save_index(&blocker, &[]));
        assert!(write(&path, &batch));
        let mut expected = if append { old.to_vec() } else { alloc::vec::Vec::new() };
        expected.extend(batch);
        check_counts(expected.len());
        anyos_std::println!("MAIL_INDEX_BATCH {} append={} retry={}", table, append, expected.len());
        assert!(matches(&path, &expected));
        assert!(matches(&other, &neighbor));
        assert!(maildir::append_index(&path, &[]));
        assert!(matches(&path, &expected));
        assert!(maildir::save_index(&path, &[]));
        check_counts(0);
        assert!(maildir::load_index(&path).is_empty());
        assert!(matches(&other, &neighbor));
    }
    anyos_std::println!("MAIL_INDEX_BATCH_OK");
}
