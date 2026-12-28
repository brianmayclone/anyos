//! CardDAV synchronisation: pull with three-way merge, optional push.
//!
//! Local data lives in `Store`; the network is only touched outside of the
//! store lock. Per account the base state (last synchronised remote card) is
//! kept in `<store>/.sync/<account>/<id>.base`.
use crate::carddav::{Card, Client, PushError};
use anyos_std::lock::Lock;
use crate::store::{self, Store};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libvcard::merge::{merge, same_content, Policy};
use libvcard::model::*;
use libvcard::vcard::{self, Version};

pub static STORES: Lock<BTreeMap<u16, Store>> = Lock::new(BTreeMap::new());
pub static STATES: Lock<Vec<State>> = Lock::new(Vec::new());
static QUEUE: Lock<Vec<(u16, String)>> = Lock::new(Vec::new());

#[derive(Clone)]
pub struct State {
    pub uid: u16,
    pub id: String,
    pub state: &'static str,
    pub last: u32,
    pub message: String,
}

const AUTO_INTERVAL_MS: u32 = 15 * 60 * 1000;
const RUID: &str = "X-ANYOS-RUID:";

pub fn with_store<R>(uid: u16, f: impl FnOnce(&mut Store) -> R) -> R {
    STORES.with(|m| f(m.entry(uid).or_insert_with(|| Store::open(uid))))
}

pub fn request(uid: u16, id: &str) {
    QUEUE.with(|q| {
        if !q.iter().any(|(u, i)| *u == uid && i == id) {
            q.push((uid, id.into()));
        }
    });
}

pub fn set_state(uid: u16, id: &str, state: &'static str, message: &str, ok: bool) {
    STATES.with(|v| {
        let last = if ok { anyos_std::sys::uptime_ms() / 1000 + 1 } else { 0 };
        match v.iter_mut().find(|s| s.uid == uid && s.id == id) {
            Some(s) => {
                s.state = state;
                s.message = message.into();
                if ok {
                    s.last = last;
                }
            }
            None => v.push(State { uid, id: id.into(), state, last, message: message.into() }),
        }
    });
}

pub fn state_of(uid: u16, id: &str) -> State {
    STATES.with(|v| {
        v.iter().find(|s| s.uid == uid && s.id == id).cloned().unwrap_or(State {
            uid,
            id: id.into(),
            state: "idle",
            last: 0,
            message: String::new(),
        })
    })
}

pub fn secret_name(uid: u16, id: &str) -> String {
    format!("accounts/{}-{}", uid, id)
}

/// Thread entry: serve sync requests and run all accounts every 15 minutes.
pub fn worker() {
    let mut next_auto = anyos_std::sys::uptime_ms().wrapping_add(30_000);
    loop {
        let job = QUEUE.with(|q| if q.is_empty() { None } else { Some(q.remove(0)) });
        let jobs: Vec<(u16, String)> = match job {
            Some(j) => alloc::vec![j],
            None => {
                if anyos_std::sys::uptime_ms().wrapping_sub(next_auto) < 0x8000_0000 {
                    next_auto = anyos_std::sys::uptime_ms().wrapping_add(AUTO_INTERVAL_MS);
                    STORES.with(|m| m.iter().flat_map(|(u, s)| s.accounts.iter().map(move |a| (*u, a.id.clone()))).collect())
                } else {
                    Vec::new()
                }
            }
        };
        if jobs.is_empty() {
            anyos_std::process::sleep(250);
            continue;
        }
        for (uid, id) in jobs {
            set_state(uid, &id, "syncing", "", false);
            match sync_account(uid, &id) {
                Ok(msg) => set_state(uid, &id, "ok", &msg, true),
                Err(e) => set_state(uid, &id, "error", &e, false),
            }
        }
    }
}

struct Linked {
    id: String,
    etag: String,
}

fn base_path(dir: &str, acct: &str, id: &str) -> String {
    format!("{}/.sync/{}/{}.base", dir, acct, id)
}

fn read_base(dir: &str, acct: &str, id: &str) -> Option<Contact> {
    let data = anyos_std::fs::read_to_vec(&base_path(dir, acct, id)).ok()?;
    vcard::parse(&String::from_utf8_lossy(&data)).into_iter().next()
}

fn write_base(dir: &str, acct: &str, id: &str, c: &Contact) {
    let d = format!("{}/.sync", dir);
    let _ = anyos_std::fs::mkdir(&d);
    let d = format!("{}/{}", d, acct);
    let _ = anyos_std::fs::mkdir(&d);
    let mut b = c.clone();
    b.id = id.into();
    let _ = anyos_std::fs::write_bytes(&base_path(dir, acct, id), vcard::write(&b, Version::V3, false).as_bytes());
}

