// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! contactsd — central per-user address book (see docs/contacts.md).
//!
//! Clients talk to the `contactsd` pipe with one request line per call
//! (`tid \t reply-pipe \t VERB \t args…`) and read `ROW`/`GRP`/… lines closed
//! by `OK` or `ERR`. The caller's UID and application id come from the kernel.
#![no_std]
#![no_main]

mod carddav;
mod lock;
mod store;
mod sync;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use libsvc::ServiceLifecycle;
use libvcard::escape::{escape, unescape};
use libvcard::model::*;
use libvcard::vcard::{self, Version};
use store::Store;
use sync::{with_store, STORES};

anyos_std::entry!(main);

const THREAD_SIZE: usize = 80;
const MAX_PENDING: usize = 16 * 1024 * 1024;
const ACL_PATH: &str = "/System/etc/contactsd/acl.conf";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Access {
    Read,
    Write,
    Admin,
}

fn main() {
    let _ = anyos_std::fs::mkdir(store::ROOT);
    let _ = anyos_std::fs::chmod(store::ROOT, 0o700);
    let mut lifecycle = ServiceLifecycle::connect("contactsd").ok();
    if let Some(l) = lifecycle.as_mut() {
        let _ = l.notify_starting();
    }
    let pipe = anyos_std::ipc::pipe_create("contactsd");
    if pipe == 0 || pipe == u32::MAX {
        anyos_std::println!("contactsd: cannot create pipe");
        return;
    }
    let _ = libhttp_client::init();
    preload();
    // Discovery reads this metadata without starting the MCP adapter.
    const CATALOG: &libconf_schema::RegistryManifest<'static> =
        &libconf_schema::mcp_provider("mcp/providers/contacts", 1,
            &[libconf_schema::default_bool("enabled", true),
              libconf_schema::default_string("descriptor", include_str!("../../../../apps/contacts/mcp.json"))], &[]);
    if libconf_schema::ServiceSchema::new("contactsd", CATALOG).register().is_err() {
        anyos_std::println!("contactsd: MCP registration unavailable");
    }
    match anyos_std::process::Thread::spawn_with_stack(sync::worker, 256 * 1024, "contactsd-sync") {
        Ok(t) => core::mem::forget(t),
        Err(_) => anyos_std::println!("contactsd: sync thread unavailable"),
    }
    anyos_std::println!("contactsd: ready");
    if let Some(l) = lifecycle.as_mut() {
        let _ = l.notify_ready();
        let _ = l.set_health("ready");
    }
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let mut buf = [0u8; 4096];
        let n = anyos_std::ipc::pipe_read(pipe, &mut buf);
        if n == u32::MAX {
            return;
        }
        if n == 0 {
            if anyos_std::ipc::pipe_wait_readable(pipe) != 1 {
                return;
            }
            continue;
        }
        pending.extend_from_slice(&buf[..n as usize]);
        while let Some(pos) = pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = pending.drain(..=pos).collect();
            if let Ok(s) = core::str::from_utf8(&line[..line.len() - 1]) {
                handle(s);
            }
        }
        if pending.len() > MAX_PENDING {
            pending.clear();
        }
    }
}

/// Load the stores of users that have accounts, so scheduled sync works after boot.
fn preload() {
    let mut buf = alloc::vec![0u8; 64 * 128];
    let n = anyos_std::fs::readdir(store::ROOT, &mut buf);
    if n == u32::MAX {
        return;
    }
    for e in buf.chunks_exact(64).take(n as usize) {
        let len = (e[1] as usize).min(56);
        if let Some(uid) = core::str::from_utf8(&e[8..8 + len]).ok().and_then(|s| s.parse::<u16>().ok()) {
            with_store(uid, |_| ());
        }
    }
}

// ───────────────────────────── identity / ACL ─────────────────────────────

fn identity(tid: u32) -> Option<(u16, String)> {
    let mut b = alloc::vec![0u8; THREAD_SIZE * 256];
    let n = anyos_std::sys::sysinfo(1, &mut b) as usize;
    let mut uid = None;
    for row in b[..n.min(256) * THREAD_SIZE].chunks_exact(THREAD_SIZE) {
        if u32::from_le_bytes(row[0..4].try_into().ok()?) == tid && row[5] <= 2 && row[32..36] != [0; 4] {
            uid = Some(u16::from_le_bytes([row[56], row[57]]));
            break;
        }
    }
    let uid = uid?;
    // The kernel rejects buffers smaller than 72 bytes (app id, uid, caps).
    let mut id = [0u8; 72];
    id[..4].copy_from_slice(&tid.to_le_bytes());
    if anyos_std::sys::sysinfo(9, &mut id) == u32::MAX {
        return None;
    }
    if u16::from_le_bytes([id[64], id[65]]) != uid {
        return None;
    }
    let end = id[..64].iter().position(|b| *b == 0).unwrap_or(64);
    let app = core::str::from_utf8(&id[..end]).ok()?;
    if app.is_empty() { None } else { Some((uid, app.into())) }
}

