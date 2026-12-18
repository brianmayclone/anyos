// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! IMAP IDLE push (RFC 2177).
//!
//! One background thread per IMAP account keeps the INBOX selected in IDLE
//! and flags the account when the server announces new or changed mail. The
//! UI timer (`tick`) turns such a flag into a normal sync, so all storage
//! work stays in the existing sync path. Accounts whose server lacks IDLE
//! keep using the interval polling.

use crate::protocol::imap::{IdleEvent, ImapClient};
use crate::storage::account::{Account, Security};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const MAX_ACCOUNTS: usize = 16;
/// Slice length of one IDLE wait; also the reaction time to `restart`.
const SLICE_MS: u32 = 5_000;
/// Servers drop idle clients after ~30 min; re-issue IDLE well before.
const REISSUE_MS: u32 = 20 * 60_000;
const RETRY_MS: u32 = 60_000;
/// Minimum gap between two push-triggered syncs of one account.
const DEBOUNCE_MS: u32 = 5_000;

static GENERATION: AtomicU32 = AtomicU32::new(0);
static PENDING: [AtomicBool; MAX_ACCOUNTS] = [const { AtomicBool::new(false) }; MAX_ACCOUNTS];
static LIVE: [AtomicBool; MAX_ACCOUNTS] = [const { AtomicBool::new(false) }; MAX_ACCOUNTS];
static SPAWN_LOCK: AtomicBool = AtomicBool::new(false);
static mut SPAWN_QUEUE: Vec<(usize, Account, u32)> = Vec::new();
static mut SIGNATURE: String = String::new();
static mut LAST_PUSH: [u32; MAX_ACCOUNTS] = [0; MAX_ACCOUNTS];

fn lock() {
    while SPAWN_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock() {
    SPAWN_LOCK.store(false, Ordering::Release);
}

fn queue() -> &'static mut Vec<(usize, Account, u32)> {
    unsafe { &mut *core::ptr::addr_of_mut!(SPAWN_QUEUE) }
}

/// True while an IDLE connection is established for this account index.
pub fn is_live(idx: usize) -> bool {
    idx < MAX_ACCOUNTS && LIVE[idx].load(Ordering::Relaxed)
}

/// Stop all IDLE threads and start fresh ones for `accounts`.
pub fn restart(accounts: &[Account]) {
    let gen = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    for p in PENDING.iter() {
        p.store(false, Ordering::Relaxed);
    }
    for (i, acc) in accounts.iter().enumerate().take(MAX_ACCOUNTS) {
        if !acc.is_imap() || acc.incoming_host.is_empty() {
            continue;
        }
        lock();
        queue().push((i, acc.clone(), gen));
        unlock();
        crate::spawn_detached(entry, 128 * 1024, "mail-idle");
    }
}

fn entry() {
    lock();
    let job = if queue().is_empty() { None } else { Some(queue().remove(0)) };
    unlock();
    let Some((idx, account, gen)) = job else { return };
    run(idx, &account, gen);
    LIVE[idx].store(false, Ordering::Relaxed);
}

fn stale(gen: u32) -> bool {
    GENERATION.load(Ordering::Acquire) != gen
}

/// Sleep in slices so a restart is noticed quickly. Returns false if stale.
fn nap(ms: u32, gen: u32) -> bool {
    let mut left = ms;
    while left > 0 {
        if stale(gen) {
            return false;
        }
        let step = left.min(1_000);
        anyos_std::process::sleep(step);
        left -= step;
    }
    !stale(gen)
}

fn connect(account: &Account) -> Result<ImapClient, String> {
    let mut client = ImapClient::new();
    client
        .connect(&account.incoming_host, account.incoming_port, account.incoming_use_tls())
        .map_err(|e| alloc::format!("{}", e))?;
    if account.incoming_security == Security::StartTls {
        client.starttls().map_err(|e| alloc::format!("{}", e))?;
    }
    if account.is_oauth() {
        let user = if account.incoming_user.is_empty() { &account.email } else { &account.incoming_user };
        crate::oauth::imap_login(&mut client, account, user)?;
    } else {
        client
            .login(&account.incoming_user, &account.incoming_pass)
            .map_err(|e| alloc::format!("{}", e))?;
    }
    Ok(client)
}

fn run(idx: usize, account: &Account, gen: u32) {
    loop {
        if stale(gen) {
            return;
        }
        let mut client = match connect(account) {
            Ok(c) => c,
            Err(e) => {
                crate::applog::info(&account.email, &alloc::format!("IDLE connect failed: {}", e));
                if !nap(RETRY_MS, gen) {
                    return;
                }
                continue;
            }
        };
        if !client.supports_idle() {
            crate::applog::info(&account.email, "Server has no IDLE, using interval polling");
            client.logout();
            return;
        }
        if client.select(&account.remote_folder("INBOX")).is_err() {
            client.logout();
            if !nap(RETRY_MS, gen) {
                return;
            }
            continue;
        }
        crate::applog::info(&account.email, "IMAP IDLE active");
        LIVE[idx].store(true, Ordering::Relaxed);

        let ok = idle_loop(idx, &mut client, gen);
        LIVE[idx].store(false, Ordering::Relaxed);
        let _ = client.idle_done();
        client.logout();
        if !ok || stale(gen) {
            return;
        }
        if !nap(RETRY_MS, gen) {
            return;
        }
    }
}

/// Returns true when the connection broke (reconnect), false on shutdown.
fn idle_loop(idx: usize, client: &mut ImapClient, gen: u32) -> bool {
    loop {
        if client.idle_begin().is_err() {
            return true;
        }
        let mut waited = 0u32;
        while waited < REISSUE_MS {
            if stale(gen) {
                return false;
            }
            match client.idle_wait(SLICE_MS) {
                Ok(IdleEvent::Timeout) => waited += SLICE_MS,
                Ok(_) => {
                    PENDING[idx].store(true, Ordering::Release);
                    waited += 1_000;
                }
                Err(_) => return true,
            }
        }
        // Re-issue IDLE so the server does not time the session out.
        if client.idle_done().is_err() {
            return true;
        }
    }
}

/// UI timer: restarts the threads when the account list changed and starts a
/// sync for accounts the server pushed news for.
pub fn tick() {
    let a = crate::app();
    let mut sig = String::new();
    for acc in &a.config.accounts {
        sig.push_str(&acc.id);
        sig.push('|');
        sig.push_str(&acc.incoming_host);
        sig.push('|');
        sig.push_str(&acc.incoming_user);
        sig.push('|');
        sig.push_str(&alloc::format!("{}", acc.incoming_port));
        sig.push(';');
    }
    let cur = unsafe { &mut *core::ptr::addr_of_mut!(SIGNATURE) };
    if *cur != sig {
        *cur = sig;
        restart(&a.config.accounts);
        return;
    }
    if crate::sync_worker::sync_state().worker_active.load(Ordering::Relaxed) {
        return;
    }
    let now = anyos_std::sys::uptime_ms();
    let last = unsafe { &mut *core::ptr::addr_of_mut!(LAST_PUSH) };
    for i in 0..a.config.accounts.len().min(MAX_ACCOUNTS) {
        if PENDING[i].load(Ordering::Acquire) && now.wrapping_sub(last[i]) >= DEBOUNCE_MS {
            PENDING[i].store(false, Ordering::Release);
            last[i] = now;
            crate::start_sync(Some(i));
            return;
        }
    }
}
