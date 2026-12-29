// SPDX-License-Identifier: MIT
//! Disposable local inboxes and a simulated POP3 deletion log. No network.
use crate::{maildir, mime, pop3_delivery::deliver};
use alloc::string::String;
use libdb_client::Database;

fn open(base: &str, account: &str) -> Database {
    Database::open(&alloc::format!("{base}/accounts/{account}/mailindex.db")).unwrap()
}

fn session(base: &str, account: &str, keep: bool, messages: &[(u32, &str, &[u8], bool)]) -> String {
    let mut commands = String::new();
    let index = maildir::index_path(base, account, "INBOX");
    for &(num, uidl, raw, expected) in messages {
        let saved = deliver(base, account, num, uidl, raw, keep, |server_num| {
            // Reopen at DELE time, before any end-of-session flush could hide a bug.
            let rows = maildir::load_index(&index);
            let mut matching = rows.iter().filter(|m| m.message_id == uidl);
            let row = matching.next().unwrap();
            assert!(matching.next().is_none());
            assert_eq!(row.subject, mime::parse_headers_only(raw).subject);
            let path = maildir::message_path(base, account, "INBOX", row.uid);
            assert_eq!(maildir::load_message(&path).as_deref(), Some(raw));
            commands.push_str(&alloc::format!("DELE {server_num} "));
        });
        assert_eq!(saved.is_some(), expected);
    }
    commands.push_str("QUIT");
    commands
}

pub fn check(base: &str) {
    let a = &b"Subject: First\r\n\r\nalpha\r\n"[..];
    let b = &b"Subject: Middle\r\n\r\nbeta\r\n"[..];
    let c = &b"Subject: Last\r\n\r\ngamma\r\n"[..];
    for (account, table, column) in [
        ("00000017", "msg_head", "subject"),
        ("00000018", "msg_meta", "preview"),
    ] {
        assert!(maildir::ensure_dirs(base, account));
        let index = maildir::index_path(base, account, "INBOX");
        let blocker = maildir::index_path(base, account, "Other");
        let mut row = mime::parse_headers_only(b);
        mime::parse_message(b).update_summary(&mut row);
        row.uid = 42;
        let expected_preview = row.preview.clone();
        maildir::save_index(&blocker, &[row]);
        let stored = maildir::load_index(&blocker);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].uid, 42);
        assert_eq!(stored[0].subject, "Middle");
        assert_eq!(stored[0].preview, expected_preview);
        {
            let db = open(base, account);
            db.exec(&alloc::format!("CREATE UNIQUE INDEX reject_middle ON {table} ({column})")).unwrap();
            db.flush().unwrap();
        }
        let mixed = [(1, "A", a, true), (2, "B", b, false), (3, "C", c, true)];
        let log = session(base, account, false, &mixed);
        assert_eq!(log, "DELE 1 DELE 3 QUIT");
        assert_eq!(maildir::load_index(&index).len(), 2);
        maildir::save_index(&blocker, &[]);
        assert!(maildir::load_index(&blocker).is_empty());
        // Server numbers can change after QUIT. Reusing number 1 must not overwrite A.
        let retry = session(base, account, false, &[(1, "B", b, true)]);
        assert_eq!(retry, "DELE 1 QUIT");
        assert_eq!(session(base, account, false, &[(1, "B", b, false)]), "QUIT");
        let rows = maildir::load_index(&index);
        assert_eq!(rows.len(), 3);
        for (uidl, bytes) in [("A", a), ("B", b), ("C", c)] {
            let row = rows.iter().find(|m| m.message_id == uidl).unwrap();
            let path = maildir::message_path(base, account, "INBOX", row.uid);
            assert_eq!(maildir::load_message(&path).as_deref(), Some(bytes));
        }
        anyos_std::println!("MAIL_POP3 {} mixed={} retry={}", table, log, retry);
    }

    let account = "00000019";
    assert!(maildir::ensure_dirs(base, account));
    let raw = alloc::format!("Subject: Large\r\n\r\n{}\r\n", "abc".repeat(800));
    let index = maildir::index_path(base, account, "INBOX");
    let path = maildir::message_path(base, account, "INBOX", 1);
    {
        let db = open(base, account);
        crate::block_second_chunk(&db);
        db.flush().unwrap();
    }
    for (number, uidl) in [(0, "A"), (7, ""), (7, "bad id"), (7, "a".repeat(71).as_str())] {
        assert_eq!(session(base, account, false, &[(number, uidl, a, false)]), "QUIT");
    }
    assert_eq!(session(base, account, false, &[(7, "empty", b"", false)]), "QUIT");
    let rejected = [(8, "large", raw.as_bytes(), false)];
    assert_eq!(session(base, account, false, &rejected), "QUIT");
    assert!(maildir::load_index(&index).is_empty());
    assert!(maildir::load_message(&path).is_none());
    {
        let db = open(base, account);
        assert_eq!(db.exec("DELETE FROM msg_body_chunk WHERE uid = 15").unwrap(), 1);
        db.flush().unwrap();
    }
    // A directory in the fallback file slot prevents writing or claiming that slot.
    let folder = index.strip_suffix("/index.json").unwrap();
    anyos_std::fs::mkdir(folder);
    anyos_std::fs::mkdir(&alloc::format!("{folder}/messages"));
    anyos_std::fs::mkdir(&path);
    assert_eq!(session(base, account, false, &rejected), "QUIT");
    assert!(maildir::load_index(&index).is_empty());
    assert_eq!(anyos_std::fs::rename(&path, &alloc::format!("{path}.blocked")), 0);
    assert_eq!(session(base, account, true, &[(8, "large", raw.as_bytes(), true)]), "QUIT");
    assert_eq!(maildir::load_index(&index).len(), 1);
    assert_eq!(maildir::load_message(&path).as_deref(), Some(raw.as_bytes()));
    let account = "00000020";
    assert!(maildir::ensure_dirs(base, account));
    let distinct = [(4, "A", a, true), (5, "a", b, true)];
    let repeated = [(7, "a", b, false), (8, "A", a, false)];
    assert_eq!(session(base, account, false, &distinct), "DELE 4 DELE 5 QUIT");
    assert_eq!(session(base, account, false, &repeated), "QUIT");
    assert_eq!(maildir::load_index(&maildir::index_path(base, account, "INBOX")).len(), 2);
    anyos_std::println!("MAIL_POP3_DELIVERY_OK");
}
