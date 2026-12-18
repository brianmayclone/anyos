// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Handing messages to the server: immediately, after the undo delay or at a
//! time the user picked ("send later"). Also used for the automatic answers
//! (out of office, calendar replies, unsubscribe requests).

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::format;
use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::extras::{self, Queued};
use crate::mail::message::*;
use crate::mail::mime;
use crate::mail::rfc2822;
use crate::storage::account::Account;
use crate::storage::maildir;
use crate::{app, applog, set_status};

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

/// Seconds since 1970 of the local clock.
pub(crate) fn now() -> i64 {
    let mut buf = [0u8; 8];
    anyos_std::sys::time(&mut buf);
    let year = buf[0] as i64 | ((buf[1] as i64) << 8);
    rfc2822::epoch_secs(&format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, buf[2], buf[3], buf[4], buf[5], buf[6]
    ))
    .unwrap_or(0)
}

/// Hand `data` to the server of `account`. `bcc` has to be passed on for
/// Exchange, which derives the recipients from the headers.
pub(crate) fn transmit(account: &Account, recipients: &[&str], bcc: &[String], data: &[u8]) -> Result<(), String> {
    if account.is_exchange() {
        let mut wire: Vec<u8> = Vec::new();
        if !bcc.is_empty() {
            let list: Vec<&str> = bcc.iter().map(|a| a.as_str()).collect();
            wire.extend_from_slice(format!("Bcc: {}\r\n", list.join(", ")).as_bytes());
        }
        wire.extend_from_slice(data);
        crate::protocol::exchange::send(account, &wire).map_err(|e| format!("{}", e))
    } else if account.is_local() {
        Err(String::from("Local storage accounts cannot send mail."))
    } else if crate::compose_win::deliver(account, recipients, data) {
        Ok(())
    } else {
        Err(String::from("SMTP delivery failed (see the log)."))
    }
}

/// Keep a copy of a sent message in the Sent folder (and on the IMAP server).
/// Returns a status text.
fn store_sent_copy(account_idx: usize, account: &Account, data: &[u8], has_attach: bool) -> String {
    let a = app();
    let base = a.base_dir.clone();
    let idx_path = maildir::index_path(&base, &account.id, "Sent");
    let mut sent = maildir::load_index(&idx_path);
    let uid = if account.is_exchange() {
        crate::protocol::exchange::alloc_local_uid(&base, &account.id)
    } else {
        sent.iter().map(|m| m.uid).max().unwrap_or(0) + 1
    };
    let mut summary = mime::parse_headers_only(data);
    summary.uid = uid;
    summary.date = crate::now_string();
    summary.size = data.len() as u64;
    summary.flags = FLAG_SEEN | if has_attach { FLAG_HAS_ATTACHMENT } else { 0 };
    maildir::save_message(&maildir::message_path(&base, &account.id, "Sent", uid), data);
    sent.push(summary);
    maildir::save_index(&idx_path, &sent);

    let mut status = String::from(t("Message sent successfully"));
    if account.is_imap() {
        if let Err(err) = crate::remote_imap_append(account, "Sent", data) {
            status = format!("Sent locally, IMAP append pending: {}", err);
        }
    }
    if a.current_account == account_idx && a.current_folder == "Sent" {
        crate::load_folder_messages();
    }
    status
}

/// Send now and keep the Sent copy. Used by the compose window and the queue.
pub(crate) fn send_now(
    account_idx: usize,
    recipients: &[&str],
    bcc: &[String],
    data: &[u8],
    has_attach: bool,
) -> Result<(), String> {
    let a = app();
    let account = a.config.accounts.get(account_idx).ok_or_else(|| String::from("Unknown account"))?.clone();
    let via = if account.is_exchange() { crate::protocol::exchange::label(&account).into() } else { account.smtp_host.clone() };
    set_status(&format!("Sending via {}...", via));
    if let Err(e) = transmit(&account, recipients, bcc, data) {
        applog::error(&account.email, &format!("Send failed: {}", e));
        set_status(&format!("{}: {}", t("Send failed"), e));
        return Err(e);
    }
    applog::info(
        &account.email,
        &format!("Message sent to {} recipient(s) via {}", recipients.len(), via),
    );
    let status = store_sent_copy(account_idx, &account, data, has_attach);
    set_status(&status);
    crate::sync_after_send(account_idx);
    Ok(())
}

/// Send a small automatic message (no Sent copy, no window).
pub(crate) fn send_quiet(account: &Account, to: &str, data: &[u8]) -> Result<(), String> {
    let r = transmit(account, &[to], &[], data);
    match &r {
        Ok(()) => applog::info(&account.email, &format!("Automatic message sent to {}", to)),
        Err(e) => applog::error(&account.email, &format!("Automatic message to {} failed: {}", to, e)),
    }
    r
}

