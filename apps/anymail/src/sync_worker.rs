// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Background mail sync worker.
//!
//! Runs in a separate thread via `Thread::spawn_with_stack()`.
//! Communicates with the UI thread through a shared `SyncState` structure
//! using a spinlock for Vec/String fields and atomic flags for status polling.
//! The UI thread polls every 500ms via `anyui::set_timer()`.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::mail::message::MessageSummary;
use crate::protocol::imap::{ImapClient, ImapFolder};
use crate::protocol::pop3::Pop3Client;
use crate::storage::account::{Account, Security};
use crate::storage::maildir;

// ═══════════════════════════════════════════════════════════════════════════
// Constants
// ═══════════════════════════════════════════════════════════════════════════

/// Messages delivered to the UI per batch.
const DELIVERY_BATCH: usize = 50;

/// Default number of messages to fetch per folder (lazy loading).
pub const LAZY_BATCH_SIZE: u32 = 200;

// ═══════════════════════════════════════════════════════════════════════════
// Sync Phase
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub enum SyncPhase {
    Idle = 0,
    Connecting = 1,
    SyncingFolders = 2,
    FetchingHeaders = 3,
    FetchingBodies = 4,
    Done = 5,
    Error = 6,
}

// ═══════════════════════════════════════════════════════════════════════════
// Result Types
// ═══════════════════════════════════════════════════════════════════════════

/// Folder list delivered from worker to UI.
pub struct FolderSyncResult {
    pub account_idx: usize,
    pub folders: Vec<ImapFolder>,
}

/// A batch of newly fetched messages.
pub struct MessageBatch {
    pub account_id: String,
    pub folder_name: String,
    pub messages: Vec<MessageSummary>,
    /// The folder index changed in place (flags, removals): reload it.
    pub reload: bool,
    /// True if this is the last batch for this folder.
    pub is_final: bool,
    /// Total message count on server for this folder (for lazy loading).
    pub total_on_server: u32,
}

// ═══════════════════════════════════════════════════════════════════════════
// Shared State
// ═══════════════════════════════════════════════════════════════════════════

pub struct SyncState {
    // ── Atomic flags (lock-free polling) ─────────────────────────
    pub phase: AtomicU32,
    pub cancel_requested: AtomicBool,
    pub folders_ready: AtomicBool,
    pub messages_ready: AtomicBool,
    pub status_ready: AtomicBool,
    pub worker_active: AtomicBool,
    lock: AtomicBool,

    // ── Input (UI -> Worker, set before thread spawn) ────────────
    pub accounts: Vec<Account>,
    pub base_dir: String,
    pub target_account_idx: Option<usize>,
    pub target_folder: Option<String>,
    pub uid_offset: u32,
    pub fetch_limit: u32,

    // ── Output (Worker -> UI, read by poll timer) ────────────────
    pub folder_results: Vec<FolderSyncResult>,
    pub message_batches: Vec<MessageBatch>,
    pub status_text: String,
    pub error_text: String,
    pub progress_current: u32,
    pub progress_total: u32,
}

impl SyncState {
    pub const fn new() -> Self {
        Self {
            phase: AtomicU32::new(0),
            cancel_requested: AtomicBool::new(false),
            folders_ready: AtomicBool::new(false),
            messages_ready: AtomicBool::new(false),
            status_ready: AtomicBool::new(false),
            worker_active: AtomicBool::new(false),
            lock: AtomicBool::new(false),
            accounts: Vec::new(),
            base_dir: String::new(),
            target_account_idx: None,
            target_folder: None,
            uid_offset: 0,
            fetch_limit: LAZY_BATCH_SIZE,
            folder_results: Vec::new(),
            message_batches: Vec::new(),
            status_text: String::new(),
            error_text: String::new(),
            progress_current: 0,
            progress_total: 0,
        }
    }

    pub fn acquire(&self) {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
    }

    pub fn release(&self) {
        self.lock.store(false, Ordering::Release);
    }

    /// Reset all output fields (call under lock).
    pub fn reset_output(&mut self) {
        self.folder_results.clear();
        self.message_batches.clear();
        self.status_text.clear();
        self.error_text.clear();
        self.progress_current = 0;
        self.progress_total = 0;
        self.folders_ready.store(false, Ordering::Relaxed);
        self.messages_ready.store(false, Ordering::Relaxed);
        self.status_ready.store(false, Ordering::Relaxed);
        self.cancel_requested.store(false, Ordering::Relaxed);
    }
}

static mut SYNC_STATE: SyncState = SyncState::new();

pub fn sync_state() -> &'static mut SyncState {
    unsafe { &mut SYNC_STATE }
}

// ═══════════════════════════════════════════════════════════════════════════
// Worker Thread Entry
// ═══════════════════════════════════════════════════════════════════════════

