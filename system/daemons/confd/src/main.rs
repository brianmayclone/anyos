//! confd — central configuration registry daemon.
//!
//! The daemon exposes a Windows-Registry-inspired configuration store over a
//! named pipe while keeping the namespace structured and auditable:
//! - `system/<path>` for machine-wide configuration
//! - `user/<uid>/<path>` for per-user overrides and app settings

#![no_std]
#![no_main]

mod files;
mod identity;
mod ipc;
mod rescue;
mod schema;

use alloc::string::String;
use alloc::vec::Vec;
use libsvc::ServiceLifecycle;

anyos_std::entry!(main);

pub(crate) const DB_DIR: &str = "/System/sysdb";
pub(crate) const PRUNE_INTERVAL_MS: u32 = 5_000;
const COPY_AFTER_MS: u32 = 30_000;
/// After the services and the desktop have read their settings
const FILE_TYPES_AFTER_MS: u32 = 8_000;
const DB_PATH: &str = "/System/sysdb/config.db";
pub(crate) const PIPE_NAME: &str = "confd";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    System = 1,
    User = 2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Directory = 1,
    Value = 2,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ConfValue {
    String(String),
    Int(i64),
    Bool(bool),
    ExternalRef(String),
}

#[derive(Clone)]
pub(crate) struct RegistryEntry {
    pub canonical_path: String,
    pub logical_path: String,
    pub scope: Scope,
    pub owner_uid: u16,
    pub kind: NodeKind,
    pub value: Option<ConfValue>,
    pub version: u64,
    pub updated_at: u64,
    pub writer_uid: u16,
    pub writer_name: String,
}

#[derive(Clone)]
pub(crate) struct Watch {
    pub id: u32,
    pub tid: u32,
    pub reply_pipe_name: String,
    pub scope: Scope,
    pub canonical_prefix: String,
}

#[derive(Clone)]
pub(crate) struct ClientInfo {
    pub tid: u32,
    pub uid: u16,
    pub reply_pipe_name: String,
    pub reply_pipe_id: u32,
    pub name: String,
}

/// What a program registered at its start.
#[derive(PartialEq, Eq)]
pub(crate) struct Registration {
    pub scope: Scope,
    pub owner_uid: u16,
    pub namespace: String,
    pub schema_version: u32,
    pub manifest: String,
}

impl Registration {
    fn same_program(&self, other: &Self) -> bool {
        self.scope == other.scope && self.owner_uid == other.owner_uid && self.namespace == other.namespace
    }
}

pub(crate) struct ConfState {
    pub entries: Vec<RegistryEntry>,
    /// Entries that were removed or turned from a folder into a value or back.
    /// A program that registers again gets its defaults back after that.
    pub losses: u64,
    /// Accepted registrations with the applied version and `losses` at that time.
    registrations: Vec<(Registration, u32, u64)>,
    pub watches: Vec<Watch>,
    pub clients: Vec<ClientInfo>,
    pub next_watch_id: u32,
    pub next_audit_seq: u64,
    pub pending_request: Vec<u8>,
    /// Users and when they last had a whole folder of programs read
    pub folder_reads: Vec<(u16, u64)>,
}

impl ConfState {
    fn new(entries: Vec<RegistryEntry>, next_audit_seq: u64) -> Self {
        Self {
            entries,
            losses: 0,
            registrations: Vec::new(),
            watches: Vec::new(),
            clients: Vec::new(),
            next_watch_id: 1,
            next_audit_seq,
            pending_request: Vec::new(),
            folder_reads: Vec::new(),
        }
    }

    pub fn set_client(
        &mut self,
        tid: u32,
        reply_pipe_name: &str,
        reply_pipe_id: u32,
        uid: u16,
        name: &str,
    ) {
        // A newly created pipe with the same name must not inherit watches.
        self.remove_client(tid, reply_pipe_name);
        self.clients.push(ClientInfo {
            tid,
            uid,
            reply_pipe_name: String::from(reply_pipe_name),
            reply_pipe_id,
            name: String::from(name),
        });
    }

    pub fn client_name(&self, tid: u32, reply_pipe_name: &str) -> &str {
        self.clients
            .iter()
            .find(|client| client.tid == tid && client.reply_pipe_name == reply_pipe_name)
            .map(|client| client.name.as_str())
            .unwrap_or("unknown")
    }