/// vCard as the server should see it: remote UID restored, local-only data removed.
fn outgoing(c: &Contact) -> String {
    let mut o = c.clone();
    if let Some(r) = o.extra.iter().find_map(|x| x.strip_prefix(RUID)) {
        o.id = r.into();
    }
    o.extra.retain(|x| !x.starts_with(RUID));
    vcard::write(&o, Version::V3, false)
}

fn sync_account(uid: u16, id: &str) -> Result<String, String> {
    let cfg = with_store(uid, |s| s.accounts.iter().find(|a| a.id == id).cloned()).ok_or_else(|| String::from("account not found"))?;
    let password = {
        let mut k = libkeyring::Keyring::connect().map_err(|_| String::from("keyring unavailable"))?;
        let p = k.load(&secret_name(uid, id)).map_err(|_| String::from("password not found in keyring"))?;
        String::from_utf8(p).map_err(|_| String::from("invalid password data"))?
    };
    let client = Client::new(&cfg.user, &password);
    let books = client.discover(&cfg.url)?;
    let book_name = format!("carddav:{}", id);

    // Remote state.
    let mut remote: Vec<(usize, crate::carddav::Entry)> = Vec::new();
    for (i, b) in books.iter().enumerate() {
        for e in client.list(b)? {
            remote.push((i, e));
        }
    }
    let remote_hrefs: BTreeSet<&str> = remote.iter().map(|(_, e)| e.href.as_str()).collect();

    // Local state of this account.
    let (dir, local): (String, Vec<Contact>) = with_store(uid, |s| {
        (s.dir.clone(), s.contacts.values().filter(|c| c.book == book_name).cloned().collect())
    });
    let mut linked: BTreeMap<String, Linked> = BTreeMap::new();
    for c in &local {
        if let Some(l) = c.sync.iter().find(|l| l.account == id) {
            linked.insert(l.href.clone(), Linked { id: c.id.clone(), etag: l.etag.clone() });
        }
    }

    let changed: Vec<(usize, String)> = remote
        .iter()
        .filter(|(_, e)| linked.get(&e.href).map_or(true, |l| l.etag != e.etag || e.etag.is_empty()))
        .map(|(i, e)| (*i, e.href.clone()))
        .collect();
    let removed: Vec<String> = linked.keys().filter(|h| !remote_hrefs.contains(h.as_str())).cloned().collect();
    if removed.len() > 5 && removed.len() * 100 > linked.len() * 30 {
        return Err(format!(
            "refusing to delete {} of {} contacts that vanished on the server; check the account",
            removed.len(),
            linked.len()
        ));
    }

    // Pull.
    let (mut added, mut updated, mut deleted, mut pushed) = (0u32, 0u32, 0u32, 0u32);
    let mut notes: Vec<String> = Vec::new();
    let mut cards: Vec<Card> = Vec::new();
    for (bi, b) in books.iter().enumerate() {
        let hrefs: Vec<String> = changed.iter().filter(|(i, _)| *i == bi).map(|(_, h)| h.clone()).collect();
        if !hrefs.is_empty() {
            cards.extend(client.multiget(b, &hrefs)?);
        }
    }
    let mut to_push: Vec<(String, String)> = Vec::new(); // (local id, href)
    for card in cards {
        let Some(mut r) = vcard::parse(&card.text).into_iter().next() else { continue };
        let link = SyncLink { account: id.into(), href: card.href.clone(), etag: card.etag.clone() };
        match linked.get(&card.href) {
            Some(l) => {
                let lid = l.id.clone();
                let two_way = cfg.two_way;
                let res = with_store(uid, |s| -> Option<bool> {
                    let cur = s.contacts.get(&lid)?.clone();
                    let base = read_base(&s.dir, id, &lid).unwrap_or_else(|| cur.clone());
                    let (mut m, conflicts) = merge(&base, &cur, &r, Policy::NewerWins);
                    m.id = cur.id.clone();
                    m.book = cur.book.clone();
                    m.favorite = cur.favorite;
                    m.extra.extend(cur.extra.iter().filter(|x| x.starts_with(RUID)).cloned());
                    m.sync = alloc::vec![link.clone()];
                    let need_push = two_way && !same_content(&m, &r);
                    let _ = conflicts;
                    let mut b = r.clone();
                    b.id = lid.clone();
                    write_base(&s.dir, id, &lid, &b);
                    if !same_content(&m, &cur) || cur.sync.first() != Some(&link) {
                        s.put(m, false);
                    }
                    Some(need_push)
                });
                updated += 1;
                if res == Some(true) {
                    to_push.push((lid, card.href.clone()));
                }
            }
            None => {
                let remote_uid = r.id.clone();
                r.book = book_name.clone();
                r.sync = alloc::vec![link];
                r.favorite = false;
                let created = with_store(uid, |s| {
                    if !store::valid_id(&r.id) || s.contacts.contains_key(&r.id) {
                        r.id = store::new_uuid();
                    }
                    if r.id != remote_uid && !remote_uid.is_empty() {
                        r.extra.push(format!("{}{}", RUID, remote_uid));
                    }
                    let rid = r.id.clone();
                    let mut b = r.clone();
                    b.extra.retain(|x| !x.starts_with(RUID));
                    write_base(&s.dir, id, &rid, &b);
                    s.put(r.clone(), false)
                });
                if created.is_some() {
                    added += 1;
                }
            }
        }
    }

    // Remote deletions.
    for href in &removed {
        let lid = linked[href].id.clone();
        let outcome = with_store(uid, |s| {
            let cur = s.contacts.get(&lid)?.clone();
            let base = read_base(&s.dir, id, &lid);
            let unchanged = base.as_ref().map_or(true, |b| same_content(b, &cur));
            if unchanged {
                // Drop the link first: the server entry is already gone.
                if let Some(c) = s.contacts.get_mut(&lid) {
                    c.sync.clear();
                }
                s.delete(&lid);
                let _ = anyos_std::fs::unlink(&base_path(&s.dir, id, &lid));
                Some(true)
            } else {
                // Edited locally since the last sync: keep it and send it again as new.
                if let Some(mut c) = s.contacts.get(&lid).cloned() {
                    c.sync.clear();
                    s.put(c, false);
                }
                Some(false)
            }
        });
        if outcome == Some(true) {
            deleted += 1;
        }
    }

    if cfg.two_way {
        // Local edits of contacts the server did not change.
        let snapshot: Vec<Contact> = with_store(uid, |s| s.contacts.values().filter(|c| c.book == book_name).cloned().collect());
        for c in &snapshot {
            match c.sync.iter().find(|l| l.account == id) {
                Some(l) => {
                    if to_push.iter().any(|(i, _)| *i == c.id) {
                        continue;
                    }
                    let base = with_store(uid, |s| read_base(&s.dir, id, &c.id));
                    if base.as_ref().is_some_and(|b| !same_content(b, c)) {
                        to_push.push((c.id.clone(), l.href.clone()));
                    }
                }
                None => to_push.push((c.id.clone(), String::new())),
            }
        }
        for (cid, href) in to_push {
            let Some(c) = with_store(uid, |s| s.contacts.get(&cid).cloned()) else { continue };
            let target = if href.is_empty() {
                let b = books.first().ok_or_else(|| String::from("no address book"))?;
                format!("{}/{}.vcf", b.url.trim_end_matches('/'), cid)
            } else {
                href.clone()
            };
            let etag = c.sync.iter().find(|l| l.account == id).map(|l| l.etag.clone());
            let etag_ref = if href.is_empty() { None } else { etag.as_deref().or(Some("")) };
            match client.put(&target, &outgoing(&c), etag_ref) {
                Ok(new_etag) => {
                    pushed += 1;
                    with_store(uid, |s| {
                        if let Some(mut cur) = s.contacts.get(&cid).cloned() {
                            cur.sync = alloc::vec![SyncLink { account: id.into(), href: target.clone(), etag: new_etag }];
                            write_base(&s.dir, id, &cid, &cur);
                            s.put(cur, false);
                        }
                    });
                }
                Err(PushError::Conflict) => notes.push(format!("{}: changed on the server, will merge next run", c.display())),
                Err(PushError::Other(e)) => return Err(e),
            }
        }
        // Deletions made locally.
        let path = format!("{}/.sync/{}/deleted.tsv", dir, id);
        if let Ok(t) = anyos_std::fs::read_to_vec(&path) {
            let mut left = String::new();
            for l in String::from_utf8_lossy(&t).lines() {
                let Some((href, etag)) = l.split_once('\t') else { continue };
                match client.delete(href, etag) {
                    Ok(()) => deleted += 1,
                    Err(_) => {
                        left.push_str(l);
                        left.push('\n');
                    }
                }
            }
            if left.is_empty() {
                let _ = anyos_std::fs::unlink(&path);
            } else {
                let _ = anyos_std::fs::write_bytes(&path, left.as_bytes());
            }
        }
    }

    let mut msg = format!("{} new, {} updated, {} removed", added, updated, deleted);
    if cfg.two_way {
        msg.push_str(&format!(", {} sent", pushed));
    }
    if let Some(n) = notes.first() {
        msg.push_str(&format!(" ({}{})", n, if notes.len() > 1 { ", ..." } else { "" }));
    }
    Ok(msg)
}

/// Contacts imported from `account`.
pub fn account_contacts(s: &Store, id: &str) -> u32 {
    let book = format!("carddav:{}", id);
    s.contacts.values().filter(|c| c.book == book).count() as u32
}