/// Entry point for the background sync thread.
/// Reads all input from SYNC_STATE, writes results back.
pub fn sync_worker_entry() {
    let ss = sync_state();
    crate::applog::reset_run_counts();
    ss.phase
        .store(SyncPhase::Connecting as u32, Ordering::Release);

    // Clone inputs from shared state (under lock)
    ss.acquire();
    let accounts = ss.accounts.clone();
    let base_dir = ss.base_dir.clone();
    let target_acct = ss.target_account_idx;
    let target_folder = ss.target_folder.clone();
    let uid_offset = ss.uid_offset;
    let fetch_limit = ss.fetch_limit;
    ss.release();

    // Determine which accounts to sync
    let (start, end) = match target_acct {
        Some(idx) => (idx, idx + 1),
        None => (0, accounts.len()),
    };

    for acct_idx in start..end {
        if ss.cancel_requested.load(Ordering::Relaxed) {
            break;
        }
        if acct_idx >= accounts.len() {
            break;
        }
        let account = &accounts[acct_idx];
        crate::applog::set_context(&account.email);
        crate::applog::info(
            "",
            &alloc::format!(
                "Checking mail ({} {}:{})",
                if account.is_exchange() {
                    crate::protocol::exchange::label(account)
                } else if account.is_imap() {
                    "IMAP"
                } else {
                    "POP3"
                },
                account.incoming_host,
                account.incoming_port
            ),
        );

        if account.is_imap() {
            sync_imap_async(
                account,
                acct_idx,
                &base_dir,
                &target_folder,
                uid_offset,
                fetch_limit,
            );
        } else if account.is_pop3() {
            sync_pop3_async(account, acct_idx, &base_dir, uid_offset, fetch_limit);
        } else if account.is_exchange() {
            sync_exchange_async(account, acct_idx, &base_dir, &target_folder, fetch_limit);
        }
    }

    crate::applog::info("", "Mail check finished");
    crate::applog::set_context("");

    // Save contacts (on worker thread — file I/O is safe)
    crate::app().address_book.save();

    ss.phase.store(SyncPhase::Done as u32, Ordering::Release);
    ss.worker_active.store(false, Ordering::Release);
    // Thread has no return address on the stack (mmap zeroes it), so returning
    // would jump to RIP=0x0.  Kill this thread cleanly instead.
    anyos_std::process::kill(anyos_std::process::getpid());
}

// ═══════════════════════════════════════════════════════════════════════════
// IMAP Async Sync
// ═══════════════════════════════════════════════════════════════════════════