    /// The answer to a registration that changes nothing: the same one was
    /// accepted before, and what it created cannot have gone since.
    pub fn registered(&self, registration: &Registration) -> Option<u32> {
        self.registrations.iter()
            .find(|(known, _, losses)| known == registration && *losses == self.losses)
            .map(|(_, applied, _)| *applied)
    }

    pub fn remember(&mut self, registration: Registration, applied: u32) {
        self.registrations.retain(|(known, ..)| !known.same_program(&registration));
        self.registrations.push((registration, applied, self.losses));
    }

    pub fn find_entry(&self, canonical_path: &str) -> Option<&RegistryEntry> {
        self.entries
            .iter()
            .find(|entry| entry.canonical_path == canonical_path)
    }

    pub fn find_entry_mut(&mut self, canonical_path: &str) -> Option<&mut RegistryEntry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.canonical_path == canonical_path)
    }

    fn note_replaced(&mut self, canonical_path: &str, kind: NodeKind) {
        if self.find_entry(canonical_path).is_some_and(|entry| entry.kind != kind) {
            self.losses += 1;
        }
    }

    pub fn upsert_dir(
        &mut self,
        scope: Scope,
        owner_uid: u16,
        canonical_path: &str,
        logical_path: &str,
        writer_uid: u16,
        writer_name: &str,
        now: u64,
    ) -> (RegistryEntry, bool) {
        self.note_replaced(canonical_path, NodeKind::Directory);
        if let Some(entry) = self.find_entry_mut(canonical_path) {
            if entry.kind == NodeKind::Directory {
                return (entry.clone(), false);
            }
            entry.kind = NodeKind::Directory;
            entry.value = None;
            entry.writer_uid = writer_uid;
            entry.writer_name.clear();
            entry.writer_name.push_str(writer_name);
            entry.version = entry.version.saturating_add(1);
            entry.updated_at = now;
            return (entry.clone(), true);
        }

        let entry = RegistryEntry {
            canonical_path: String::from(canonical_path),
            logical_path: String::from(logical_path),
            scope,
            owner_uid,
            kind: NodeKind::Directory,
            value: None,
            version: 1,
            updated_at: now,
            writer_uid,
            writer_name: String::from(writer_name),
        };
        self.entries.push(entry.clone());
        (entry, true)
    }

    pub fn upsert_value(
        &mut self,
        scope: Scope,
        owner_uid: u16,
        canonical_path: &str,
        logical_path: &str,
        value: ConfValue,
        writer_uid: u16,
        writer_name: &str,
        now: u64,
    ) -> (RegistryEntry, bool) {
        self.note_replaced(canonical_path, NodeKind::Value);
        if let Some(entry) = self.find_entry_mut(canonical_path) {
            if entry.kind == NodeKind::Value && entry.value.as_ref() == Some(&value) {
                return (entry.clone(), false);
            }
            entry.kind = NodeKind::Value;
            entry.value = Some(value);
            entry.writer_uid = writer_uid;
            entry.writer_name.clear();
            entry.writer_name.push_str(writer_name);
            entry.version = entry.version.saturating_add(1);
            entry.updated_at = now;
            return (entry.clone(), true);
        }

        let entry = RegistryEntry {
            canonical_path: String::from(canonical_path),
            logical_path: String::from(logical_path),
            scope,
            owner_uid,
            kind: NodeKind::Value,
            value: Some(value),
            version: 1,
            updated_at: now,
            writer_uid,
            writer_name: String::from(writer_name),
        };
        self.entries.push(entry.clone());
        (entry, true)
    }

    pub fn remove_entry(&mut self, canonical_path: &str) -> Option<RegistryEntry> {
        let pos = self
            .entries
            .iter()
            .position(|entry| entry.canonical_path == canonical_path)?;
        self.losses += 1;
        Some(self.entries.remove(pos))
    }

    pub fn list_prefix(&self, canonical_prefix: &str) -> Vec<RegistryEntry> {
        let mut items = Vec::new();
        for entry in &self.entries {
            if path_matches_prefix(&entry.canonical_path, canonical_prefix) {
                items.push(entry.clone());
            }
        }
        items.sort_by(|a, b| a.canonical_path.cmp(&b.canonical_path));
        items
    }

    pub fn list_direct_children(&self, canonical_prefix: &str) -> Vec<RegistryEntry> {
        let mut items = Vec::new();
        for entry in &self.entries {
            if is_direct_child_path(&entry.canonical_path, canonical_prefix) {
                items.push(entry.clone());
            }
        }
        items.sort_by(|a, b| a.canonical_path.cmp(&b.canonical_path));
        items
    }

    pub fn add_watch(
        &mut self,
        tid: u32,
        reply_pipe_name: &str,
        scope: Scope,
        canonical_prefix: &str,
    ) -> u32 {
        const MAX_WATCHES_PER_CLIENT: usize = 32;

        let mut existing_for_client = 0usize;
        for watch in &self.watches {
            if watch.tid == tid && watch.reply_pipe_name == reply_pipe_name {
                existing_for_client += 1;
            }
        }
        if existing_for_client >= MAX_WATCHES_PER_CLIENT {
            return 0;
        }

        let id = self.next_watch_id;
        self.next_watch_id = self.next_watch_id.wrapping_add(1).max(1);
        self.watches.push(Watch {
            id,
            tid,
            reply_pipe_name: String::from(reply_pipe_name),
            scope,
            canonical_prefix: String::from(canonical_prefix),
        });
        id
    }

    pub fn remove_watch(&mut self, tid: u32, reply_pipe_name: &str, watch_id: u32) -> bool {
        let Some(pos) = self.watches.iter().position(|watch| {
            watch.tid == tid && watch.reply_pipe_name == reply_pipe_name && watch.id == watch_id
        }) else {
            return false;
        };
        self.watches.remove(pos);
        true
    }

    pub fn matching_watch_ids(
        &self,
        scope: Scope,
        canonical_path: &str,
    ) -> Vec<(u32, String, u32, Scope)> {
        let mut matches = Vec::new();
        for watch in &self.watches {
            if watch.scope == scope
                && path_matches_prefix(canonical_path, watch.canonical_prefix.as_str())
            {
                matches.push((
                    watch.tid,
                    watch.reply_pipe_name.clone(),
                    watch.id,
                    watch.scope,
                ));
            }
        }
        matches
    }

    pub fn remove_client(&mut self, tid: u32, reply_pipe_name: &str) {
        self.clients
            .retain(|client| client.tid != tid || client.reply_pipe_name != reply_pipe_name);
        self.watches
            .retain(|watch| watch.tid != tid || watch.reply_pipe_name != reply_pipe_name);
    }

    pub fn prune_dead_clients(&mut self) {
        if self.clients.is_empty() && self.watches.is_empty() {
            return;
        }
        let alive = match snapshot_alive_tids() {
            Some(set) => set,
            None => return,
        };
        self.clients.retain(|client| alive.contains(client.tid));
        self.watches.retain(|watch| alive.contains(watch.tid));
    }
}

