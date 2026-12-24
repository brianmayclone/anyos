// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Application log: every notable event (connections, logins, sync results,
//! send results, errors) with the reason it happened.
//!
//! Thread-safe (spinlock) so the sync worker and the UI thread can both write.
//! The newest entries are kept in memory and mirrored to `<base>/anymail.log`
//! (tab separated) so the history survives a restart.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

const MAX_ENTRIES: usize = 600;
const KEEP_ON_START: usize = 400;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }

    fn from_label(s: &str) -> Level {
        match s {
            "ERROR" => Level::Error,
            "WARN" => Level::Warn,
            _ => Level::Info,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) time: String,
    pub(crate) level: Level,
    /// Account the message belongs to (email), may be empty.
    pub(crate) account: String,
    pub(crate) text: String,
}

struct Log {
    lock: AtomicBool,
    entries: Vec<Entry>,
    /// Counts every write; lets the viewer detect changes cheaply.
    revision: u32,
    path: String,
    /// Account the sync worker is currently talking to.
    context: String,
}

static mut LOG: Log = Log {
    lock: AtomicBool::new(false),
    entries: Vec::new(),
    revision: 0,
    path: String::new(),
    context: String::new(),
};

fn with<R>(f: impl FnOnce(&mut Log) -> R) -> R {
    // SAFETY: access is serialised by the spinlock below.
    let log = unsafe { &mut *core::ptr::addr_of_mut!(LOG) };
    while log
        .lock
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    let r = f(log);
    log.lock.store(false, Ordering::Release);
    r
}

fn timestamp() -> String {
    let mut buf = [0u8; 8];
    anyos_std::timezone::local_time(&mut buf);
    let year = buf[0] as u16 | ((buf[1] as u16) << 8);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, buf[2], buf[3], buf[4], buf[5], buf[6]
    )
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c })
        .collect()
}

/// Load the previous session's tail and remember the file location.
pub(crate) fn init(base_dir: &str) {
    let path = format!("{}/anymail.log", base_dir);
    let mut loaded: Vec<Entry> = Vec::new();

    let fd = anyos_std::fs::open(&path, 0);
    if fd != u32::MAX {
        let mut data: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = anyos_std::fs::read(fd, &mut chunk);
            if n == 0 || n == u32::MAX || data.len() > 512 * 1024 {
                break;
            }
            data.extend_from_slice(&chunk[..n as usize]);
        }
        anyos_std::fs::close(fd);
        for line in core::str::from_utf8(&data).unwrap_or("").lines() {
            let mut p = line.splitn(4, '\t');
            let (Some(time), Some(level), Some(account), Some(text)) =
                (p.next(), p.next(), p.next(), p.next())
            else {
                continue;
            };
            loaded.push(Entry {
                time: String::from(time),
                level: Level::from_label(level),
                account: String::from(account),
                text: String::from(text),
            });
        }
        if loaded.len() > KEEP_ON_START {
            let cut = loaded.len() - KEEP_ON_START;
            loaded.drain(..cut);
        }
        // Rewrite the trimmed history so the file cannot grow without bound.
        let mut out = String::new();
        for e in &loaded {
            out.push_str(&line_of(e));
        }
        let _ = anyos_std::fs::write_bytes(&path, out.as_bytes());
    }

    with(|l| {
        l.path = path;
        let mut merged = loaded;
        merged.append(&mut l.entries);
        l.entries = merged;
        l.revision = l.revision.wrapping_add(1);
    });
    info("", "anyMail started");
}

fn line_of(e: &Entry) -> String {
    format!(
        "{}\t{}\t{}\t{}\n",
        e.time,
        e.level.label(),
        clean(&e.account),
        clean(&e.text)
    )
}

static RUN_WARNS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static RUN_ERRORS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Start counting warnings/errors for a new mail check.
pub(crate) fn reset_run_counts() {
    RUN_WARNS.store(0, Ordering::Relaxed);
    RUN_ERRORS.store(0, Ordering::Relaxed);
}

/// (warnings, errors) logged since `reset_run_counts`.
pub(crate) fn run_counts() -> (u32, u32) {
    (RUN_WARNS.load(Ordering::Relaxed), RUN_ERRORS.load(Ordering::Relaxed))
}

fn push(level: Level, account: &str, text: &str) {
    match level {
        Level::Warn => { RUN_WARNS.fetch_add(1, Ordering::Relaxed); }
        Level::Error => { RUN_ERRORS.fetch_add(1, Ordering::Relaxed); }
        Level::Info => {}
    }
    let entry = Entry {
        time: timestamp(),
        level,
        account: String::from(account),
        text: clean(text),
    };
    with(|l| {
        let mut entry = entry;
        if entry.account.is_empty() {
            entry.account = l.context.clone();
        }
        if !l.path.is_empty() {
            let fd = anyos_std::fs::open(
                &l.path,
                anyos_std::fs::O_WRITE | anyos_std::fs::O_APPEND | anyos_std::fs::O_CREATE,
            );
            if fd != u32::MAX {
                let _ = anyos_std::fs::write(fd, line_of(&entry).as_bytes());
                anyos_std::fs::close(fd);
            }
        }
        l.entries.push(entry);
        if l.entries.len() > MAX_ENTRIES {
            let cut = l.entries.len() - MAX_ENTRIES;
            l.entries.drain(..cut);
        }
        l.revision = l.revision.wrapping_add(1);
    });
}

static TRACE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);

/// Log the IMAP/SMTP conversation with the server (passwords are masked).
pub(crate) fn set_trace(on: bool) {
    TRACE.store(on, core::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn trace_on() -> bool {
    TRACE.load(core::sync::atomic::Ordering::Relaxed)
}

/// One line of server communication, only logged while tracing is on.
pub(crate) fn trace(text: &str) {
    if trace_on() {
        let cut: String = text.chars().take(160).collect();
        push(Level::Info, "", &cut);
    }
}

pub(crate) fn info(account: &str, text: &str) {
    push(Level::Info, account, text);
}

pub(crate) fn warn(account: &str, text: &str) {
    push(Level::Warn, account, text);
}

pub(crate) fn error(account: &str, text: &str) {
    push(Level::Error, account, text);
}

/// Attribute following messages that carry no account to `email`.
pub(crate) fn set_context(email: &str) {
    with(|l| l.context = String::from(email));
}

pub(crate) fn revision() -> u32 {
    with(|l| l.revision)
}

pub(crate) fn snapshot() -> Vec<Entry> {
    with(|l| l.entries.clone())
}

pub(crate) fn clear() {
    with(|l| {
        l.entries.clear();
        l.revision = l.revision.wrapping_add(1);
        if !l.path.is_empty() {
            let _ = anyos_std::fs::write_bytes(&l.path, b"");
        }
    });
}