fn sync_imap_async(
    account: &Account,
    acct_idx: usize,
    base_dir: &str,
    target_folder: &Option<String>,
    uid_offset: u32,
    fetch_limit: u32,
) {
    let ss = sync_state();

    // ── Phase 1: Connect and Authenticate ────────────────────────
    set_worker_status(&alloc::format!(
        "Connecting to {}...",
        account.incoming_host
    ));

    let mut client = ImapClient::new();
    let use_tls = account.incoming_use_tls();
    if let Err(e) = client.connect(&account.incoming_host, account.incoming_port, use_tls) {
        set_worker_error(&alloc::format!(
            "IMAP connect to {}:{} failed: {}",
            account.incoming_host, account.incoming_port, e
        ));
        return;
    }

    // STARTTLS if needed
    if account.incoming_security == Security::StartTls {
        if let Err(e) = client.starttls() {
            set_worker_error(&alloc::format!("IMAP STARTTLS failed: {}", e));
            client.logout();
            return;
        }
    }

    // Login
    let login = if account.is_oauth() {
        let user = if account.incoming_user.is_empty() { &account.email } else { &account.incoming_user };
        crate::oauth::imap_login(&mut client, account, user)
    } else {
        client
            .login(&account.incoming_user, &account.incoming_pass)
            .map_err(|e| alloc::format!("{}", e))
    };
    if let Err(e) = login {
        set_worker_error(&alloc::format!(
            "IMAP login for {} failed: {}",
            account.incoming_user, e
        ));
        client.logout();
        return;
    }

    crate::applog::info("", "IMAP login successful"); // keep before phase 2

    // ── Phase 2: Sync Folder Hierarchy ───────────────────────────
    ss.phase
        .store(SyncPhase::SyncingFolders as u32, Ordering::Release);
    set_worker_status(&alloc::format!("Syncing folders for {}...", account.email));

    // Standard folders (Sent, Trash, ...) may have other names on this server.
    let mut detected = account.clone();
    let mut server_folders: Vec<String> = Vec::new();
    if let Ok(folders) = client.list_folders() {
        detected.detect_special_folders(&folders);
        for f in &folders {
            if !f.flags.iter().any(|x| x.eq_ignore_ascii_case("\\Noselect")) {
                server_folders.push(detected.local_folder(&f.name));
            }
        }
        // Ensure libdb storage exists for this account.
        let _ = maildir::ensure_dirs(base_dir, &account.id);

        ss.acquire();
        ss.folder_results.push(FolderSyncResult {
            account_idx: acct_idx,
            folders,
        });
        ss.release();
        ss.folders_ready.store(true, Ordering::Release);
    }

    if ss.cancel_requested.load(Ordering::Relaxed) {
        client.logout();
        return;
    }

    let account = &detected;

    // ── Phase 3: Fetch Messages ──────────────────────────────────
    // Full background sync: every folder of the server, not only the
    // newest messages of the standard ones.
    let full_mode = account.full_sync && target_folder.is_none() && uid_offset == 0;
    let mut folders_to_sync: Vec<String> = match target_folder {
        Some(ref f) => alloc::vec![f.clone()],
        None => alloc::vec![
            String::from("INBOX"),
            String::from("Sent"),
            String::from("Drafts"),
            String::from("Archive"),
        ],
    };
    if full_mode {
        for f in server_folders {
            if !folders_to_sync.iter().any(|x| x.eq_ignore_ascii_case(&f)) {
                folders_to_sync.push(f);
            }
        }
    }

    ss.phase
        .store(SyncPhase::FetchingHeaders as u32, Ordering::Release);

    for folder_name in &folders_to_sync {
        if ss.cancel_requested.load(Ordering::Relaxed) {
            break;
        }

        let folder_status = match client.select(&account.remote_folder(folder_name)) {
            Ok(s) => s,
            Err(e) => {
                crate::applog::warn(
                    "",
                    &alloc::format!("Folder {} could not be opened: {}", folder_name, e),
                );
                continue;
            }
        };

        crate::applog::info(
            "",
            &alloc::format!("{}: server reports {} messages", folder_name, folder_status.exists),
        );
        if full_mode {
            full_sync_folder(&mut client, account, base_dir, folder_name, folder_status.exists);
            continue;
        }
        // Load existing local index
        let idx_path = maildir::index_path(base_dir, &account.id, folder_name);
        let existing = maildir::load_index(&idx_path);
        let max_uid = if uid_offset > 0 {
            uid_offset
        } else {
            existing.iter().map(|m| m.uid).max().unwrap_or(0)
        };

        // Search for UIDs
        let search_query = if max_uid > 0 {
            alloc::format!("UID {}:*", max_uid + 1)
        } else {
            String::from("ALL")
        };

        let all_uids = match client.search(&search_query) {
            Ok(u) => u,
            Err(e) => {
                crate::applog::warn("", &alloc::format!("{}: SEARCH {} failed: {}", folder_name, search_query, e));
                continue;
            }
        };
        crate::applog::info(
            "",
            &alloc::format!("{}: SEARCH {} found {} UIDs", folder_name, search_query, all_uids.len()),
        );

        // Filter out UIDs we already have
        let new_uids: Vec<u32> = all_uids
            .iter()
            .filter(|&&uid| !existing.iter().any(|m| m.uid == uid))
            .copied()
            .collect();

        if new_uids.is_empty() {
            // No new messages — deliver a final empty batch with server total
            deliver_message_batch(
                &account.id,
                folder_name,
                &mut Vec::new(),
                true,
                folder_status.exists,
            );
            continue;
        }

        // Lazy loading: only fetch the most recent `fetch_limit` UIDs
        let uids_to_fetch = if fetch_limit > 0 && new_uids.len() > fetch_limit as usize {
            let start = new_uids.len() - fetch_limit as usize;
            &new_uids[start..]
        } else {
            &new_uids[..]
        };

        let total = uids_to_fetch.len();
        set_worker_status(&alloc::format!(
            "Fetching {} messages from {}...",
            total,
            folder_name
        ));
        ss.phase
            .store(SyncPhase::FetchingBodies as u32, Ordering::Release);

        let mut new_messages = existing.clone();
        let mut batch = Vec::new();

        for (i, &uid) in uids_to_fetch.iter().enumerate() {
            if ss.cancel_requested.load(Ordering::Relaxed) {
                break;
            }

            // Update progress
            ss.acquire();
            ss.progress_current = i as u32 + 1;
            ss.progress_total = total as u32;
            ss.release();

            // Fetch headers
            let uid_str = alloc::format!("{}", uid);
            match client.fetch_headers(&uid_str) {
                Ok(summaries) => {
                    for summary in summaries {
                        // Fetch body and save to disk. In headers-only mode the
                        // body stays on the server until the message is opened.
                        let body = if account.headers_only {
                            Some(Vec::new())
                        } else {
                            client.fetch_body(uid).ok()
                        };
                        if body.is_none() {
                            crate::applog::warn("", &alloc::format!("{}: FETCH body of UID {} failed", folder_name, uid));
                        }
                        if let Some(body_data) = body {
                            let mut s = summary;
                            if !account.headers_only {
                                if s.size == 0 {
                                    s.size = body_data.len() as u64;
                                }
                                let msg_path =
                                    maildir::message_path(base_dir, &account.id, folder_name, uid);
                                maildir::save_message(&msg_path, &body_data);

                                // Parse for preview
                                let full = crate::mail::mime::parse_message(&body_data);
                                if s.preview.is_empty() && !full.text_body.is_empty() {
                                    let preview: String = full.text_body.chars().take(100).collect();
                                    s.preview = preview;
                                }
                            }
                            s.category = maildir::classify_message(&s, folder_name);

                            // Learn contacts
                            crate::app().address_book.learn_from_addresses(&s.to);

                            batch.push(s.clone());
                            new_messages.push(s);
                        }

                        // Deliver batch every DELIVERY_BATCH messages
                        if batch.len() >= DELIVERY_BATCH {
                            deliver_message_batch(
                                &account.id,
                                folder_name,
                                &mut batch,
                                false,
                                folder_status.exists,
                            );
                        }
                    }
                }
                Err(e) => {
                    crate::applog::warn("", &alloc::format!("{}: FETCH headers of UID {} failed: {}", folder_name, uid, e));
                    continue;
                }
            }
        }
        crate::applog::info(
            "",
            &alloc::format!("{}: delivered {} new messages", folder_name, new_messages.len() - existing.len()),
        );

        // Deliver remaining messages
        deliver_message_batch(
            &account.id,
            folder_name,
            &mut batch,
            true,
            folder_status.exists,
        );

        // Save updated index, then read it back to prove the storage works.
        maildir::save_index(&idx_path, &new_messages);
        let readback = maildir::load_index(&idx_path).len();
        if readback < new_messages.len() {
            crate::applog::error(
                "",
                &alloc::format!(
                    "{}: local index lost mail: saved {}, read back {} (storage {}/accounts/{}/mailindex.db)",
                    folder_name, new_messages.len(), readback, base_dir, account.id
                ),
            );
        } else {
            crate::applog::info("", &alloc::format!("{}: local index holds {} messages", folder_name, readback));
        }
    }

    client.logout();
}