fn main() {
    let start_ms = anyos_std::sys::uptime_ms();
    // Non-blocking: only a single attempt. Real retry happens in the main loop.
    let mut lifecycle = ServiceLifecycle::connect("confd").ok();
    if let Some(svc) = lifecycle.as_mut() {
        let _ = svc.notify_starting();
    }

    if !libdb_client::init() {
        anyos_std::println!("[confd] failed to load libdb.so");
        notify_failed(&mut lifecycle, "libdb_init_failed");
        return;
    }

    anyos_std::fs::mkdir(DB_DIR);
    let (db, entries) = match rescue::open() {
        Ok(opened) => opened,
        Err(reason) => {
            anyos_std::println!("[confd] failed to open database at {}: {}", DB_PATH, reason);
            notify_failed(&mut lifecycle, "database_open_failed");
            return;
        }
    };

    let db_open_ms = anyos_std::sys::uptime_ms();
    let next_audit_seq = schema::load_next_audit_seq(&db);
    let audit_ms = anyos_std::sys::uptime_ms();
    let mut state = ConfState::new(entries, next_audit_seq);

    let old_pipe = anyos_std::ipc::pipe_open(PIPE_NAME);
    if old_pipe != 0 && old_pipe != u32::MAX {
        anyos_std::ipc::pipe_close(old_pipe);
    }

    let pipe_id = anyos_std::ipc::pipe_create(PIPE_NAME);
    if pipe_id == 0 || pipe_id == u32::MAX {
        anyos_std::println!("[confd] failed to create '{}' pipe", PIPE_NAME);
        notify_failed(&mut lifecycle, "pipe_create_failed");
        return;
    }
    let pipe_ms = anyos_std::sys::uptime_ms();

    anyos_std::println!(
        "[confd] startup: db={}ms audit={}ms pipe={}ms total={}ms entries={}",
        db_open_ms.saturating_sub(start_ms),
        audit_ms.saturating_sub(db_open_ms),
        pipe_ms.saturating_sub(audit_ms),
        pipe_ms.saturating_sub(start_ms),
        state.entries.len()
    );

    let entries_detail = alloc::format!("{}", state.entries.len());
    let mut ready_notified = false;
    if let Some(svc) = lifecycle.as_mut() {
        let _ = svc.set_detail("pipe", PIPE_NAME);
        let _ = svc.set_detail("db", DB_PATH);
        let _ = svc.set_detail("entries", &entries_detail);
        if svc.notify_ready().is_ok() {
            ready_notified = true;
        }
    }

    let mut pipe_buf = [0u8; 4096];
    let mut retry_counter: u32 = 0;
    let mut pruned_ms = anyos_std::sys::uptime_ms();
    let mut copied = false;
    let mut file_types = 0u32;
    loop {
        let active = ipc::handle_requests(&db, &mut state, pipe_id, &mut pipe_buf);
        let now = anyos_std::sys::uptime_ms();
        if now.wrapping_sub(pruned_ms) >= PRUNE_INTERVAL_MS {
            pruned_ms = now;
            state.prune_dead_clients();
        }
        // In two steps, so that requests in between do not wait for both.
        if file_types < 2 && now.wrapping_sub(start_ms) >= FILE_TYPES_AFTER_MS + file_types * 1_000 {
            match file_types {
                0 => files::prepare(&db, &mut state),
                _ => files::read_system(&db, &mut state),
            }
            file_types += 1;
        }
        // The services have registered by now and nobody waits.
        if !copied && now.wrapping_sub(start_ms) >= COPY_AFTER_MS {
            copied = true;
            rescue::keep_copy(&db);
        }

        if !ready_notified {
            retry_counter = retry_counter.saturating_add(1);
            // Keep boot readiness snappy if AMI was not reachable during the
            // first startup race. Idle iterations sleep for 100ms, active ones
            // for 20ms, so this retries at roughly 100ms cadence.
            let threshold = if active { 5 } else { 1 };
            if retry_counter >= threshold {
                retry_counter = 0;
                if lifecycle.is_none() {
                    if let Ok(svc) = ServiceLifecycle::connect("confd") {
                        lifecycle = Some(svc);
                        if let Some(svc) = lifecycle.as_mut() {
                            let _ = svc.notify_starting();
                        }
                    }
                }
                if let Some(svc) = lifecycle.as_mut() {
                    let _ = svc.set_detail("pipe", PIPE_NAME);
                    let _ = svc.set_detail("db", DB_PATH);
                    let _ = svc.set_detail("entries", &entries_detail);
                    if svc.notify_ready().is_ok() {
                        ready_notified = true;
                    }
                }
            }
        }

        // Programs wait for each answer, the desktop for a dozen in a row.
        // So sleep until the next request instead of looking for it.
        if !ready_notified {
            anyos_std::process::sleep(if active { 20 } else { 100 });
        } else if anyos_std::ipc::pipe_wait_readable(pipe_id) != 1 {
            anyos_std::process::sleep(100);
        }
    }
}

