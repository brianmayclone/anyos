// SPDX-License-Identifier: MIT
//! A snapshot is published only after all pages pass validation and the
//! account broker confirms the grant is still active. Nothing is persisted.
use crate::{graph, AppState};
use alloc::{boxed::Box, format, vec::Vec};
use core::sync::atomic::{AtomicPtr, Ordering};
use libaccounts::{Account, Service};
use libvcard::Contact;

struct Snapshot {
    accounts: Vec<Account>,
    people: Vec<Contact>,
    failed: bool,
}
impl Snapshot {
    fn empty() -> Self {
        Self {
            accounts: Vec::new(),
            people: Vec::new(),
            failed: true,
        }
    }
}
static RESULT: AtomicPtr<Snapshot> = AtomicPtr::new(core::ptr::null_mut());
static ACTIVE: AtomicPtr<Vec<Account>> = AtomicPtr::new(core::ptr::null_mut());

fn read_book(account: &Account) -> Result<Vec<Contact>, ()> {
    if !libhttp_client::init() {
        return Err(());
    }
    let token = libaccounts::access_token(&account.id, Service::Contacts).map_err(|_| ())?;
    if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(());
    }
    let headers = format!("Authorization: Bearer {}\nAccept: application/json", token);
    let mut list = Vec::new();
    let mut url = format!("{}{}", graph::ENDPOINT, graph::QUERY);
    for _ in 0..100 {
        let response =
            libhttp_client::request_with_headers(&url, "GET", &[], "", &headers).ok_or(())?;
        if libhttp_client::last_status() != 200 || response.len() > 2 * 1024 * 1024 {
            return Err(());
        }
        let text = core::str::from_utf8(&response).map_err(|_| ())?;
        let Some(next) = graph::page(&account.id, text, &mut list)? else {
            return Ok(list);
        };
        if next == url {
            return Err(());
        }
        url = next;
    }
    Err(())
}

fn snapshot(old: &[Account]) -> Snapshot {
    let Ok(accounts) = libaccounts::list(Service::Contacts) else {
        return Snapshot::empty();
    };
    let mut snap = Snapshot {
        accounts,
        people: Vec::new(),
        failed: false,
    };
    if old == snap.accounts || snap.accounts.is_empty() {
        return snap;
    }
    for account in &snap.accounts {
        match read_book(account) {
            Ok(book) => snap.people.extend(book),
            Err(_) => snap.failed = true,
        }
    }
    if libaccounts::list(Service::Contacts).ok().as_ref() != Some(&snap.accounts) {
        return Snapshot::empty();
    }
    snap
}

fn worker() {
    // The UI transfers sole ownership to this one worker and consumes
    // its result before permitting another lookup.
    let old = unsafe { Box::from_raw(ACTIVE.swap(core::ptr::null_mut(), Ordering::AcqRel)) };
    let value = snapshot(&old);
    let unchanged = !value.failed && !old.is_empty() && *old == value.accounts;
    if !unchanged {
        RESULT.store(Box::into_raw(Box::new(value)), Ordering::Release);
    }
}

pub fn refresh(s: &mut AppState, full: bool) {
    if s.cloud_worker.is_some() || !RESULT.load(Ordering::Acquire).is_null() {
        return;
    }
    let old = if full {
        Vec::new()
    } else {
        s.cloud_accounts.clone()
    };
    ACTIVE.store(Box::into_raw(Box::new(old)), Ordering::Release);
    match anyos_std::process::Thread::spawn_with_stack(worker, 512 * 1024, "contacts-graph") {
        Ok(thread) => s.cloud_worker = Some(thread),
        Err(_) => {
            drop(unsafe { Box::from_raw(ACTIVE.swap(core::ptr::null_mut(), Ordering::AcqRel)) });
            RESULT.store(
                Box::into_raw(Box::new(Snapshot::empty())),
                Ordering::Release,
            );
        }
    }
}

/// Check revocation independently of the longer network refresh interval.
pub fn poll(s: &mut AppState) {
    if let Some(thread) = s.cloud_worker.as_mut() {
        if thread.try_join().is_none() {
            return;
        }
        s.cloud_worker = None;
    }
    let raw = RESULT.swap(core::ptr::null_mut(), Ordering::AcqRel);
    if !raw.is_null() {
        let snap = unsafe { Box::from_raw(raw) };
        if s.cloud != snap.people
            || s.cloud_accounts != snap.accounts
            || s.cloud_failed != snap.failed
        {
            s.cloud = snap.people;
            s.cloud_accounts = snap.accounts;
            s.cloud_failed = snap.failed;
            graph::merge(&mut s.all, &s.cloud);
            if s.detail.as_ref().is_some_and(graph::remote) {
                s.detail = s
                    .selected
                    .as_ref()
                    .and_then(|id| s.all.iter().find(|c| &c.id == id))
                    .cloned();
                if s.detail.is_none() {
                    s.selected = None;
                }
            }
            if s.editor.is_none() {
                s.render();
            }
        }
    }
    if s.tick % 60 == 0 {
        refresh(s, s.tick % 1200 == 0 || s.cloud_failed);
    }
}