/// Most messages / bytes per body FETCH in the full sync.
const BODY_BATCH_MSGS: usize = 20;
const BODY_BATCH_BYTES: u64 = 4 * 1024 * 1024;
/// Headers per FETCH in the full sync.
const FULL_HEADER_CHUNK: usize = 100;
/// The open folder is reloaded in the UI after this many new headers.
const FULL_RELOAD_EVERY: usize = 1000;

/// Complete sync of the selected folder: first the headers of every message
/// that is not stored yet (newest first, so the list fills from the top),
/// then the bodies (newest first), unless the account is headers-only.
/// Stopping and restarting continues where it left off.
fn full_sync_folder(
    client: &mut ImapClient,
    account: &Account,
    base_dir: &str,
    folder_name: &str,
    server_total: u32,
) {
    let ss = sync_state();
    let idx_path = maildir::index_path(base_dir, &account.id, folder_name);
    let mut index = maildir::load_index(&idx_path);

    // ── Headers ──────────────────────────────────────────────────
    let all_uids = match client.search("ALL") {
        Ok(u) => u,
        Err(e) => {
            crate::applog::warn("", &alloc::format!("{}: SEARCH ALL failed: {}", folder_name, e));
            return;
        }
    };
    let mut have: Vec<u32> = index.iter().map(|m| m.uid).collect();
    have.sort_unstable();
    let mut missing: Vec<u32> = all_uids
        .iter()
        .copied()
        .filter(|u| have.binary_search(u).is_err())
        .collect();
    missing.sort_unstable_by(|a, b| b.cmp(a)); // newest first
    crate::applog::info(
        "",
        &alloc::format!("{}: full sync, {} headers missing", folder_name, missing.len()),
    );

    ss.phase.store(SyncPhase::FetchingHeaders as u32, Ordering::Release);
    let total = missing.len();
    let mut done = 0usize;
    let mut since_reload = 0usize;
    for chunk in missing.chunks(FULL_HEADER_CHUNK) {
        if ss.cancel_requested.load(Ordering::Relaxed) {
            break;
        }
        ss.acquire();
        ss.progress_current = done as u32;
        ss.progress_total = total as u32;
        ss.release();
        set_worker_status(&alloc::format!("{}: headers", folder_name));

        let range = chunk.iter().map(|u| alloc::format!("{}", u)).collect::<Vec<_>>().join(",");
        let mut summaries = match client.fetch_headers(&range) {
            Ok(s) => s,
            Err(e) => {
                crate::applog::warn("", &alloc::format!("{}: FETCH headers failed: {}", folder_name, e));
                done += chunk.len();
                continue;
            }
        };
        summaries.retain(|s| s.uid != 0 && have.binary_search(&s.uid).is_err());
        for s in summaries.iter_mut() {
            s.category = maildir::classify_message(s, folder_name);
        }
        maildir::append_index(&idx_path, &summaries);
        for s in &summaries {
            crate::app().address_book.learn_from_addresses(&s.to);
        }
        done += chunk.len();
        since_reload += summaries.len();
        index.extend(summaries);
        if since_reload >= FULL_RELOAD_EVERY {
            since_reload = 0;
            deliver_reload(&account.id, folder_name, server_total);
        }
    }
    if since_reload > 0 {
        deliver_reload(&account.id, folder_name, server_total);
    }
    if account.headers_only || ss.cancel_requested.load(Ordering::Relaxed) {
        return;
    }

    // ── Bodies ───────────────────────────────────────────────────
    let cached = maildir::cached_body_uids(base_dir, &account.id, folder_name);
    let cutoff = if account.keep_days > 0 {
        maildir::date_minus_days(&crate::now_string(), account.keep_days)
    } else {
        None
    };
    let limit = account.max_local_mb as u64 * 1024 * 1024;
    let mut used: u64 = index
        .iter()
        .filter(|m| cached.binary_search(&m.uid).is_ok())
        .map(|m| m.size.max(1))
        .sum();
    // Newest first; the storage limit keeps the newest mail.
    let mut todo: Vec<&MessageSummary> = index
        .iter()
        .filter(|m| cached.binary_search(&m.uid).is_err())
        .filter(|m| cutoff.as_deref().map_or(true, |c| m.date.as_str() >= c))
        .collect();
    todo.sort_by(|a, b| b.date.cmp(&a.date).then(b.uid.cmp(&a.uid)));

    ss.phase.store(SyncPhase::FetchingBodies as u32, Ordering::Release);
    let total = todo.len();
    let mut i = 0usize;
    while i < todo.len() {
        if ss.cancel_requested.load(Ordering::Relaxed) {
            break;
        }
        // One FETCH for several messages: a round trip per message is what
        // makes this slow. A batch ends at BODY_BATCH_MSGS messages or
        // BODY_BATCH_BYTES, whichever comes first (a big message goes alone).
        let mut batch: Vec<&MessageSummary> = Vec::new();
        let mut bytes = 0u64;
        while i < todo.len() && batch.len() < BODY_BATCH_MSGS {
            let m = todo[i];
            let size = m.size.max(1);
            if limit > 0 && used + bytes + size > limit {
                i = todo.len(); // storage limit reached
                break;
            }
            if !batch.is_empty() && bytes + size > BODY_BATCH_BYTES {
                break;
            }
            bytes += size;
            batch.push(m);
            i += 1;
        }
        if batch.is_empty() {
            break;
        }
        ss.acquire();
        ss.progress_current = (i - batch.len()) as u32;
        ss.progress_total = total as u32;
        ss.release();
        set_worker_status(&alloc::format!("{}: contents", folder_name));

        let set = batch.iter().map(|m| alloc::format!("{}", m.uid)).collect::<Vec<_>>().join(",");
        let mut got: Vec<(u32, Vec<u8>)> = match client.fetch_bodies(&set) {
            Ok(v) => v,
            Err(e) => {
                crate::applog::warn("", &alloc::format!("{}: batch FETCH failed ({}), fetching one by one", folder_name, e));
                let mut v = Vec::new();
                for m in &batch {
                    if let Ok(b) = client.fetch_body(m.uid) {
                        v.push((m.uid, b));
                    }
                }
                v
            }
        };
        for (uid, body) in got.drain(..) {
            let Some(m) = batch.iter().find(|m| m.uid == uid) else { continue };
            maildir::save_message(&maildir::message_path(base_dir, &account.id, folder_name, uid), &body);
            used += m.size.max(1);
            if m.preview.is_empty() {
                let full = crate::mail::mime::parse_message(&body);
                if !full.text_body.is_empty() {
                    let preview: String = full.text_body.chars().take(100).collect();
                    maildir::update_preview(base_dir, &account.id, folder_name, uid, &preview);
                }
            }
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Exchange (EWS / Graph) Async Sync
// ═══════════════════════════════════════════════════════════════════════════

fn sync_exchange_async(
    account: &Account,
    acct_idx: usize,
    base_dir: &str,
    target_folder: &Option<String>,
    fetch_limit: u32,
) {
    use crate::mail::message::{FLAG_FLAGGED, FLAG_SEEN};
    use crate::protocol::exchange;
    use crate::storage::remote_map::MessageMap;

    let ss = sync_state();

    set_worker_status(&alloc::format!("Connecting to {}...", exchange::label(account)));
    let mut backend = match exchange::connect(account) {
        Ok(b) => b,
        Err(e) => {
            set_worker_error(&alloc::format!("{} sign-in failed: {}", exchange::label(account), e));
            return;
        }
    };

    // ── Folders ──────────────────────────────────────────────────
    ss.phase
        .store(SyncPhase::SyncingFolders as u32, Ordering::Release);
    set_worker_status(&alloc::format!("Syncing folders for {}...", account.email));
    let remote_folders = match backend.list_folders() {
        Ok(f) => f,
        Err(e) => {
            set_worker_error(&alloc::format!(
                "{} folder list failed: {}",
                exchange::label(account),
                e
            ));
            return;
        }
    };
    crate::applog::info("", "Exchange login successful");
    let _ = maildir::ensure_dirs(base_dir, &account.id);
    exchange::store_folders(base_dir, &account.id, &remote_folders);

    let ui_folders: Vec<ImapFolder> = remote_folders
        .iter()
        .map(|f| ImapFolder {
            name: f.name.clone(),
            delimiter: '/',
            flags: Vec::new(),
            has_children: f.has_children,
            special_use: f.special,
        })
        .collect();
    ss.acquire();
    ss.folder_results.push(FolderSyncResult {
        account_idx: acct_idx,
        folders: ui_folders,
    });
    ss.release();
    ss.folders_ready.store(true, Ordering::Release);

    if ss.cancel_requested.load(Ordering::Relaxed) {
        return;
    }

    // ── Messages ─────────────────────────────────────────────────
    let folders_to_sync: Vec<String> = match target_folder {
        Some(f) => alloc::vec![f.clone()],
        None => alloc::vec![
            String::from("INBOX"),
            String::from("Sent"),
            String::from("Drafts"),
            String::from("Archive"),
        ],
    };

    ss.phase
        .store(SyncPhase::FetchingHeaders as u32, Ordering::Release);
    let mut map = MessageMap::load(base_dir, &account.id);

    for folder_name in &folders_to_sync {
        if ss.cancel_requested.load(Ordering::Relaxed) {
            break;
        }
        let Some(folder) = remote_folders.iter().find(|f| &f.name == folder_name) else {
            // e.g. no archive folder on this server
            continue;
        };

        let idx_path = maildir::index_path(base_dir, &account.id, folder_name);
        let mut existing = maildir::load_index(&idx_path);

        // Look at the newest `existing + fetch_limit` entries so that raising the
        // limit also reaches older messages.
        let window = existing.len() as u32 + fetch_limit.max(1);
        let (listing, total) = match backend.list_messages(&folder.id, window) {
            Ok(r) => r,
            Err(e) => {
                crate::applog::warn(
                    "",
                    &alloc::format!("Folder {} could not be read: {}", folder_name, e),
                );
                continue;
            }
        };
        let total_on_server = total.max(listing.len() as u32);

        // Bring already known messages up to date: read/flagged state set in
        // other clients and messages that were deleted or moved on the server.
        // Removals are only safe when the listing covered the whole folder.
        let complete = (listing.len() as u32) < window;
        let mut changed = false;
        let mut gone: Vec<u32> = Vec::new();
        for m in existing.iter_mut() {
            let Some(rid) = map.remote_id(m.uid).map(String::from) else { continue };
            match listing.iter().find(|r| r.id == rid) {
                Some(r) => {
                    let mut flags = m.flags;
                    flags = if r.seen { flags | FLAG_SEEN } else { flags & !FLAG_SEEN };
                    flags = if r.flagged { flags | FLAG_FLAGGED } else { flags & !FLAG_FLAGGED };
                    if flags != m.flags {
                        m.flags = flags;
                        changed = true;
                    }
                }
                None if complete => gone.push(m.uid),
                None => {}
            }
        }
        if !gone.is_empty() {
            for uid in &gone {
                maildir::delete_message(&maildir::message_path(base_dir, &account.id, folder_name, *uid));
                map.remove(*uid);
            }
            existing.retain(|m| !gone.contains(&m.uid));
            changed = true;
        }
        if changed {
            maildir::save_index(&idx_path, &existing);
            map.save();
            deliver_reload(&account.id, folder_name, total_on_server);
        }

        // Unknown messages, oldest first so that UIDs grow with the date.
        let mut unknown: Vec<&crate::protocol::exchange::RemoteMsg> =
            listing.iter().filter(|m| !map.contains_remote(&m.id)).collect();
        if fetch_limit > 0 && unknown.len() > fetch_limit as usize {
            unknown.truncate(fetch_limit as usize);
        }
        unknown.reverse();

        if unknown.is_empty() {
            deliver_message_batch(&account.id, folder_name, &mut Vec::new(), true, total_on_server);
            continue;
        }

        let total = unknown.len();
        set_worker_status(&alloc::format!("Fetching {} messages from {}...", total, folder_name));
        ss.phase
            .store(SyncPhase::FetchingBodies as u32, Ordering::Release);

        let mut new_messages = existing.clone();
        let mut batch = Vec::new();

        for (i, remote) in unknown.iter().enumerate() {
            if ss.cancel_requested.load(Ordering::Relaxed) {
                break;
            }
            ss.acquire();
            ss.progress_current = i as u32 + 1;
            ss.progress_total = total as u32;
            ss.release();

            let data = match backend.fetch_mime(&remote.id) {
                Ok(d) if !d.is_empty() => d,
                Ok(_) => continue,
                Err(e) => {
                    crate::applog::warn("", &alloc::format!("Message could not be fetched: {}", e));
                    continue;
                }
            };

            let uid = map.insert(&remote.id);
            let mut summary = crate::mail::mime::parse_headers_only(&data);
            summary.uid = uid;
            summary.size = data.len() as u64;
            if remote.seen {
                summary.flags |= FLAG_SEEN;
            }
            if remote.flagged {
                summary.flags |= FLAG_FLAGGED;
            }
            if summary.preview.is_empty() {
                let full = crate::mail::mime::parse_message(&data);
                if !full.text_body.is_empty() {
                    summary.preview = full.text_body.chars().take(100).collect();
                }
                if !full.attachments.is_empty() {
                    summary.flags |= crate::mail::message::FLAG_HAS_ATTACHMENT;
                }
            }
            summary.category = maildir::classify_message(&summary, folder_name);

            let msg_path = maildir::message_path(base_dir, &account.id, folder_name, uid);
            maildir::save_message(&msg_path, &data);
            crate::app().address_book.learn_from_addresses(&summary.to);

            batch.push(summary.clone());
            new_messages.push(summary);

            if batch.len() >= DELIVERY_BATCH {
                deliver_message_batch(&account.id, folder_name, &mut batch, false, total_on_server);
            }
            // Persist the id table regularly so an aborted sync loses nothing.
            if i % 20 == 19 {
                map.save();
            }
        }

        deliver_message_batch(&account.id, folder_name, &mut batch, true, total_on_server);
        maildir::save_index(&idx_path, &new_messages);
        map.save();
    }
    map.save();
}

// ═══════════════════════════════════════════════════════════════════════════
// POP3 Async Sync
// ═══════════════════════════════════════════════════════════════════════════

fn sync_pop3_async(
    account: &Account,
    _acct_idx: usize,
    base_dir: &str,
    _uid_offset: u32,
    fetch_limit: u32,
) {
    let ss = sync_state();

    // ── Connect ──────────────────────────────────────────────────
    set_worker_status(&alloc::format!(
        "Connecting to {}...",
        account.incoming_host
    ));

    let mut client = Pop3Client::new();
    let use_tls = account.incoming_use_tls();
    match client.connect(&account.incoming_host, account.incoming_port, use_tls) {
        Ok(_) => {}
        Err(e) => {
            set_worker_error(&alloc::format!(
                "POP3 connect to {}:{} failed: {}",
                account.incoming_host, account.incoming_port, e
            ));
            return;
        }
    }

    // STARTTLS
    if account.incoming_security == Security::StartTls {
        if let Err(e) = client.starttls() {
            set_worker_error(&alloc::format!("POP3 STARTTLS failed: {}", e));
            client.quit();
            return;
        }
    }

    // Login
    if let Err(e) = client.login(&account.incoming_user, &account.incoming_pass) {
        set_worker_error(&alloc::format!("POP3 login failed: {}", e));
        client.quit();
        return;
    }

    ss.phase
        .store(SyncPhase::FetchingHeaders as u32, Ordering::Release);

    // Get UIDL list
    let uidls = match client.uidl() {
        Ok(u) => u,
        Err(e) => {
            crate::applog::error("", &alloc::format!("POP3 message list (UIDL) failed: {}", e));
            client.quit();
            return;
        }
    };

    // Load existing INBOX index
    let idx_path = maildir::index_path(base_dir, &account.id, "INBOX");
    let mut existing = maildir::load_index(&idx_path);
    let existing_ids: Vec<String> = existing.iter().map(|m| m.message_id.clone()).collect();

    // Filter new messages
    let new_uidls: Vec<&(u32, String)> = uidls
        .iter()
        .filter(|(_, uidl)| !existing_ids.iter().any(|id| id == uidl))
        .collect();

    // Lazy loading: only fetch most recent N
    let uidls_to_fetch = if fetch_limit > 0 && new_uidls.len() > fetch_limit as usize {
        let start = new_uidls.len() - fetch_limit as usize;
        &new_uidls[start..]
    } else {
        &new_uidls[..]
    };

    let total_on_server = uidls.len() as u32;
    let total = uidls_to_fetch.len();

    if total == 0 {
        deliver_message_batch(&account.id, "INBOX", &mut Vec::new(), true, total_on_server);
        client.quit();
        return;
    }

    set_worker_status(&alloc::format!("Downloading {} messages...", total));
    ss.phase
        .store(SyncPhase::FetchingBodies as u32, Ordering::Release);

    let mut batch = Vec::new();

    for (i, (msg_num, uidl)) in uidls_to_fetch.iter().enumerate() {
        if ss.cancel_requested.load(Ordering::Relaxed) {
            break;
        }

        // Update progress
        ss.acquire();
        ss.progress_current = i as u32 + 1;
        ss.progress_total = total as u32;
        ss.release();

        match client.retr(*msg_num) {
            Ok(data) => {
                // Parse headers for summary
                let mut summary = crate::mail::mime::parse_headers_only(&data);
                summary.uid = *msg_num;
                summary.message_id = uidl.clone();
                summary.size = data.len() as u64;

                // Parse full for preview
                let full = crate::mail::mime::parse_message(&data);
                if summary.preview.is_empty() && !full.text_body.is_empty() {
                    let preview: String = full.text_body.chars().take(100).collect();
                    summary.preview = preview;
                }
                summary.category = maildir::classify_message(&summary, "INBOX");

                // Save .eml
                let msg_path = maildir::message_path(base_dir, &account.id, "INBOX", *msg_num);
                maildir::save_message(&msg_path, &data);

                // Learn contacts
                crate::app().address_book.learn_from_addresses(&summary.to);

                batch.push(summary.clone());
                existing.push(summary);

                // Delete from server if configured
                if !account.leave_on_server {
                    let _ = client.dele(*msg_num);
                }

                // Deliver batch
                if batch.len() >= DELIVERY_BATCH {
                    deliver_message_batch(&account.id, "INBOX", &mut batch, false, total_on_server);
                }
            }
            Err(_) => continue,
        }
    }

    // Deliver remaining
    deliver_message_batch(&account.id, "INBOX", &mut batch, true, total_on_server);

    // Save index
    maildir::save_index(&idx_path, &existing);

    client.quit();
}

// ═══════════════════════════════════════════════════════════════════════════
// Helper Functions
// ═══════════════════════════════════════════════════════════════════════════

fn deliver_message_batch(
    account_id: &str,
    folder_name: &str,
    batch: &mut Vec<MessageSummary>,
    is_final: bool,
    total_on_server: u32,
) {
    if batch.is_empty() && !is_final {
        return;
    }
    let ss = sync_state();
    ss.acquire();
    ss.message_batches.push(MessageBatch {
        account_id: String::from(account_id),
        folder_name: String::from(folder_name),
        messages: core::mem::take(batch),
        reload: false,
        is_final,
        total_on_server,
    });
    ss.release();
    ss.messages_ready.store(true, Ordering::Release);
}

/// Ask the UI to reload a folder whose index was changed in place.
fn deliver_reload(account_id: &str, folder_name: &str, total_on_server: u32) {
    let ss = sync_state();
    ss.acquire();
    ss.message_batches.push(MessageBatch {
        account_id: String::from(account_id),
        folder_name: String::from(folder_name),
        messages: Vec::new(),
        reload: true,
        is_final: true,
        total_on_server,
    });
    ss.release();
    ss.messages_ready.store(true, Ordering::Release);
}

fn set_worker_status(text: &str) {
    let ss = sync_state();
    ss.acquire();
    ss.status_text = String::from(text);
    ss.release();
    ss.status_ready.store(true, Ordering::Release);
}

fn set_worker_error(text: &str) {
    crate::applog::error("", text);
    let ss = sync_state();
    ss.acquire();
    ss.error_text = String::from(text);
    ss.release();
    ss.phase.store(SyncPhase::Error as u32, Ordering::Release);
    ss.worker_active.store(false, Ordering::Release);
}

/// Sanitize folder name for directory use (same as in maildir.rs).
fn sanitize_folder(folder: &str) -> String {
    let mut s = String::with_capacity(folder.len());
    for c in folder.chars() {
        match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => s.push('_'),
            _ => s.push(c),
        }
    }
    s
}