fn notify_failed(lifecycle: &mut Option<ServiceLifecycle>, reason: &str) {
    if let Some(svc) = lifecycle.as_mut() {
        let _ = svc.notify_failed(reason);
    }
}

pub(crate) struct AliveTids {
    tids: Vec<u32>,
}

impl AliveTids {
    pub fn contains(&self, tid: u32) -> bool {
        self.tids.iter().any(|t| *t == tid)
    }
}

fn snapshot_alive_tids() -> Option<AliveTids> {
    let tids = anyos_std::sys::threads()?
        .chunks_exact(anyos_std::sys::THREAD_RECORD)
        .filter(|row| row[5] <= 2)
        .map(|row| u32::from_le_bytes([row[0], row[1], row[2], row[3]]))
        .collect();
    Some(AliveTids { tids })
}

fn path_matches_prefix(path: &str, prefix: &str) -> bool {
    if path == prefix {
        return true;
    }

    if let Some(rest) = path.strip_prefix(prefix) {
        return rest.starts_with('/');
    }

    false
}

fn is_direct_child_path(path: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        return !path.is_empty() && !path.contains('/');
    }
    if path == prefix {
        return false;
    }
    let Some(rest) = path.strip_prefix(prefix) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix('/') else {
        return false;
    };
    !rest.is_empty() && !rest.contains('/')
}
