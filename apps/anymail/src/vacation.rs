// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Out-of-office responder.
//!
//! anyMail answers new mail while it is running (it checks mail in the
//! background). Every sender gets one answer per week; mailing lists, bulk
//! mail, robots and mail not addressed to the account are never answered.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::format;

use crate::extras;
use crate::mail::compose;
use crate::mail::message::MessageSummary;
use crate::mail::mime;
use crate::mail::rfc2822::EmailAddress;
use crate::storage::maildir;
use crate::{app, applog, outbox};

/// Mail waiting for its answer: (account id, folder, uid).
static mut PENDING: Vec<(String, String, u32)> = Vec::new();

fn pending() -> &'static mut Vec<(String, String, u32)> {
    unsafe { &mut *core::ptr::addr_of_mut!(PENDING) }
}

/// True if `date` (`YYYY-MM-DD`) lies in the active period.
fn active_today(v: &extras::Vacation, today: &str) -> bool {
    v.enabled && (v.from.is_empty() || v.from.as_str() <= today) && (v.to.is_empty() || today <= v.to.as_str())
}

/// Remember new inbox mail of accounts with an active responder.
pub(crate) fn note_batch(account_id: &str, folder: &str, messages: &[MessageSummary]) {
    if !folder.eq_ignore_ascii_case("INBOX") {
        return;
    }
    let now = crate::now_string();
    let today = &now[..10];
    let Some(v) = extras::get().vacation(account_id) else { return };
    if !active_today(v, today) {
        return;
    }
    // Only mail since the responder started (or today) counts.
    let since = if v.from.is_empty() { String::from(today) } else { v.from.clone() };
    for m in messages {
        if m.is_seen() || m.is_junk() || m.date.as_str() < since.as_str() {
            continue;
        }
        let key = (String::from(account_id), String::from(folder), m.uid);
        if !pending().contains(&key) {
            pending().push(key);
        }
    }
}

fn robot_address(addr: &str) -> bool {
    let l = crate::link::ascii_lower(addr);
    let local = l.split('@').next().unwrap_or("");
    ["noreply", "no-reply", "donotreply", "do-not-reply", "mailer-daemon", "postmaster", "bounce", "notifications"]
        .iter()
        .any(|p| local.contains(p))
}

/// Answer one waiting message. Called every few seconds.
pub(crate) fn tick() {
    let Some((account_id, folder, uid)) = pending().pop() else { return };
    let a = app();
    let Some(account) = a.config.accounts.iter().find(|x| x.id == account_id).cloned() else { return };
    let Some(v) = extras::get().vacation(&account_id).cloned() else { return };
    let now_s = crate::now_string();
    if !active_today(&v, &now_s[..10]) {
        return;
    }
    let path = maildir::message_path(&a.base_dir, &account.id, &folder, uid);
    let raw = match maildir::load_message(&path) {
        Some(r) => r,
        None => match crate::fetch_body_on_demand(&account, &folder, uid) {
            Some(r) => {
                maildir::save_message(&path, &r);
                r
            }
            None => return,
        },
    };
    let full = mime::parse_message(&raw);
    if full.is_automatic() {
        return;
    }
    let ids: Vec<(String, String)> = account.sender_identities();
    let own = |addr: &str| ids.iter().any(|(_, e)| e.eq_ignore_ascii_case(addr));
    let sender = if !full.reply_to.is_empty() { full.reply_to[0].clone() } else { full.summary.from.clone() };
    if sender.address.is_empty() || own(&sender.address) || own(&full.summary.from.address) || robot_address(&sender.address) {
        return;
    }
    // Only mail written to the account itself, not Bcc / list copies.
    if !full.summary.to.iter().chain(full.cc.iter()).any(|x| own(&x.address)) {
        return;
    }
    let now = outbox::now();
    let x = extras::get();
    if x.recently_replied(&account_id, &sender.address, now) {
        return;
    }
    let subject = if v.subject.trim().is_empty() {
        format!("{}: {}", anyos_std::i18n::t("Automatic reply"), full.summary.subject)
    } else {
        v.subject.clone()
    };
    let mut headers: Vec<String> = alloc::vec![
        String::from("Auto-Submitted: auto-replied"),
        String::from("Precedence: bulk"),
        String::from("X-Auto-Response-Suppress: All"),
    ];
    if !full.summary.message_id.is_empty() {
        headers.push(format!("In-Reply-To: {}", full.summary.message_id));
        headers.push(format!("References: {}", full.summary.message_id));
    }
    let hdr_refs: Vec<&str> = headers.iter().map(|h| h.as_str()).collect();
    let me = account.sender_identities();
    let from_addr = full
        .summary
        .to
        .iter()
        .chain(full.cc.iter())
        .find(|x| me.iter().any(|(_, e)| e.eq_ignore_ascii_case(&x.address)))
        .map(|x| x.address.clone())
        .unwrap_or_else(|| account.email.clone());
    let from = EmailAddress::with_name(&account.display_name, &from_addr);
    let data = compose::build_simple(&from, &[sender.clone()], &subject, &hdr_refs, "text/plain; charset=UTF-8", &v.body);
    // Remember first: a failing server must not turn into a mail storm.
    x.note_replied(&account_id, &sender.address, now);
    x.save();
    applog::info(&account.email, &format!("Out of office reply to {}", sender.address));
    let _ = outbox::send_quiet(&account, &sender.address, &data);
}