/// `app-id=ro|rw|admin` lines; `*` is the default for unlisted apps.
fn access_for(app: &str) -> Access {
    let mut default = Access::Read;
    let mut found = match app {
        "com.anyos.contacts" => Some(Access::Admin),
        "com.anyos.anymail" => Some(Access::Write),
        _ => None,
    };
    if let Ok(t) = anyos_std::fs::read_to_vec(ACL_PATH) {
        for l in String::from_utf8_lossy(&t).lines() {
            let Some((k, v)) = l.split_once('=') else { continue };
            let level = match v.trim() {
                "admin" => Access::Admin,
                "rw" => Access::Write,
                "ro" => Access::Read,
                _ => continue,
            };
            if k.trim() == "*" {
                default = level;
            } else if k.trim() == app {
                found = Some(level);
            }
        }
    }
    found.unwrap_or(default)
}

// ───────────────────────────── transport ─────────────────────────────

fn send(reply: &str, text: &str) {
    let p = anyos_std::ipc::pipe_open(reply);
    if p == 0 || p == u32::MAX {
        return;
    }
    let mut data = text.as_bytes();
    let deadline = anyos_std::sys::uptime_ms().wrapping_add(5_000);
    while !data.is_empty() {
        let n = anyos_std::ipc::pipe_write(p, data);
        if n == u32::MAX {
            return;
        }
        data = &data[(n as usize).min(data.len())..];
        if n == 0 {
            if anyos_std::sys::uptime_ms().wrapping_sub(deadline) < 0x8000_0000 {
                return; // client stopped reading
            }
            anyos_std::process::sleep(2);
        }
    }
}