// ── Queue ───────────────────────────────────────────────────────────────────

static mut BUSY: bool = false;

/// Put a message into the outbox. `at` = send time.
pub(crate) fn enqueue(
    account_idx: usize,
    at: i64,
    scheduled: bool,
    recipients: Vec<String>,
    bcc: Vec<String>,
    to_text: String,
    subject: String,
    has_attach: bool,
    data: &[u8],
) -> Option<u32> {
    let account_id = app().config.accounts.get(account_idx)?.id.clone();
    extras::get().enqueue(
        Queued {
            id: 0,
            account_id,
            send_at: at,
            recipients,
            bcc,
            has_attach,
            subject,
            to_text,
            scheduled,
            error: String::new(),
            retry_at: 0,
        },
        data,
    )
}

/// Send what is due. Called every second.
pub(crate) fn tick() {
    unsafe {
        if BUSY {
            return;
        }
    }
    let now = now();
    let due = extras::get().queue.iter().find(|q| q.send_at <= now && q.retry_at <= now).cloned();
    let Some(q) = due else { return };
    unsafe { BUSY = true };
    dispatch(&q, now);
    unsafe { BUSY = false };
}

fn dispatch(q: &Queued, now: i64) {
    let x = extras::get();
    let a = app();
    let Some(idx) = a.config.accounts.iter().position(|acc| acc.id == q.account_id) else {
        x.remove_queued(q.id);
        return;
    };
    let Some(data) = x.queued_data(q.id) else {
        x.remove_queued(q.id);
        return;
    };
    let rcpt: Vec<&str> = q.recipients.iter().map(|s| s.as_str()).collect();
    match send_now(idx, &rcpt, &q.bcc, &data, q.has_attach) {
        Ok(()) => extras::get().remove_queued(q.id),
        Err(e) => {
            let x = extras::get();
            if let Some(slot) = x.queue.iter_mut().find(|e| e.id == q.id) {
                slot.error = e;
                slot.retry_at = now + 60;
            }
            x.save();
        }
    }
}

/// Take a queued message back into a compose window.
pub(crate) fn reopen(id: u32) {
    let x = extras::get();
    let Some(q) = x.queue.iter().find(|q| q.id == id).cloned() else { return };
    let Some(data) = x.queued_data(id) else { return };
    x.remove_queued(id);
    let mut full = mime::parse_message(&data);
    full.bcc = q.bcc.iter().map(|b| rfc2822::parse_address(b)).collect();
    crate::open_compose_from(ComposeMode::EditAsNew, &full);
}

/// Wording of a send time for the user.
pub(crate) fn when_text(at: i64) -> String {
    let s = rfc2822::from_epoch(at);
    String::from(&s[..16])
}

// ── Undo window ─────────────────────────────────────────────────────────────

static mut UNDO_WIN: Option<(anyui::Window, u32)> = None;

/// Small window with a countdown and an Undo button. The message is handed
/// over when the countdown ends (the queue does that, the window only shows it).
pub(crate) fn show_undo(id: u32, send_at: i64) {
    close_undo();
    let win = anyui::Window::new(t("Sending"), -1, -1, 340, 110);
    let colors = crate::tc();
    win.set_color(colors.window_bg);
    let v = win_view(&win);
    v.set_color(colors.window_bg);
    let label = anyui::Label::new("");
    label.set_position(16, 16);
    label.set_size(300, 24);
    label.set_text_color(colors.text);
    v.add(&label);
    let undo = crate::ui::style::Pill::new(&v, 16, 52, 120, 32, t("Undo"), crate::ui::style::Kind::Primary);
    let close = crate::ui::style::Pill::new(&v, 148, 52, 120, 32, t("Close"), crate::ui::style::Kind::Secondary);
    let update = move || {
        let left = send_at - now();
        if left <= 0 || !extras::get().queue.iter().any(|q| q.id == id) {
            close_undo();
            return;
        }
        label.set_text(&format!("{} {} s", t("Message is sent in"), left));
    };
    update();
    let timer = anyui::set_timer(500, update);
    unsafe { *core::ptr::addr_of_mut!(UNDO_WIN) = Some((win.clone(), timer)) };
    undo.on_click(move |_| {
        close_undo();
        reopen(id);
    });
    close.on_click(|_| close_undo());
    win.on_close(|_| {
        // Closing the window keeps the send.
        if let Some((_, timer)) = unsafe { (*core::ptr::addr_of_mut!(UNDO_WIN)).take() } {
            anyui::kill_timer(timer);
        }
    });
}

fn win_view(win: &anyui::Window) -> anyui::View {
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_FILL);
    win.add(&v);
    v
}

fn close_undo() {
    if let Some((win, timer)) = unsafe { (*core::ptr::addr_of_mut!(UNDO_WIN)).take() } {
        anyui::kill_timer(timer);
        win.destroy();
    }
}
