// SPDX-License-Identifier: MIT
//! Offline Exchange listing, with a rejected item at the first map checkpoint.
use crate::{
    exchange_index::{refresh, store},
    maildir,
    message::{MessageSummary, FLAG_FLAGGED, FLAG_SEEN},
    remote_map::MessageMap,
};
use alloc::{format, string::String};

fn reject(base: &str, account: &str, row: MessageSummary, key: &str) -> String {
    let path = maildir::index_path(base, account, "Blocker");
    assert!(maildir::save_index(&path, &[row]));
    let db =
        libdb_client::Database::open(&format!("{base}/accounts/{account}/mailindex.db")).unwrap();
    db.exec(&format!("CREATE UNIQUE INDEX reject_row ON {key}"))
        .unwrap();
    db.flush().unwrap();
    path
}

fn raw(n: usize) -> String {
    format!("Subject: Item {n}\r\n\r\nOriginal {n}\r\n")
}

fn fetch(
    base: &str,
    account: &str,
    map: &mut MessageMap,
    n: usize,
    flags: u32,
) -> Option<MessageSummary> {
    let data = raw(n);
    let mut row = crate::mime::parse_headers_only(data.as_bytes());
    row.flags = flags;
    store(
        base,
        account,
        "INBOX",
        map,
        &format!("remote-{n}"),
        row,
        data.as_bytes(),
    )
}

fn listing(base: &str) {
    let account = "00000022";
    assert!(maildir::ensure_dirs(base, account));
    let index = maildir::index_path(base, account, "INBOX");
    let mut block = crate::mime::parse_headers_only(raw(20).as_bytes());
    block.uid = 99;
    let blocker = reject(base, account, block, "msg_head (subject)");
    let mut uids = [0; 22];
    let mut map = MessageMap::load(base, account);
    uids[0] = fetch(base, account, &mut map, 0, FLAG_SEEN).unwrap().uid;
    map.save();
    for retry in [false, true] {
        let mut map = MessageMap::load(base, account);
        let mut fetched = 0;
        for n in 1..=21 {
            if map.contains_remote(&format!("remote-{n}")) {
                continue;
            }
            fetched += 1;
            let stored = fetch(base, account, &mut map, n, FLAG_SEEN);
            if !retry && n == 20 {
                assert!(stored.is_none());
                map.save();
                let reopened = MessageMap::load(base, account);
                assert!(!reopened.contains_remote("remote-20"));
                assert_eq!(reopened.uid_of("remote-19"), Some(uids[19]));
            } else {
                assert_eq!(uids[n], 0);
                uids[n] = stored.unwrap().uid;
            }
        }
        map.save();
        assert_eq!(fetched, if retry { 1 } else { 21 });
        let saved = MessageMap::load(base, account);
        let rows = maildir::load_index(&index);
        assert_eq!(rows.len(), if retry { 22 } else { 21 });
        for (n, &uid) in uids.iter().enumerate() {
            if !retry && n == 20 {
                continue;
            }
            assert_eq!(saved.uid_of(&format!("remote-{n}")), Some(uid));
            let row = rows.iter().find(|r| r.uid == uid).unwrap();
            assert_eq!(row.subject, format!("Item {n}"));
            assert_eq!(row.flags, FLAG_SEEN);
            let path = maildir::message_path(base, account, "INBOX", uid);
            assert_eq!(
                maildir::load_message(&path).as_deref(),
                Some(raw(n).as_bytes())
            );
        }
        anyos_std::println!(
            "MAIL_EXCHANGE_LIST fetched={} originals={}",
            fetched,
            rows.len()
        );
        if !retry {
            assert!(maildir::save_index(&blocker, &[]));
        }
    }
}

fn changes(base: &str) {
    let account = "00000023";
    assert!(maildir::ensure_dirs(base, account));
    let mut map = MessageMap::load(base, account);
    let mut keep = fetch(base, account, &mut map, 1, 0).unwrap();
    let gone = fetch(base, account, &mut map, 2, FLAG_FLAGGED).unwrap();
    map.save();
    let mut block = MessageSummary::new();
    block.uid = 99;
    block.flags = FLAG_SEEN;
    let blocker = reject(base, account, block, "msg_meta (flags)");
    keep.flags = FLAG_SEEN;
    let index = maildir::index_path(base, account, "INBOX");
    let body = |uid| maildir::load_message(&maildir::message_path(base, account, "INBOX", uid));
    for retry in [false, true] {
        let mut map = MessageMap::load(base, account);
        assert_eq!(
            refresh(
                base,
                account,
                "INBOX",
                &mut map,
                core::slice::from_ref(&keep),
                &[gone.uid]
            ),
            retry
        );
        map.save();
        let saved = MessageMap::load(base, account);
        let rows = maildir::load_index(&index);
        assert_eq!(saved.uid_of("remote-1"), Some(keep.uid));
        assert_eq!(body(keep.uid).as_deref(), Some(raw(1).as_bytes()));
        assert_eq!(
            rows.iter().find(|m| m.uid == keep.uid).unwrap().is_seen(),
            retry
        );
        if !retry {
            assert_eq!(rows.len(), 2);
            assert!(rows
                .iter()
                .find(|m| m.uid == gone.uid)
                .unwrap()
                .is_flagged());
            assert_eq!(saved.uid_of("remote-2"), Some(gone.uid));
            assert_eq!(body(gone.uid).as_deref(), Some(raw(2).as_bytes()));
            assert!(maildir::save_index(&blocker, &[]));
        } else {
            assert_eq!(rows.len(), 1);
            assert!(!saved.contains_remote("remote-2"));
            assert!(body(gone.uid).is_none());
        }
    }
    let mut map = MessageMap::load(base, account);
    let next = fetch(base, account, &mut map, 3, 0).unwrap();
    assert!(next.uid > gone.uid);
    anyos_std::println!(
        "MAIL_EXCHANGE_REFRESH_OK removed={} next={}",
        gone.uid,
        next.uid
    );
}

pub fn check(base: &str) {
    listing(base);
    changes(base);
}
