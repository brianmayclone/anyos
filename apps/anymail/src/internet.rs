// SPDX-License-Identifier: MIT
//! Discover system mailboxes off the UI thread. App-owned accounts keep
//! their stable indices and secrets. Broker entries are session-only.
use crate::{
    app,
    storage::account::{Account, IncomingProtocol},
};
use alloc::{boxed::Box, format, vec::Vec};
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use libaccounts::Service;

type Snapshot = Option<Vec<libaccounts::Account>>;
static PENDING: AtomicPtr<Snapshot> = AtomicPtr::new(core::ptr::null_mut());
static WATCH: AtomicU32 = AtomicU32::new(0);

fn lookup() {
    let accounts = libaccounts::list(Service::Mail).ok();
    PENDING.store(Box::into_raw(Box::new(accounts)), Ordering::Release);
}

pub fn refresh() {
    if app().account_worker.is_some() || !PENDING.load(Ordering::Acquire).is_null() {
        return;
    }
    match anyos_std::process::Thread::spawn_with_stack(lookup, 256 * 1024, "mail-accounts") {
        Ok(thread) => app().account_worker = Some(thread),
        Err(_) => PENDING.store(Box::into_raw(Box::default()), Ordering::Release),
    }
}

pub fn manage() {
    libaccounts::manage();
    WATCH.store(600, Ordering::Release);
    crate::set_status(anyos_std::i18n::t("Enable Mail in Internet Accounts."));
}

pub fn init(show_welcome: bool) {
    refresh();
    let mut first = show_welcome;
    let mut ticks = 0u32;
    libanyui_client::set_timer(500, move || {
        ticks = ticks.wrapping_add(1);
        if let Some(worker) = app().account_worker.as_mut() {
            if worker.try_join().is_none() {
                return;
            }
            app().account_worker = None;
        }
        let watch = WATCH.load(Ordering::Acquire);
        if watch > 0 {
            WATCH.fetch_sub(1, Ordering::AcqRel);
        }
        if ticks % 60 == 0 || watch % 10 == 1 {
            refresh();
        }
        let ptr = PENDING.swap(core::ptr::null_mut(), Ordering::AcqRel);
        if ptr.is_null() {
            return;
        }
        // Exactly one producer publishes a Box. Only this timer takes it.
        let accounts = unsafe { Box::from_raw(ptr) };
        if let Some(entries) = accounts.as_ref() {
            if !reconcile(entries) {
                // A worker still owns a copy of the old indices. Apply the
                // pending removal once cancellation has drained.
                PENDING.store(Box::into_raw(accounts), Ordering::Release);
                return;
            }
        }
        if first && app().config.accounts.is_empty() {
            crate::testaccount::welcome();
        }
        first = false;
    });
}

fn reconcile(entries: &[libaccounts::Account]) -> bool {
    let a = app();
    let old: Vec<_> = a
        .config
        .accounts
        .iter()
        .map(|m| m.system_id.as_deref().map(|id| (id, m.email.as_str())))
        .collect();
    let list: Vec<_> = entries
        .iter()
        .map(|e| (e.id.as_str(), e.email.as_str()))
        .collect();
    let Some(plan) = crate::account_sync::plan(&old, Some(&list)) else {
        return true;
    };
    if plan.remove.is_empty() && plan.add.is_empty() {
        return true;
    }
    let removed = !plan.remove.is_empty();
    let ss = crate::sync_worker::sync_state();
    let unified = a.current_account == usize::MAX;
    let selected = a
        .config
        .accounts
        .get(a.current_account)
        .map(|m| m.id.clone());
    if removed {
        if ss.worker_active.load(Ordering::Acquire) {
            ss.cancel_requested.store(true, Ordering::Release);
            return false;
        }
        ss.acquire();
        ss.reset_output();
        ss.phase.store(
            crate::sync_worker::SyncPhase::Idle as u32,
            Ordering::Release,
        );
        ss.release();
        a.loading_more = false;
        a.btn_getmail.set_tooltip(anyos_std::i18n::t("Get Mail"));
        crate::search::cancel();
        crate::msgview::close_all_tabs();
        crate::ui::msgpane::clear(a.preview_pane);
        a.messages.clear();
        a.all_messages.clear();
        a.selected_msg_idx = None;
        a.current_full_msg = None;
        a.new_mail_count = 0;
        a.new_mail_sample.clear();
        a.new_mail_account.clear();
        for index in plan.remove.into_iter().rev() {
            a.config.accounts.remove(index);
        }
    }
    let before = a.config.accounts.len();
    for index in plan.add {
        let entry = &entries[index];
        let mut mailbox = Account::new();
        mailbox.id = format!("entra-{}", entry.id);
        mailbox.system_id = Some(entry.id.clone());
        mailbox.email = entry.email.clone();
        // Leave the display name unset until a verified sender name is available.
        mailbox.incoming_protocol = IncomingProtocol::Graph;
        mailbox.incoming_host = "graph.microsoft.com".into();
        mailbox.incoming_port = 443;
        mailbox.oauth_provider = libentra::Provider::MicrosoftGraph.id().into();
        a.config.accounts.push(mailbox);
    }
    WATCH.store(0, Ordering::Release);
    if removed {
        let position = a
            .config
            .accounts
            .iter()
            .position(|m| Some(&m.id) == selected.as_ref());
        if unified && a.config.accounts.len() > 1 {
            a.current_account = usize::MAX;
        } else {
            a.current_account = position.unwrap_or(0);
            if position.is_none() {
                a.current_folder = "INBOX".into();
            }
        }
        a.config.active_account = position.unwrap_or(0);
    }
    crate::populate_folder_tree();
    crate::restart_check_timer();
    if a.config.accounts.is_empty() {
        crate::refresh_grid();
        crate::set_status(anyos_std::i18n::t("No accounts configured"));
    } else if removed || before == 0 || unified {
        crate::load_folder_messages();
    }
    if before < a.config.accounts.len()
        && a.config.check_on_startup
        && !ss.worker_active.load(Ordering::Acquire)
    {
        crate::start_sync(if before == 0 { None } else { Some(before) });
    }
    true
}
