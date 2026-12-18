// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Client for `contactsd`, the central per-user address book.
//!
//! ```ignore
//! let mut c = libcontacts::Contacts::connect()?;
//! for contact in c.search("mül", 20)? { /* autocomplete */ }
//! let mut anna = c.get(&id)?;       // always edit a contact obtained via get()
//! anna.title = "CEO".into();
//! c.save(&anna)?;
//! ```
//!
//! List/search results omit photos; use [`Contacts::get`] to read or edit a
//! contact completely (saving a list result would drop its photo).
#![cfg_attr(not(feature = "host"), no_std)]
extern crate alloc;

use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};
use libvcard::escape::{escape, unescape};
use libvcard::vcard::{self, Version};

pub use libvcard::{Address, Contact, Kind, Labeled};

const PIPE: &str = "contactsd";
static SEQ: AtomicU32 = AtomicU32::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// `contactsd` is not running or did not answer in time.
    Unavailable,
    /// The calling application is not allowed to do this.
    Denied,
    NotFound,
    Invalid,
    /// Credentials could not be stored (keyring unavailable).
    Keyring,
    Protocol,
}

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter<'a> {
    All,
    Favorites,
    Group(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// ARGB colour.
    pub color: u32,
    /// Tabler icon name.
    pub icon: String,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Vcf,
    Csv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportPolicy {
    /// Skip contacts that already exist.
    Skip,
    /// Merge into the existing contact.
    Merge,
    /// Always create new contacts.
    AddAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImportReport {
    pub added: u32,
    pub merged: u32,
    pub skipped: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Pull only; local edits are never sent to the server.
    ImportOnly,
    TwoWay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub url: String,
    pub user: String,
    pub mode: SyncMode,
    /// `idle`, `syncing`, `ok` or `error`.
    pub state: String,
    /// Uptime seconds of the last successful sync (0 = never).
    pub last_sync: u32,
    pub message: String,
    pub contacts: u32,
}

pub struct Contacts {
    req: u32,
    reply: u32,
    reply_name: String,
}

impl Contacts {
    pub fn connect() -> Result<Self> {
        let req = anyos_std::ipc::pipe_open(PIPE);
        if req == 0 || req == u32::MAX {
            return Err(Error::Unavailable);
        }
        let reply_name = format!("contacts-{}-{}", current_tid(), SEQ.fetch_add(1, Ordering::Relaxed));
        let reply = anyos_std::ipc::pipe_create(&reply_name);
        if reply == 0 || reply == u32::MAX {
            return Err(Error::Unavailable);
        }
        Ok(Self { req, reply, reply_name })
    }

    /// Change counter. Poll it (cheap) and reload lists when it changes.
    pub fn version(&mut self) -> Result<u32> {
        let r = self.call("VER", 3_000)?;
        r.ok.get(0).and_then(|s| s.parse().ok()).ok_or(Error::Protocol)
    }

    pub fn list(&mut self, book: Option<&str>, filter: Filter) -> Result<Vec<Contact>> {
        let f = match filter {
            Filter::All => String::from("*"),
            Filter::Favorites => String::from("\u{1}FAV"),
            Filter::Group(g) => String::from(g),
        };
        self.rows(&format!("LIST\t{}\t{}", escape(book.unwrap_or("*")), escape(&f)))
    }

    pub fn get(&mut self, id: &str) -> Result<Contact> {
        self.rows(&format!("GET\t{}", escape(id)))?.into_iter().next().ok_or(Error::NotFound)
    }

    pub fn search(&mut self, query: &str, limit: u32) -> Result<Vec<Contact>> {
        self.rows(&format!("SEARCH\t{}\t{}", escape(query), limit))
    }

    pub fn find_by_email(&mut self, email: &str) -> Result<Vec<Contact>> {
        self.rows(&format!("FIND\tmail\t{}", escape(email)))
    }

    pub fn find_by_phone(&mut self, phone: &str) -> Result<Vec<Contact>> {
        self.rows(&format!("FIND\ttel\t{}", escape(phone)))
    }

    /// Create (empty `id`) or update a contact. Returns its id.
    pub fn save(&mut self, c: &Contact) -> Result<String> {
        let card = vcard::write(c, Version::V3, true);
        let r = self.call(&format!("PUT\t{}", escape(&card)), 10_000)?;
        r.ok.get(0).cloned().ok_or(Error::Protocol)
    }

    pub fn delete(&mut self, id: &str) -> Result<()> {
        self.call(&format!("DEL\t{}", escape(id)), 5_000).map(|_| ())
    }

    pub fn groups(&mut self) -> Result<Vec<Group>> {
        let r = self.call("GROUPS", 5_000)?;
        Ok(r.lines("GRP")
            .filter_map(|f| {
                Some(Group {
                    name: unescape(f.get(0)?),
                    color: u32::from_str_radix(f.get(1)?, 16).ok()?,
                    icon: unescape(f.get(2)?),
                    count: f.get(3)?.parse().ok()?,
                })
            })
            .collect())
    }

    pub fn set_group(&mut self, name: &str, color: u32, icon: &str) -> Result<()> {
        self.call(&format!("GSET\t{}\t{:08x}\t{}", escape(name), color, escape(icon)), 5_000).map(|_| ())
    }

    pub fn delete_group(&mut self, name: &str) -> Result<()> {
        self.call(&format!("GDEL\t{}", escape(name)), 10_000).map(|_| ())
    }

    pub fn rename_group(&mut self, from: &str, to: &str) -> Result<()> {
        self.call(&format!("GREN\t{}\t{}", escape(from), escape(to)), 10_000).map(|_| ())
    }

    pub fn import(&mut self, fmt: Format, policy: ImportPolicy, data: &str) -> Result<ImportReport> {
        let f = if fmt == Format::Vcf { "vcf" } else { "csv" };
        let p = match policy {
            ImportPolicy::Skip => "skip",
            ImportPolicy::Merge => "merge",
            ImportPolicy::AddAll => "add",
        };
        let r = self.call(&format!("IMPORT\t{}\t{}\t{}", f, p, escape(data)), 60_000)?;
        let n = |i: usize| r.ok.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
        Ok(ImportReport { added: n(0), merged: n(1), skipped: n(2) })
    }

    pub fn export(&mut self, fmt: Format, group: Option<&str>) -> Result<String> {
        let f = if fmt == Format::Vcf { "vcf" } else { "csv" };
        let r = self.call(&format!("EXPORT\t{}\t{}", f, escape(group.unwrap_or("*"))), 60_000)?;
        let mut out = String::new();
        for f in r.lines("DATA") {
            out.push_str(&unescape(f.get(0).map(String::as_str).unwrap_or("")));
        }
        Ok(out)
    }

    /// Pairs of contact ids that look like duplicates.
    pub fn duplicates(&mut self) -> Result<Vec<(String, String)>> {
        let r = self.call("DUPES", 10_000)?;
        Ok(r.lines("DUP").filter_map(|f| Some((f.get(0)?.clone(), f.get(1)?.clone()))).collect())
    }

    /// Fold `drop` into `keep` and delete `drop`.
    pub fn merge(&mut self, keep: &str, drop: &str) -> Result<()> {
        self.call(&format!("MERGE\t{}\t{}", escape(keep), escape(drop)), 10_000).map(|_| ())
    }

    pub fn accounts(&mut self) -> Result<Vec<Account>> {
        let r = self.call("ACCT_LIST", 5_000)?;
        Ok(r.lines("ACC")
            .filter_map(|f| {
                Some(Account {
                    id: f.get(0)?.clone(),
                    name: unescape(f.get(1)?),
                    url: unescape(f.get(2)?),
                    user: unescape(f.get(3)?),
                    mode: if f.get(4)? == "two-way" { SyncMode::TwoWay } else { SyncMode::ImportOnly },
                    state: f.get(5)?.clone(),
                    last_sync: f.get(6)?.parse().ok()?,
                    message: unescape(f.get(7)?),
                    contacts: f.get(8).and_then(|s| s.parse().ok()).unwrap_or(0),
                })
            })
            .collect())
    }

    /// Add a CardDAV account. The password goes to the keyring, never to disk.
    pub fn add_account(&mut self, name: &str, url: &str, user: &str, password: &str, mode: SyncMode) -> Result<String> {
        let m = if mode == SyncMode::TwoWay { "two-way" } else { "import" };
        let r = self.call(
            &format!("ACCT_ADD\t{}\t{}\t{}\t{}\t{}", escape(name), escape(url), escape(user), escape(password), m),
            15_000,
        )?;
        r.ok.get(0).cloned().ok_or(Error::Protocol)
    }

    pub fn remove_account(&mut self, id: &str, delete_contacts: bool) -> Result<()> {
        self.call(&format!("ACCT_DEL\t{}\t{}", id, if delete_contacts { "delete" } else { "keep" }), 15_000).map(|_| ())
    }

    pub fn set_account_mode(&mut self, id: &str, mode: SyncMode) -> Result<()> {
        let m = if mode == SyncMode::TwoWay { "two-way" } else { "import" };
        self.call(&format!("ACCT_MODE\t{}\t{}", id, m), 5_000).map(|_| ())
    }

    /// True on the very first start (no contacts yet, welcome not shown before).
    pub fn first_run(&mut self) -> Result<bool> {
        let r = self.call("FIRSTRUN", 5_000)?;
        Ok(r.ok.get(0).map(|s| s == "1").unwrap_or(false))
    }

    /// Remember that the welcome question was answered.
    pub fn finish_first_run(&mut self) -> Result<()> {
        self.call("FIRSTRUN\tdone", 5_000).map(|_| ())
    }

    /// Start a sync run in the background (`None` = all accounts).
    pub fn sync_now(&mut self, id: Option<&str>) -> Result<()> {
        self.call(&format!("SYNC\t{}", id.unwrap_or("*")), 5_000).map(|_| ())
    }

    fn rows(&mut self, cmd: &str) -> Result<Vec<Contact>> {
        let r = self.call(cmd, 20_000)?;
        let mut out = Vec::new();
        for f in r.lines("ROW") {
            let text = unescape(f.get(0).map(String::as_str).unwrap_or(""));
            out.extend(vcard::parse(&text));
        }
        Ok(out)
    }

    fn call(&mut self, command: &str, timeout_ms: u32) -> Result<Reply> {
        let tid = current_tid();
        let line = format!("{}\t{}\t{}\n", tid, self.reply_name, command);
        // Drop stale replies from an earlier timed-out call.
        let mut junk = [0u8; 512];
        while matches!(anyos_std::ipc::pipe_read(self.reply, &mut junk), n if n != 0 && n != u32::MAX) {}
        write_all(self.req, line.as_bytes(), timeout_ms)?;
        let mut deadline = anyos_std::sys::uptime_ms().wrapping_add(timeout_ms);
        let mut data: Vec<u8> = Vec::new();
        let mut scanned = 0usize;
        let mut reply = Reply { rows: Vec::new(), ok: Vec::new() };
        loop {
            let mut buf = [0u8; 4096];
            let n = anyos_std::ipc::pipe_read(self.reply, &mut buf);
            if n != 0 && n != u32::MAX {
                data.extend_from_slice(&buf[..n as usize]);
                deadline = anyos_std::sys::uptime_ms().wrapping_add(timeout_ms);
                // Process every complete line.
                while let Some(pos) = data[scanned..].iter().position(|b| *b == b'\n') {
                    let end = scanned + pos;
                    let line: String = core::str::from_utf8(&data[..end]).map_err(|_| Error::Protocol)?.into();
                    data.drain(..=end);
                    scanned = 0;
                    if line == "OK" || line.starts_with("OK\t") {
                        reply.ok = line.split('\t').skip(1).map(String::from).collect();
                        return Ok(reply);
                    }
                    if let Some(code) = line.strip_prefix("ERR\t") {
                        return Err(map_error(code));
                    }
                    let mut f = line.split('\t').map(String::from);
                    if let Some(tag) = f.next() {
                        reply.rows.push((tag, f.collect()));
                    }
                }
                scanned = data.len();
                continue;
            }
            if anyos_std::sys::uptime_ms().wrapping_sub(deadline) < 0x8000_0000 {
                return Err(Error::Unavailable);
            }
            anyos_std::process::sleep(2);
        }
    }
}

impl Drop for Contacts {
    fn drop(&mut self) {
        let _ = anyos_std::ipc::pipe_close(self.reply);
    }
}

struct Reply {
    rows: Vec<(String, Vec<String>)>,
    ok: Vec<String>,
}

impl Reply {
    fn lines<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Vec<String>> {
        self.rows.iter().filter(move |(t, _)| t == tag).map(|(_, f)| f)
    }
}

fn write_all(pipe: u32, mut data: &[u8], timeout_ms: u32) -> Result<()> {
    let deadline = anyos_std::sys::uptime_ms().wrapping_add(timeout_ms);
    while !data.is_empty() {
        let n = anyos_std::ipc::pipe_write(pipe, data);
        if n == u32::MAX {
            return Err(Error::Unavailable);
        }
        data = &data[(n as usize).min(data.len())..];
        if n == 0 {
            if anyos_std::sys::uptime_ms().wrapping_sub(deadline) < 0x8000_0000 {
                return Err(Error::Unavailable);
            }
            anyos_std::process::sleep(2);
        }
    }
    Ok(())
}

fn map_error(code: &str) -> Error {
    match code {
        "forbidden" => Error::Denied,
        "not_found" => Error::NotFound,
        "keyring" => Error::Keyring,
        "invalid" => Error::Invalid,
        _ => Error::Protocol,
    }
}

#[cfg(not(feature = "host"))]
fn current_tid() -> u32 {
    libsyscall::get_tid()
}
#[cfg(feature = "host")]
fn current_tid() -> u32 {
    1
}