fn valid_reply(tid: u32, s: &str) -> bool {
    s.starts_with(&format!("contacts-{}-", tid)) && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn rows(cs: &[&Contact], with_photo: bool) -> String {
    let mut out = String::new();
    for c in cs {
        let mut c = (*c).clone();
        if !with_photo {
            c.photo.clear();
        }
        out.push_str("ROW\t");
        out.push_str(&escape(&vcard::write(&c, Version::V3, true)));
        out.push('\n');
    }
    out
}

fn handle(line: &str) {
    let mut f = line.split('\t');
    let Some(tid) = f.next().and_then(|s| s.parse::<u32>().ok()) else { return };
    let Some(reply) = f.next() else { return };
    if !valid_reply(tid, reply) {
        return;
    }
    let Some((uid, app)) = identity(tid) else {
        send(reply, "ERR\tforbidden\n");
        return;
    };
    let verb = f.next().unwrap_or("");
    let args: Vec<&str> = f.collect();
    let need = match verb {
        "VER" | "LIST" | "GET" | "SEARCH" | "FIND" | "GROUPS" | "EXPORT" | "DUPES" => Access::Read,
        "PUT" | "DEL" | "GSET" | "GDEL" | "GREN" | "IMPORT" | "MERGE" | "FIRSTRUN" => Access::Write,
        "ACCT_LIST" => Access::Read,
        "ACCT_ADD" | "ACCT_DEL" | "ACCT_MODE" | "SYNC" => Access::Admin,
        _ => {
            send(reply, "ERR\tinvalid\n");
            return;
        }
    };
    if access_for(&app) < need {
        send(reply, "ERR\tforbidden\n");
        return;
    }
    let out = dispatch(uid, verb, &args);
    send(reply, &out);
}

fn arg(args: &[&str], i: usize) -> String {
    unescape(args.get(i).copied().unwrap_or(""))
}

fn err(code: &str) -> String {
    format!("ERR\t{}\n", code)
}

fn dispatch(uid: u16, verb: &str, a: &[&str]) -> String {
    match verb {
        "VER" => format!("OK\t{}\n", store::SEQ.load(core::sync::atomic::Ordering::Relaxed)),
        "LIST" => {
            let (book, group) = (arg(a, 0), arg(a, 1));
            with_store(uid, |s| {
                let list = s.sorted(|c| {
                    (book == "*" || c.book == book)
                        && match group.as_str() {
                            "*" => true,
                            "\u{1}FAV" => c.favorite,
                            g => c.in_group(g),
                        }
                });
                format!("{}OK\n", rows(&list, false))
            })
        }
        "GET" => with_store(uid, |s| match s.contacts.get(&arg(a, 0)) {
            Some(c) => format!("{}OK\n", rows(&[c], true)),
            None => err("not_found"),
        }),
        "SEARCH" => {
            let q = lower(arg(a, 0).trim());
            let limit = a.get(1).and_then(|x| x.parse::<usize>().ok()).unwrap_or(50).min(500);
            with_store(uid, |s| {
                let mut list = s.sorted(|c| c.matches(&q));
                list.truncate(limit);
                format!("{}OK\n", rows(&list, false))
            })
        }
        "FIND" => {
            let v = arg(a, 1);
            with_store(uid, |s| {
                let list = if a.first() == Some(&"mail") { s.find_email(&v) } else { s.find_phone(&v) };
                format!("{}OK\n", rows(&list, false))
            })
        }
        "PUT" => {
            let text = arg(a, 0);
            let Some(mut c) = vcard::parse(&text).into_iter().next() else { return err("invalid") };
            if c.photo.len() > 2 * 1024 * 1024 {
                c.photo.clear();
            }
            with_store(uid, |s| {
                // Sync links are owned by the sync engine; never let a client forge them.
                match s.contacts.get(&c.id) {
                    Some(old) => {
                        c.sync = old.sync.clone();
                        c.book = old.book.clone();
                        c.extra.retain(|x| !x.starts_with("X-ANYOS-RUID:"));
                        c.extra.extend(old.extra.iter().filter(|x| x.starts_with("X-ANYOS-RUID:")).cloned());
                    }
                    None => {
                        c.sync.clear();
                        if c.book != "local" {
                            c.book = "local".into();
                        }
                    }
                }
                match s.put(c, true) {
                    Some(id) => format!("OK\t{}\n", id),
                    None => err("io"),
                }
            })
        }
        "DEL" => with_store(uid, |s| if s.delete(&arg(a, 0)) { String::from("OK\n") } else { err("not_found") }),
        "GROUPS" => with_store(uid, |s| {
            let mut o = String::new();
            for g in &s.groups {
                o.push_str(&format!("GRP\t{}\t{:08x}\t{}\t{}\n", escape(&g.name), g.color, escape(&g.icon), s.group_count(&g.name)));
            }
            o.push_str("OK\n");
            o
        }),
        "GSET" => {
            let name = arg(a, 0);
            let color = a.get(1).and_then(|c| u32::from_str_radix(c, 16).ok()).unwrap_or(0xFF0A84FF);
            if name.trim().is_empty() || name.len() > 64 {
                return err("invalid");
            }
            with_store(uid, |s| s.set_group(name.trim(), color | 0xFF000000, &arg(a, 2)));
            String::from("OK\n")
        }
        "GDEL" => {
            with_store(uid, |s| s.delete_group(&arg(a, 0)));
            String::from("OK\n")
        }
        "GREN" => {
            let (from, to) = (arg(a, 0), arg(a, 1));
            if with_store(uid, |s| s.rename_group(&from, to.trim())) { String::from("OK\n") } else { err("invalid") }
        }
        "IMPORT" => {
            let policy = a.get(1).copied().unwrap_or("skip");
            let data = arg(a, 2);
            let cards = match a.first().copied() {
                Some("csv") => libvcard::csv::import(&data).0,
                _ => vcard::parse(&data),
            };
            if cards.is_empty() {
                return err("invalid");
            }
            let (x, y, z) = with_store(uid, |s| s.import(cards, policy));
            format!("OK\t{}\t{}\t{}\n", x, y, z)
        }
        "EXPORT" => {
            let group = arg(a, 1);
            let out = with_store(uid, |s| {
                let list: Vec<Contact> = s
                    .sorted(|c| group == "*" || c.in_group(&group))
                    .into_iter()
                    .map(|c| c.clone())
                    .collect();
                if a.first() == Some(&"csv") { libvcard::csv::export(&list) } else { vcard::write_all(&list, Version::V3) }
            });
            let mut o = String::new();
            // 32 KiB chunks keep individual lines small.
            let mut start = 0;
            while start < out.len() {
                let mut end = (start + 32 * 1024).min(out.len());
                while !out.is_char_boundary(end) {
                    end += 1;
                }
                o.push_str(&format!("DATA\t{}\n", escape(&out[start..end])));
                start = end;
            }
            o.push_str("OK\n");
            o
        }
        "DUPES" => with_store(uid, |s| {
            let mut o = String::new();
            for (x, y) in s.duplicates() {
                o.push_str(&format!("DUP\t{}\t{}\n", x, y));
            }
            o.push_str("OK\n");
            o
        }),
        "MERGE" => {
            let (keep, drop) = (arg(a, 0), arg(a, 1));
            if with_store(uid, |s| s.merge_into(&keep, &drop)) { String::from("OK\n") } else { err("not_found") }
        }
        // First start of the Contacts app: ask once whether to create sample contacts.
        "FIRSTRUN" => with_store(uid, |s| {
            let marker = format!("{}/.welcome", s.dir);
            if a.first() == Some(&"done") {
                let _ = anyos_std::fs::write_bytes(&marker, b"1");
                return String::from("OK\n");
            }
            let seen = anyos_std::fs::read_to_vec(&marker).is_ok();
            format!("OK\t{}\n", u8::from(!seen && s.contacts.is_empty()))
        }),
        "ACCT_LIST" => with_store(uid, |s| {
            let mut o = String::new();
            for acc in &s.accounts {
                let st = sync::state_of(uid, &acc.id);
                o.push_str(&format!(
                    "ACC\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    acc.id,
                    escape(&acc.name),
                    escape(&acc.url),
                    escape(&acc.user),
                    if acc.two_way { "two-way" } else { "import" },
                    st.state,
                    st.last,
                    escape(&st.message),
                    sync::account_contacts(s, &acc.id)
                ));
            }
            o.push_str("OK\n");
            o
        }),
        "ACCT_ADD" => {
            let (name, url, user, password) = (arg(a, 0), arg(a, 1), arg(a, 2), arg(a, 3));
            let two_way = a.get(4) == Some(&"two-way");
            if !url.starts_with("https://") || name.is_empty() || user.is_empty() || url.len() > 512 {
                return err("invalid");
            }
            let id = store::new_uuid()[..8].to_string();
            // Fail closed: without the keyring there is no place for the password.
            let stored = libkeyring::Keyring::connect()
                .and_then(|mut k| k.store(&sync::secret_name(uid, &id), password.as_bytes()))
                .is_ok();
            if !stored {
                return err("keyring");
            }
            with_store(uid, |s| {
                s.accounts.push(store::AccountCfg { id: id.clone(), name, url, user, two_way });
                s.save_accounts();
            });
            store::bump();
            sync::request(uid, &id);
            format!("OK\t{}\n", id)
        }
        "ACCT_DEL" => {
            let id = arg(a, 0);
            let delete_contacts = a.get(1) == Some(&"delete");
            if let Ok(mut k) = libkeyring::Keyring::connect() {
                let _ = k.delete(&sync::secret_name(uid, &id));
            }
            with_store(uid, |s| {
                s.accounts.retain(|x| x.id != id);
                s.save_accounts();
                let book = format!("carddav:{}", id);
                let ids: Vec<String> = s.contacts.values().filter(|c| c.book == book).map(|c| c.id.clone()).collect();
                for cid in ids {
                    if delete_contacts {
                        s.delete(&cid);
                    } else if let Some(mut c) = s.contacts.get(&cid).cloned() {
                        c.book = "local".into();
                        c.sync.clear();
                        c.extra.retain(|x| !x.starts_with("X-ANYOS-RUID:"));
                        s.put(c, false);
                    }
                }
                remove_tree(&format!("{}/.sync/{}", s.dir, id));
            });
            store::bump();
            String::from("OK\n")
        }
        "ACCT_MODE" => {
            let id = arg(a, 0);
            let two = a.get(1) == Some(&"two-way");
            with_store(uid, |s| {
                if let Some(x) = s.accounts.iter_mut().find(|x| x.id == id) {
                    x.two_way = two;
                }
                s.save_accounts();
            });
            String::from("OK\n")
        }
        "SYNC" => {
            let id = arg(a, 0);
            let ids: Vec<String> = with_store(uid, |s| {
                s.accounts.iter().filter(|x| id == "*" || x.id == id).map(|x| x.id.clone()).collect()
            });
            for i in ids {
                sync::request(uid, &i);
            }
            String::from("OK\n")
        }
        _ => err("invalid"),
    }
}

fn remove_tree(dir: &str) {
    let mut buf = alloc::vec![0u8; 64 * 512];
    let n = anyos_std::fs::readdir(dir, &mut buf);
    if n != u32::MAX {
        for e in buf.chunks_exact(64).take(n as usize) {
            let len = (e[1] as usize).min(56);
            if let Ok(name) = core::str::from_utf8(&e[8..8 + len]) {
                let p = format!("{}/{}", dir, name);
                if e[0] != 0 { remove_tree(&p) } else { let _ = anyos_std::fs::unlink(&p); }
            }
        }
    }
    let _ = anyos_std::fs::unlink(dir);
}

#[allow(dead_code)]
fn _keep(_: &Store) {
    let _ = &STORES;
}
