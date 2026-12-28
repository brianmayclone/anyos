// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Compose window: rich text editor (fonts, bold/italic/underline, colors,
//! lists, quotes, alignment, links), To/Cc/Bcc with address completion,
//! attachments, per-account signature, priority, return receipt, drafts
//! with auto-save, and sending via SMTP as `multipart/alternative`.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use anyos_std::format;
use libanyui_client as anyui;
use libanyui_client::{IconType, Widget};

use crate::mail::compose as mime_compose;
use crate::mail::message::*;
use crate::mail::rfc2822::{self, EmailAddress};
use crate::protocol::smtp::SmtpClient;
use crate::signatures::{Sig, SigSet};
use crate::storage::account::Account;
use crate::storage::maildir;
use crate::ui::{self, format_bar, style};
use crate::{app, applog, extras, link, oauth, outbox, secure, set_status, tc};

const WIN_W: u32 = 880;
const WIN_H: u32 = 740;
/// Largest total attachment size accepted for sending.
const MAX_ATTACH_BYTES: usize = 25 * 1024 * 1024;
const AUTOSAVE_MS: u32 = 120_000;

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

/// Mutable state shared by the window's callbacks.
struct State {
    account_id: String,
    /// Sender shown in the From header (account address or an alias).
    from_name: String,
    from_email: String,
    /// Entries of the From list: (stable account ID, name, address).
    from_entries: Vec<(String, String, String)>,
    attachments: Vec<Attachment>,
    in_reply_to: String,
    references: String,
    /// UID of this message in the local Drafts folder (once saved).
    draft_uid: Option<u32>,
    /// Content changed since the last save.
    dirty: bool,
    /// Window is closing after a successful send; skip the draft save.
    done: bool,
    /// Selected signature: 0 = none, n = n-th signature of the account.
    sig_choice: usize,
}

impl State {
    // Re-resolve the original identity after an Internet Accounts update.
    // A vanished account must never fall back to another sender at the same index.
    fn account_idx(&self) -> usize {
        app().config.accounts.iter().position(|a| a.id == self.account_id).unwrap_or(usize::MAX)
    }
}


/// Widgets of one compose window (all handles are `Copy`).
#[derive(Clone, Copy)]
struct Ui {
    win: anyui::Window,
    to: anyui::AutoCompleteTextField,
    cc: anyui::AutoCompleteTextField,
    bcc: anyui::AutoCompleteTextField,
    subject: anyui::TextField,
    editor: anyui::RichTextEditor,
    from_list: anyui::DropDown,
    priority: anyui::DropDown,
    sig_list: anyui::DropDown,
    receipt: anyui::Checkbox,
    plain_only: anyui::Checkbox,
    /// 0 none, 1-3 S/MIME (sign, encrypt, both), 4-6 OpenPGP.
    security: anyui::DropDown,
    attach_list: anyui::ListBox,
    attach_panel: anyui::View,
    attach_title: anyui::Label,
}

type Shared = Rc<RefCell<State>>;

fn field_text(c: &anyui::Control) -> String {
    let mut buf = [0u8; 8192];
    let n = c.get_text(&mut buf) as usize;
    String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""))
}

fn address_list(c: &anyui::Control) -> Vec<EmailAddress> {
    let text = field_text(c).replace(';', ",");
    rfc2822::parse_address_list(&text)
        .into_iter()
        .filter(|a| !a.address.is_empty())
        .collect()
}

fn join_addresses(list: &[EmailAddress]) -> String {
    list.iter()
        .map(|a| a.to_header_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn is_html_text(s: &str) -> bool {
    s.trim_start().starts_with('<')
}

/// Convert an HTML message body to plain text using the editor's importer.
fn html_to_plain(html: &str) -> String {
    let tmp = anyui::RichTextEditor::new();
    tmp.set_html(html);
    let text = tmp.plain_text(0);
    tmp.remove();
    text
}

fn label_of(account: &Account) -> String {
    if account.display_name.is_empty() {
        account.email.clone()
    } else {
        format!("{} <{}>", account.display_name, account.email)
    }
}

/// Apply signature number `choice` (0 = none) of the account to the editor.
fn apply_signature(ui: &Ui, account: &Account, choice: usize) {
    let set = SigSet::parse(&account.signature, t("Signature"));
    match choice.checked_sub(1).and_then(|i| set.items.get(i)) {
        Some(sig) if !SigSet::is_blank(&sig.body) => {
            ui.editor.set_signature(&sig.body, is_html_text(&sig.body));
        }
        _ => ui.editor.set_signature("", false),
    }
}

/// Refill the signature dropdown for `account` and select `choice`.
fn refresh_signature_list(ui: &Ui, account: &Account, choice: usize) {
    let set = SigSet::parse(&account.signature, t("Signature"));
    ui.sig_list.set_items(&set.dropdown_items(t("(none)")));
    ui.sig_list.set_selected_index(choice.min(set.items.len()) as u32);
}

/// The signature manager saved: refresh the dropdown and the message text.
fn after_signatures_changed(ui: &Ui, state: &Shared, enable: bool) {
    let idx = state.borrow().account_idx();
    let a = app();
    let Some(acc) = a.config.accounts.get(idx) else { return };
    let set = SigSet::parse(&acc.signature, t("Signature"));
    let mut choice = state.borrow().sig_choice;
    if choice > set.items.len() || (enable && choice == 0) {
        choice = set.default_choice().max(if enable { 1 } else { 0 }).min(set.items.len());
    }
    {
        let mut st = state.borrow_mut();
        st.sig_choice = choice;
        st.dirty = true;
    }
    refresh_signature_list(ui, acc, choice);
    apply_signature(ui, acc, choice);
}

fn refresh_attachments(ui: &Ui, st: &State) {
    let mut items = String::new();
    let mut total = 0usize;
    for (i, a) in st.attachments.iter().enumerate() {
        if i > 0 {
            items.push('|');
        }
        items.push_str(&a.filename.replace('|', "_"));
        items.push_str("  (");
        items.push_str(&anyos_std::i18n::size(a.data.len() as u64));
        items.push(')');
        total += a.data.len();
    }
    ui.attach_list.set_items(&items);
    ui.attach_title.set_text(&format!(
        "{}: {}  ({})",
        t("Attachments"),
        st.attachments.len(),
        anyos_std::i18n::size(total as u64)
    ));
    ui.attach_panel.set_visible(!st.attachments.is_empty());
}

fn add_attachment(ui: &Ui, state: &Shared) {
    let path = match anyui::FileDialog::open_file() {
        Some(p) => p,
        None => return,
    };
    add_attachment_path(ui, state, &path);
}

/// Add one filesystem path, shared by the picker and drag-and-drop.
fn add_attachment_path(ui: &Ui, state: &Shared, path: &str) {
    let data = match anyos_std::fs::read_to_vec(path) {
        Ok(d) => d,
        Err(_) => {
            anyui::MessageBox::show(
                anyui::MessageBoxType::Alert,
                &format!("{}: {}", t("Cannot read file"), path),
                Some("OK"),
            );
            return;
        }
    };
    let name = path.rsplit('/').next().unwrap_or("attachment");
    let mut st = state.borrow_mut();
    let total: usize = st.attachments.iter().map(|a| a.data.len()).sum::<usize>() + data.len();
    if total > MAX_ATTACH_BYTES {
        drop(st);
        anyui::MessageBox::show(
            anyui::MessageBoxType::Warning,
            t("The attachments exceed the 25 MB limit."),
            Some("OK"),
        );
        return;
    }
    st.attachments.push(Attachment {
        filename: String::from(name),
        content_type: String::from(mime_compose::guess_content_type(name)),
        size: data.len() as u64,
        data,
        content_id: String::new(),
    });
    st.dirty = true;
    refresh_attachments(ui, &st);
}

// ── Message assembly ─────────────────────────────────────────────────

struct Built {
    from: EmailAddress,
    to: Vec<EmailAddress>,
    cc: Vec<EmailAddress>,
    bcc: Vec<EmailAddress>,
    subject: String,
    data: Vec<u8>,
}

/// Serialize the window contents. `for_draft` keeps the Bcc header.
fn build(ui: &Ui, state: &Shared, for_draft: bool) -> Option<Built> {
    let st = state.borrow();
    let a = app();
    let account = a.config.accounts.get(st.account_idx())?.clone();
    let from = EmailAddress::with_name(&st.from_name, &st.from_email);
    let reply_to: Vec<EmailAddress> = account
        .reply_to
        .split(|c| c == ',' || c == ';')
        .map(|x| x.trim())
        .filter(|x| x.contains('@'))
        .map(EmailAddress::new)
        .collect();
    let to = address_list(&ui.to);
    let cc = address_list(&ui.cc);
    let bcc = address_list(&ui.bcc);
    let subject = field_text(&ui.subject);
    let subject = String::from(subject.trim());

    let text = ui.editor.plain_text(76);
    let html = if ui.plain_only.get_state() != 0 {
        String::new()
    } else {
        format!(
            "<html><head><meta charset=\"utf-8\"></head>\
             <body style=\"font-family:Helvetica,Arial,sans-serif;font-size:14px\">\n{}</body></html>",
            ui.editor.html()
        )
    };
    let priority = match ui.priority.selected_index() {
        1 => 1,
        2 => 5,
        _ => 3,
    };
    // Images pasted/inserted into the text travel as related parts.
    let inline: Vec<Attachment> = if html.is_empty() {
        Vec::new()
    } else {
        ui.editor
            .images()
            .into_iter()
            .enumerate()
            .map(|(i, (cid, mime, data))| {
                let ext = match mime.as_str() {
                    "image/png" => "png",
                    "image/gif" => "gif",
                    _ => "jpg",
                };
                Attachment {
                    filename: format!("image{}.{}", i + 1, ext),
                    content_type: mime,
                    size: data.len() as u64,
                    data,
                    content_id: cid,
                }
            })
            .collect()
    };
    let extra = mime_compose::Extras {
        bcc: if for_draft { &bcc } else { &[] },
        reply_to: &reply_to,
        priority,
        return_receipt: ui.receipt.get_state() != 0,
        inline: &inline,
    };
    let data = mime_compose::build_message_ex(
        &from,
        &to,
        &cc,
        &subject,
        &text,
        &html,
        &st.attachments,
        &st.in_reply_to,
        &st.references,
        &extra,
    );
    Some(Built {
        from,
        to,
        cc,
        bcc,
        subject,
        data,
    })
}

fn is_empty_compose(ui: &Ui, state: &Shared) -> bool {
    field_text(&ui.to).trim().is_empty()
        && field_text(&ui.cc).trim().is_empty()
        && field_text(&ui.subject).trim().is_empty()
        && ui.editor.char_count() == 0
        && state.borrow().attachments.is_empty()
}

// ── Drafts ───────────────────────────────────────────────────────────

fn reload_if_showing(account_idx: usize, folder: &str) {
    let a = app();
    if a.current_account == account_idx && a.current_folder == folder {
        crate::load_folder_messages();
    }
}

/// Save (or update) the draft. `silent` = auto-save: no status text and no
/// copy on the IMAP server.
fn save_draft(ui: &Ui, state: &Shared, silent: bool) {
    let built = match build(ui, state, true) {
        Some(b) => b,
        None => return,
    };
    let (account_idx, old_uid) = {
        let st = state.borrow();
        (st.account_idx(), st.draft_uid)
    };
    let a = app();
    let account = match a.config.accounts.get(account_idx) {
        Some(acc) => acc.clone(),
        None => return,
    };
    let base = a.base_dir.clone();
    let idx_path = maildir::index_path(&base, &account.id, "Drafts");
    let mut drafts = maildir::load_index(&idx_path);
    let uid = match old_uid {
        Some(u) => u,
        None if account.is_exchange() => crate::protocol::exchange::alloc_local_uid(&base, &account.id),
        None => drafts.iter().map(|m| m.uid).max().unwrap_or(0) + 1,
    };

    let mut summary = MessageSummary::new();
    summary.uid = uid;
    summary.from = built.from.clone();
    summary.to = built.to.clone();
    summary.subject = built.subject.clone();
    summary.date = crate::now_string();
    summary.size = built.data.len() as u64;
    summary.flags = FLAG_DRAFT | FLAG_SEEN;
    if !state.borrow().attachments.is_empty() {
        summary.flags |= FLAG_HAS_ATTACHMENT;
    }

    maildir::save_message(&maildir::message_path(&base, &account.id, "Drafts", uid), &built.data);
    match drafts.iter_mut().find(|m| m.uid == uid) {
        Some(slot) => *slot = summary,
        None => drafts.push(summary),
    }
    maildir::save_index(&idx_path, &drafts);

    {
        let mut st = state.borrow_mut();
        st.draft_uid = Some(uid);
        st.dirty = false;
    }
    if !silent {
        if account.is_imap() {
            let _ = crate::remote_imap_append(&account, "Drafts", &built.data);
        } else if account.is_exchange() {
            let _ = crate::protocol::exchange::save_draft(&account, &built.data);
        }
        set_status(t("Draft saved"));
    }
    reload_if_showing(account_idx, "Drafts");
}

fn delete_draft(state: &Shared) {
    let (account_idx, uid) = {
        let st = state.borrow();
        (st.account_idx(), st.draft_uid)
    };
    let uid = match uid {
        Some(u) => u,
        None => return,
    };
    let a = app();
    if let Some(account) = a.config.accounts.get(account_idx) {
        let base = a.base_dir.clone();
        let idx_path = maildir::index_path(&base, &account.id, "Drafts");
        let mut drafts = maildir::load_index(&idx_path);
        drafts.retain(|m| m.uid != uid);
        maildir::save_index(&idx_path, &drafts);
        maildir::delete_message(&maildir::message_path(&base, &account.id, "Drafts", uid));
    }
    state.borrow_mut().draft_uid = None;
    reload_if_showing(account_idx, "Drafts");
}

// ── Sending ──────────────────────────────────────────────────────────

fn warn(text: &str) {
    anyui::MessageBox::show(anyui::MessageBoxType::Warning, text, Some("OK"));
}

/// Local storage accounts cannot send: offer to keep the message as a draft.
fn local_send_dialog(ui: &Ui, state: &Shared) {
    let colors = tc();
    let ui = *ui;
    let win = anyui::Window::new(t("Cannot send"), -1, -1, 460, 150);
    win.set_color(colors.window_bg);
    win.set_modal(&ui.win);
    let msg = anyui::Label::new(t("This is a local storage account and cannot send mail. Save the message as a draft instead?"));
    msg.set_position(16, 16);
    msg.set_size(428, 50);
    msg.set_text_color(colors.text);
    win.add(&msg);
    let no = style::Pill::new(&win, 246, 90, 90, 32, t("Cancel"), style::Kind::Secondary);
    let yes = style::Pill::new(&win, 346, 90, 98, 32, t("Save draft"), style::Kind::Primary);
    let w = win.clone();
    no.on_click(move |_| w.destroy());
    let w = win.clone();
    let state = state.clone();
    yes.on_click(move |_| {
        w.destroy();
        save_draft(&ui, &state, false);
        state.borrow_mut().done = true;
        ui.win.destroy();
    });
    win.on_close(|_| {});
}

/// The text mentions an attachment but none is attached: ask before sending.
/// "Attach file" opens the file picker, "Send anyway" sends without one.
fn missing_attachment_dialog(ui: &Ui, state: &Shared, when: Option<i64>, keyword: &str) {
    let colors = tc();
    let ui = *ui;
    let win = anyui::Window::new(t("Attachment missing?"), -1, -1, 500, 160);
    win.set_color(colors.window_bg);
    win.set_modal(&ui.win);
    let msg = anyui::Label::new(&format!(
        "{} (\u{201E}{}\u{201C})",
        t("Your message mentions an attachment, but no file is attached."),
        keyword
    ));
    msg.set_position(16, 16);
    msg.set_size(468, 60);
    msg.set_text_color(colors.text);
    win.add(&msg);
    let cancel = style::Pill::new(&win, 16, 100, 100, 32, t("Cancel"), style::Kind::Secondary);
    let anyway = style::Pill::new(&win, 206, 100, 130, 32, t("Send anyway"), style::Kind::Secondary);
    let attach = style::Pill::new(&win, 346, 100, 138, 32, t("Attach file"), style::Kind::Primary);
    let w = win.clone();
    cancel.on_click(move |_| w.destroy());
    let w = win.clone();
    let st = state.clone();
    anyway.on_click(move |_| {
        w.destroy();
        send_checked(&ui, &st, when, true);
    });
    let w = win.clone();
    let st = state.clone();
    attach.on_click(move |_| {
        w.destroy();
        add_attachment(&ui, &st);
    });
    win.on_close(|_| {});
}

/// Keyword of an attachment reference in the user's own text, if the
/// message carries no attachment (files or inline images).
fn forgotten_attachment(ui: &Ui, state: &Shared) -> Option<&'static str> {
    if !state.borrow().attachments.is_empty() {
        return None;
    }
    let subject = field_text(&ui.subject);
    let kw = crate::mail::attach_check::mentioned_attachment(&subject, &ui.editor.plain_text(0))?;
    if ui.plain_only.get_state() == 0 && !ui.editor.images().is_empty() {
        return None;
    }
    Some(kw)
}

fn send(ui: &Ui, state: &Shared) {
    send_at(ui, state, None);
}

/// Send now (or after the undo delay) or, with `when`, at that moment.
fn send_at(ui: &Ui, state: &Shared, when: Option<i64>) {
    send_checked(ui, state, when, false);
}

/// `attach_confirmed`: the user already chose to send without attachment.
fn send_checked(ui: &Ui, state: &Shared, when: Option<i64>, attach_confirmed: bool) {
    let (account_idx, total_attach) = {
        let st = state.borrow();
        (
            st.account_idx(),
            st.attachments.iter().map(|a| a.data.len()).sum::<usize>(),
        )
    };
    let a = app();
    let account = match a.config.accounts.get(account_idx) {
        Some(acc) => acc.clone(),
        None => {
            anyui::MessageBox::show(anyui::MessageBoxType::Warning, t("The sending account is no longer available. Choose another sender."), Some("OK"));
            return;
        },
    };
    if account.is_local() {
        local_send_dialog(ui, state);
        return;
    }
    let to = address_list(&ui.to);
    let cc = address_list(&ui.cc);
    let bcc = address_list(&ui.bcc);
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        warn(t("Please enter a recipient."));
        return;
    }
    for addr in to.iter().chain(cc.iter()).chain(bcc.iter()) {
        let at = addr.address.find('@');
        // Single-label domains are valid (intranet hosts, the local test account
        // test@anyos), so only require a non-empty domain without blanks.
        let ok = matches!(at, Some(i) if i > 0
            && i + 1 < addr.address.len()
            && !addr.address[i + 1..].contains('@')
            && !addr.address.contains(char::is_whitespace));
        if !ok {
            warn(&format!("{}: {}", t("Invalid recipient address"), addr.address));
            return;
        }
    }
    if total_attach > MAX_ATTACH_BYTES {
        warn(t("The attachments exceed the 25 MB limit."));
        return;
    }
    if !attach_confirmed {
        if let Some(kw) = forgotten_attachment(ui, state) {
            missing_attachment_dialog(ui, state, when, kw);
            return;
        }
    }
    let mut built = match build(ui, state, false) {
        Some(b) => b,
        None => return,
    };
    let sel = ui.security.selected_index();
    if sel > 0 {
        let (pgp, mode) = match sel {
            1 => (false, secure::Mode::Sign),
            2 => (false, secure::Mode::Encrypt),
            3 => (false, secure::Mode::SignEncrypt),
            4 => (true, secure::Mode::Sign),
            5 => (true, secure::Mode::Encrypt),
            _ => (true, secure::Mode::SignEncrypt),
        };
        let all: Vec<String> = built
            .to
            .iter()
            .chain(built.cc.iter())
            .chain(bcc.iter())
            .map(|a| a.address.clone())
            .collect();
        match secure::protect(core::mem::take(&mut built.data), pgp, mode, &built.from.address, &all) {
            Ok(d) => built.data = d,
            Err(e) => {
                warn(&e);
                return;
            }
        }
    }

    let recipients: Vec<String> = built
        .to
        .iter()
        .chain(built.cc.iter())
        .chain(bcc.iter())
        .map(|a| a.address.clone())
        .collect();
    let bcc_list: Vec<String> = bcc.iter().map(|a| a.address.clone()).collect();
    let has_attach = !state.borrow().attachments.is_empty();
    let delay = if when.is_some() { 0 } else { extras::get().undo_secs as i64 };

    if when.is_none() && delay == 0 {
        // Immediate: errors keep the window open.
        let rcpt: Vec<&str> = recipients.iter().map(|s| s.as_str()).collect();
        if let Err(e) = outbox::send_now(account_idx, &rcpt, &bcc_list, &built.data, has_attach) {
            warn(&format!("{}: {}", t("Send failed"), e));
            return;
        }
        delete_draft(state);
        state.borrow_mut().done = true;
        ui.win.destroy();
        return;
    }

    // Held back: undo delay or chosen send time.
    let at = when.unwrap_or_else(|| outbox::now() + delay);
    let to_text = built.to.iter().map(|x| x.address.as_str()).collect::<Vec<_>>().join(", ");
    let Some(id) = outbox::enqueue(
        account_idx,
        at,
        when.is_some(),
        recipients,
        bcc_list,
        to_text,
        built.subject.clone(),
        has_attach,
        &built.data,
    ) else {
        warn(t("The message could not be stored in the outbox."));
        return;
    };
    delete_draft(state);
    state.borrow_mut().done = true;
    ui.win.destroy();
    if when.is_some() {
        set_status(&format!("{} {}", t("Message scheduled for"), outbox::when_text(at)));
    } else {
        set_status(t("Message queued."));
        outbox::show_undo(id, at);
    }
}

/// Ask for a send time and queue the message for it.
fn schedule_dialog(ui: &Ui, state: &Shared) {
    let (ui, state) = (*ui, state.clone());
    crate::dialogs::pick_time(t("Send later"), t("Send this message:"), t("Schedule"), move |at| {
        send_at(&ui, &state, Some(at));
    });
}

/// Connect to the SMTP server and hand over the message.
pub(crate) fn deliver(account: &Account, recipients: &[&str], message: &[u8]) -> bool {
    let mut smtp = SmtpClient::new();
    if let Err(e) = smtp.connect(&account.smtp_host, account.smtp_port, account.smtp_use_tls()) {
        crate::smtp_fail(&account.email, "SMTP connect failed", &e);
        return false;
    }
    let domain = rfc2822::domain_of(&account.email);
    if let Err(e) = smtp.ehlo(domain) {
        crate::smtp_fail(&account.email, "SMTP EHLO failed", &e);
        smtp.quit();
        return false;
    }
    if account.smtp_use_starttls() {
        if let Err(e) = smtp.starttls() {
            crate::smtp_fail(&account.email, "SMTP STARTTLS failed", &e);
            smtp.quit();
            return false;
        }
        let _ = smtp.ehlo(domain);
    }
    let user = if account.smtp_user.is_empty() { &account.incoming_user } else { &account.smtp_user };
    let pass = if account.smtp_pass.is_empty() { &account.incoming_pass } else { &account.smtp_pass };
    let auth = if account.is_oauth() {
        oauth::smtp_login(&mut smtp, account, user).map_err(|e| format!("{}", e))
    } else if smtp.has_capability("AUTH PLAIN") {
        smtp.auth_plain(user, pass).map_err(|e| format!("{}", e))
    } else {
        smtp.auth_login(user, pass).map_err(|e| format!("{}", e))
    };
    if let Err(e) = auth {
        crate::smtp_fail(&account.email, "SMTP AUTH failed", &e);
        smtp.quit();
        return false;
    }
    if let Err(e) = smtp.send_mail(&account.email, recipients, message) {
        crate::smtp_fail(&account.email, "Send failed", &e);
        smtp.quit();
        return false;
    }
    smtp.quit();
    true
}

// ── Signature manager ────────────────────────────────────────────────

struct Work {
    set: SigSet,
    sel: usize,
    /// Suppresses list callbacks while the dialog updates the list itself.
    busy: bool,
}

/// Dialog to manage the signatures of `account_idx` (create, rename, edit,
/// delete, choose the default); calls `on_saved` after saving.
/// Address book picker: filter the contacts, select one and add it to `field`.
fn address_book_dialog(owner: &anyui::Window, field: anyui::AutoCompleteTextField, title: &str) {
    let colors = tc();
    app().address_book.refresh();
    let contacts: Vec<(String, String)> = app()
        .address_book
        .contacts
        .iter()
        .filter(|c| !c.email.is_empty())
        .map(|c| {
            let label = if c.name.is_empty() {
                c.email.clone()
            } else {
                format!("{} <{}>", c.name, c.email)
            };
            (label.replace('|', " "), label)
        })
        .collect();

    let win = anyui::Window::new(&format!("{}: {}", t("Address book"), title), -1, -1, 460, 440);
    win.set_color(colors.window_bg);
    win.set_modal(owner);

    let filter = anyui::TextField::new();
    filter.set_position(16, 12);
    filter.set_size(428, 26);
    filter.set_placeholder(t("Search contacts"));
    win.add(&filter);

    let list = anyui::ListBox::new("");
    list.set_position(16, 46);
    list.set_size(428, 296);
    win.add(&list);

    let hint = anyui::Label::new("");
    hint.set_position(16, 350);
    hint.set_size(428, 20);
    hint.set_text_color(colors.text_secondary);
    win.add(&hint);

    let close = style::Pill::new(&win, 246, 382, 90, 32, t("Close"), style::Kind::Secondary);
    let add = style::Pill::new(&win, 346, 382, 98, 32, t("Add"), style::Kind::Primary);

    // Indices into `contacts` currently shown in the list.
    let shown: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let refill = {
        let shown = shown.clone();
        let contacts = contacts.clone();
        move || {
            let q = field_text(&filter).to_lowercase();
            let mut idx = shown.borrow_mut();
            idx.clear();
            let mut items: Vec<&str> = Vec::new();
            for (i, (shown_label, full)) in contacts.iter().enumerate() {
                if q.is_empty() || full.to_lowercase().contains(q.as_str()) {
                    idx.push(i);
                    items.push(shown_label.as_str());
                }
            }
            list.set_items(&items.join("|"));
            if !items.is_empty() {
                list.set_selected_index(0);
            }
            hint.set_text(&if contacts.is_empty() {
                String::from(t("The address book is empty."))
            } else {
                format!("{} / {}", items.len(), contacts.len())
            });
        }
    };
    refill();
    {
        let refill = refill.clone();
        filter.on_text_changed(move |_| refill());
    }
    {
        let shown = shown.clone();
        let contacts = contacts.clone();
        add.on_click(move |_| {
            let sel = list.selected_index() as usize;
            let Some(&i) = shown.borrow().get(sel) else { return };
            let entry = &contacts[i].1;
            let cur = field_text(&field);
            let cur = cur.trim().trim_end_matches(|c| c == ',' || c == ';').trim();
            let new = if cur.is_empty() {
                entry.clone()
            } else {
                format!("{}, {}", cur, entry)
            };
            field.set_text(&new);
        });
    }
    let w = win.clone();
    close.on_click(move |_| w.destroy());
    win.on_close(|_| {});
    filter.focus();
}

fn signature_dialog(owner: &anyui::Window, account_idx: usize, on_saved: impl FnMut() + 'static) {
    let a = app();
    let account = match a.config.accounts.get(account_idx) {
        Some(acc) => acc.clone(),
        None => return,
    };
    let colors = tc();
    let win = anyui::Window::new(
        &format!("{}: {}", t("Signatures"), account.email),
        -1,
        -1,
        860,
        540,
    );
    win.set_color(colors.window_bg);
    win.set_modal(owner);

    let mut set = SigSet::parse(&account.signature, t("Signature"));
    if set.items.is_empty() {
        set.items.push(Sig {
            name: String::from(t("Signature")),
            body: String::new(),
        });
        set.default = Some(0);
    }
    let work = Rc::new(RefCell::new(Work { set, sel: 0, busy: false }));

    let editor = anyui::RichTextEditor::new();
    editor.set_color(colors.editor_bg);
    editor.set_text_color(colors.text);
    editor.set_dock(anyui::DOCK_FILL);

    let win_for_link = win.clone();
    let win_for_find = win.clone();
    let bar = format_bar::build(
        editor,
        860,
        t,
        move || format_bar::link_dialog(&win_for_link, editor, t),
        move || {
            let _ = &win_for_find;
            format_bar::find_dialog(editor, t)
        },
    );
    win.add(&bar.view);

    let footer = anyui::View::new();
    footer.set_dock(anyui::DOCK_BOTTOM);
    footer.set_size(860, 48);
    footer.set_color(colors.toolbar_bg);
    win.add(&footer);
    let cancel = style::Pill::new(&footer, 660, 8, 90, 32, t("Cancel"), style::Kind::Secondary);
    let save = style::Pill::new(&footer, 760, 8, 90, 32, t("Save"), style::Kind::Primary);
    let hint = anyui::Label::new(t("Added below the message after a \"-- \" line."));
    hint.set_position(14, 14);
    hint.set_size(620, 20);
    hint.set_text_color(colors.text_secondary);
    footer.add(&hint);

    // Left: list of signatures.
    let side = anyui::View::new();
    side.set_dock(anyui::DOCK_LEFT);
    side.set_size(210, 100);
    side.set_color(colors.card_bg);
    win.add(&side);
    let list = anyui::ListBox::new("");
    list.set_position(8, 8);
    list.set_size(194, 330);
    side.add(&list);
    let btn_new = style::Pill::new(&side, 8, 346, 94, 30, t("New"), style::Kind::Secondary);
    let btn_del = style::Pill::new(&side, 108, 346, 94, 30, t("Delete"), style::Kind::Secondary);

    // Name row.
    let row = anyui::View::new();
    row.set_dock(anyui::DOCK_TOP);
    row.set_size(650, 40);
    row.set_color(colors.window_bg);
    win.add(&row);
    let name_label = anyui::Label::new(&format!("{}:", t("Name")));
    name_label.set_position(12, 10);
    name_label.set_size(56, 20);
    name_label.set_text_color(colors.text_secondary);
    row.add(&name_label);
    let name_field = anyui::TextField::new();
    name_field.set_position(70, 7);
    name_field.set_size(300, 26);
    row.add(&name_field);
    let default_cb = anyui::Checkbox::new(t("Use for new messages"));
    default_cb.set_position(386, 10);
    default_cb.set_size(240, 20);
    row.add(&default_cb);
    win.add(&editor);

    // Write the edited fields back into the selected signature.
    let commit = move |w: &mut Work| {
        let sel = w.sel;
        let make_default = default_cb.get_state() != 0;
        if let Some(it) = w.set.items.get_mut(sel) {
            let mut buf = [0u8; 512];
            let n = name_field.get_text(&mut buf) as usize;
            it.name = String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or("").trim());
            it.body = if editor.char_count() == 0 { String::new() } else { editor.html_embedded() };
        }
        if make_default {
            w.set.default = Some(sel);
        } else if w.set.default == Some(sel) {
            w.set.default = None;
        }
    };
    let refill = move |w: &mut Work| {
        w.busy = true;
        let names: Vec<String> = w
            .set
            .items
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let n = if s.name.trim().is_empty() { "-" } else { s.name.as_str() };
                let mark = if w.set.default == Some(i) { " *" } else { "" };
                format!("{}{}", n.replace('|', "/"), mark)
            })
            .collect();
        list.set_items(&names.join("|"));
        list.set_selected_index(w.sel as u32);
        w.busy = false;
    };
    let load = move |w: &mut Work| {
        w.busy = true;
        let sel = w.sel;
        let is_default = w.set.default == Some(sel);
        if let Some(it) = w.set.items.get(sel) {
            name_field.set_text(&it.name);
            if is_html_text(&it.body) {
                editor.set_html(&it.body);
            } else {
                editor.set_plain_text(&it.body);
            }
        }
        default_cb.set_state(is_default as u32);
        w.busy = false;
    };
    {
        let mut w = work.borrow_mut();
        refill(&mut w);
        load(&mut w);
    }

    {
        let work = work.clone();
        list.on_selection_changed(move |e| {
            let mut w = work.borrow_mut();
            if w.busy || e.index as usize >= w.set.items.len() || e.index as usize == w.sel {
                return;
            }
            commit(&mut w);
            w.sel = e.index as usize;
            refill(&mut w);
            load(&mut w);
        });
    }
    {
        let work = work.clone();
        btn_new.on_click(move |_| {
            let mut w = work.borrow_mut();
            commit(&mut w);
            let name = format!("{} {}", t("Signature"), w.set.items.len() + 1);
            w.set.items.push(Sig {
                name,
                body: String::new(),
            });
            w.sel = w.set.items.len() - 1;
            refill(&mut w);
            load(&mut w);
            name_field.focus();
        });
    }
    {
        let work = work.clone();
        btn_del.on_click(move |_| {
            let mut w = work.borrow_mut();
            if w.set.items.is_empty() {
                return;
            }
            let sel = w.sel;
            w.set.items.remove(sel);
            w.set.default = match w.set.default {
                Some(d) if d == sel => None,
                Some(d) if d > sel => Some(d - 1),
                other => other,
            };
            if w.set.items.is_empty() {
                w.set.items.push(Sig {
                    name: String::from(t("Signature")),
                    body: String::new(),
                });
            }
            w.sel = sel.min(w.set.items.len() - 1);
            refill(&mut w);
            load(&mut w);
        });
    }

    let timer = {
        let bar = bar.clone();
        anyui::set_timer(250, move || bar.refresh())
    };
    let w_cancel = win.clone();
    cancel.on_click(move |_| w_cancel.destroy());
    let w_save = win.clone();
    let mut on_saved = on_saved;
    {
        let work = work.clone();
        save.on_click(move |_| {
            let mut w = work.borrow_mut();
            commit(&mut w);
            // Drop untouched blank signatures (keep named ones).
            let mut set = w.set.clone();
            let keep: Vec<bool> = set
                .items
                .iter()
                .map(|s| !(SigSet::is_blank(&s.body) && s.name.trim().is_empty()))
                .collect();
            let mut idx = 0usize;
            let old_default = set.default;
            let mut new_default = None;
            let mut items = Vec::new();
            for (i, it) in set.items.drain(..).enumerate() {
                if keep[i] {
                    if old_default == Some(i) {
                        new_default = Some(idx);
                    }
                    items.push(it);
                    idx += 1;
                }
            }
            set.items = items;
            set.default = new_default;
            let a = app();
            if let Some(acc) = a.config.accounts.iter_mut().find(|a| a.id == account.id) {
                acc.signature = set.serialize();
                a.config.save();
            }
            drop(w);
            on_saved();
            w_save.destroy();
        });
    }
    win.on_close(move |_| anyui::kill_timer(timer));
    name_field.focus();
}

// ── Window ───────────────────────────────────────────────────────────

pub(crate) fn open(mode: ComposeMode, prefill: Option<link::Mailto>, src: Option<&FullMessage>) {
    let a = app();
    if a.config.accounts.is_empty() {
        anyui::MessageBox::show(
            anyui::MessageBoxType::Warning,
            t("No email account configured.\nPlease add an account first."),
            Some("OK"),
        );
        return;
    }
    let src = src.or_else(|| a.current_full_msg.as_ref().filter(|m| m.summary.inbox_account.is_some()));
    let source = src.filter(|_| mode != ComposeMode::New);
    let current = a.current_account.min(a.config.accounts.len() - 1);
    let ids = a.config.accounts.iter().map(|acc| acc.id.as_str());
    let Some(account_idx) = crate::mail::unified::sender(source, current, ids) else { return };
    let account = a.config.accounts[account_idx].clone();
    // Every account with its aliases is a possible sender.
    let mut from_entries: Vec<(String, String, String)> = Vec::new();
    for acc in &a.config.accounts {
        for (name, addr) in acc.sender_identities() {
            from_entries.push((acc.id.clone(), name, addr));
        }
    }
    let mut from_sel = from_entries
        .iter()
        .position(|e| e.0 == account.id)
        .unwrap_or(0);

    // Initial content depending on the mode.
    let mut to_str = String::new();
    let mut cc_str = String::new();
    let mut bcc_str = String::new();
    let mut subject = String::new();
    let mut body_plain = String::new();
    let mut body_html = String::new();
    let mut in_reply_to = String::new();
    let mut references = String::new();
    let mut attachments: Vec<Attachment> = Vec::new();
    let mut draft_uid: Option<u32> = None;
    // Inline images of a draft: (content id, file bytes).
    let mut inline_res: Vec<(String, Vec<u8>)> = Vec::new();
    let mut reply_below = false;

    match mode {
        ComposeMode::New => {
            let m = prefill.unwrap_or_default();
            to_str = m.to;
            cc_str = m.cc;
            subject = m.subject;
            body_plain = m.body;
        }
        ComposeMode::Reply | ComposeMode::ReplyAll => {
            let full = match src {
                Some(f) => f,
                None => return,
            };
            let mut source = FullMessage::new();
            source.summary = full.summary.clone();
            source.cc = full.cc.clone();
            source.reply_to = full.reply_to.clone();
            source.text_body = if full.text_body.trim().is_empty() && !full.html_body.is_empty() {
                html_to_plain(&full.html_body)
            } else {
                full.text_body.clone()
            };
            let (to, cc, subj, body, irt, refs) =
                mime_compose::prepare_reply(&source, mode == ComposeMode::ReplyAll);
            // Answer from the alias the mail was sent to, if there is one.
            for rcpt in full.summary.to.iter().chain(full.cc.iter()) {
                let r = rcpt.address.to_ascii_lowercase();
                if let Some(p) = from_entries
                    .iter()
                    .position(|e| e.0 == account.id && e.2.to_ascii_lowercase() == r)
                {
                    from_sel = p;
                    break;
                }
            }
            // Do not reply to ourselves.
            let own: Vec<String> = account
                .sender_identities()
                .into_iter()
                .map(|(_, e)| e.to_ascii_lowercase())
                .collect();
            let others = |l: Vec<EmailAddress>| -> Vec<EmailAddress> {
                l.into_iter().filter(|x| !own.contains(&x.address.to_ascii_lowercase())).collect()
            };
            to_str = join_addresses(&to);
            cc_str = join_addresses(&others(cc));
            subject = subj;
            body_plain = body;
            if account.reply_below {
                // Start below the quote: quote first, then room to write.
                body_plain = format!("{}\r\n\r\n", body_plain.trim_start());
                reply_below = true;
            }
            in_reply_to = irt;
            references = refs;
        }
        ComposeMode::Forward => {
            let full = match src {
                Some(f) => f,
                None => return,
            };
            let mut source = FullMessage::new();
            source.summary = full.summary.clone();
            source.text_body = if full.text_body.trim().is_empty() && !full.html_body.is_empty() {
                html_to_plain(&full.html_body)
            } else {
                full.text_body.clone()
            };
            let (subj, body) = mime_compose::prepare_forward(&source);
            subject = subj;
            body_plain = body;
            attachments = full
                .attachments
                .iter()
                .filter(|x| x.content_id.is_empty() && !x.data.is_empty())
                .cloned()
                .collect();
        }
        ComposeMode::Draft | ComposeMode::EditAsNew => {
            // Edit as New works on the message of a tab/window when given,
            // otherwise on the selected one.
            let full = match if mode == ComposeMode::EditAsNew { src.or(a.current_full_msg.as_ref()) } else { a.current_full_msg.as_ref() } {
                Some(f) => f,
                None => return,
            };
            to_str = join_addresses(&full.summary.to);
            cc_str = join_addresses(&full.cc);
            bcc_str = join_addresses(&full.bcc);
            subject = full.summary.subject.clone();
            if !full.html_body.is_empty() {
                body_html = full.html_body.clone();
            } else {
                body_plain = full.text_body.clone();
            }
            attachments = full
                .attachments
                .iter()
                .filter(|x| x.content_id.is_empty() && !x.data.is_empty())
                .cloned()
                .collect();
            inline_res = full
                .attachments
                .iter()
                .filter(|x| !x.content_id.is_empty() && !x.data.is_empty())
                .map(|x| {
                    (
                        String::from(x.content_id.trim_matches(|c| c == '<' || c == '>')),
                        x.data.clone(),
                    )
                })
                .collect();
            // Re-saving replaces this draft instead of adding a copy.
            if mode == ComposeMode::Draft && a.current_folder == "Drafts" {
                draft_uid = Some(full.summary.uid);
            }
        }
    }

    let draft_like = matches!(mode, ComposeMode::Draft | ComposeMode::EditAsNew);
    if !draft_like && bcc_str.is_empty() {
        bcc_str = account.auto_bcc.clone();
    }

    let colors = tc();
    let win = anyui::Window::new(t("Compose Message"), -1, -1, WIN_W, WIN_H);
    win.set_color(colors.window_bg);

    // Toolbar: send, attach, draft, signature.
    let tb = ui::compose::build_toolbar(colors.toolbar_bg, colors.text, t);
    win.add(&tb.view);
    let btn_sig = tb.view.add_icon_button("");
    btn_sig.set_size(34, 34);
    btn_sig.set_system_icon("signature", IconType::Outline, colors.text, 24);
    btn_sig.set_tooltip(t("Add or remove signature"));
    let btn_sig_edit = tb.view.add_icon_button("");
    btn_sig_edit.set_size(34, 34);
    btn_sig_edit.set_system_icon("pencil", IconType::Outline, colors.text, 24);
    btn_sig_edit.set_tooltip(t("Edit signature..."));
    let btn_later = tb.view.add_icon_button("");
    btn_later.set_size(34, 34);
    btn_later.set_system_icon("clock", IconType::Outline, colors.text, 24);
    btn_later.set_tooltip(t("Send later..."));

    // Editor first (the format bar needs its handle); added to the window last.
    let editor = anyui::RichTextEditor::new();
    editor.set_dock(anyui::DOCK_FILL);
    editor.set_color(colors.editor_bg);
    editor.set_text_color(colors.text);

    let win_for_link = win.clone();
    let bar = format_bar::build(
        editor,
        WIN_W,
        t,
        move || format_bar::link_dialog(&win_for_link, editor, t),
        move || format_bar::find_dialog(editor, t),
    );
    win.add(&bar.view);

    // Header fields.
    let header = anyui::View::new();
    header.set_dock(anyui::DOCK_TOP);
    header.set_size(WIN_W, 198);
    header.set_color(colors.card_bg);
    let field_w = WIN_W - 88 - 16;
    let mk_label = |text: &str, y: i32| {
        let l = anyui::Label::new(&format!("{}:", text));
        l.set_position(12, y + 3);
        l.set_size(74, 20);
        l.set_text_color(colors.text_secondary);
        header.add(&l);
    };

    mk_label(t("From"), 6);
    let labels: Vec<String> = from_entries
        .iter()
        .map(|(_, n, e)| {
            let l = if n.is_empty() { e.clone() } else { format!("{} <{}>", n, e) };
            l.replace('|', " ")
        })
        .collect();
    let from_list = anyui::DropDown::new(&labels.join("|"));
    from_list.set_position(88, 4);
    from_list.set_size(field_w, 26);
    from_list.set_selected_index(from_sel as u32);
    header.add(&from_list);

    app().address_book.refresh();
    let suggestions = crate::build_contact_suggestions(&app().address_book);
    let mk_addr = |label: &str, y: i32, text: &str| {
        // The caption doubles as the address book button.
        let pill = style::Pill::new(&header, 8, y + 1, 74, 24, &format!("{}...", label), style::Kind::Secondary);
        let f = anyui::AutoCompleteTextField::new();
        f.set_position(88, y);
        f.set_size(field_w, 26);
        f.set_text(text);
        f.set_placeholder(t("recipient@example.com"));
        f.set_suggestions(&suggestions);
        header.add(&f);
        (f, pill)
    };
    let (to, to_pick) = mk_addr(t("To"), 34, &to_str);
    let (cc, cc_pick) = mk_addr(t("Cc"), 62, &cc_str);
    let (bcc, bcc_pick) = mk_addr(t("Bcc"), 90, &bcc_str);
    mk_label(t("Subject"), 118);
    let subject_field = anyui::TextField::new();
    subject_field.set_position(88, 118);
    subject_field.set_size(field_w, 26);
    subject_field.set_text(&subject);
    header.add(&subject_field);

    let prio_label = anyui::Label::new(&format!("{}:", t("Priority")));
    prio_label.set_position(12, 150);
    prio_label.set_size(74, 20);
    prio_label.set_text_color(colors.text_secondary);
    header.add(&prio_label);
    let priority = anyui::DropDown::new(&format!("{}|{}|{}", t("Normal"), t("High"), t("Low")));
    priority.set_position(88, 146);
    priority.set_size(110, 24);
    header.add(&priority);
    let receipt = anyui::Checkbox::new(t("Return receipt"));
    receipt.set_position(214, 148);
    receipt.set_size(176, 20);
    header.add(&receipt);
    let plain_only = anyui::Checkbox::new(t("Plain text only"));
    plain_only.set_position(400, 148);
    plain_only.set_size(140, 20);
    header.add(&plain_only);
    let sig_label = anyui::Label::new(&format!("{}:", t("Signature")));
    sig_label.set_position(546, 150);
    sig_label.set_size(70, 20);
    sig_label.set_text_color(colors.text_secondary);
    header.add(&sig_label);
    let sig_list = anyui::DropDown::new(&SigSet::parse(&account.signature, t("Signature")).dropdown_items(t("(none)")));
    sig_list.set_position(618, 146);
    sig_list.set_size(WIN_W - 618 - 16, 24);
    header.add(&sig_list);
    let sec_label = anyui::Label::new(&format!("{}:", t("Security")));
    sec_label.set_position(12, 178);
    sec_label.set_size(74, 20);
    sec_label.set_text_color(colors.text_secondary);
    header.add(&sec_label);
    let security = anyui::DropDown::new(&format!(
        "{}|{}|{}|{}|{}|{}|{}",
        t("No protection"),
        t("S/MIME: sign"),
        t("S/MIME: encrypt"),
        t("S/MIME: sign and encrypt"),
        t("OpenPGP: sign"),
        t("OpenPGP: encrypt"),
        t("OpenPGP: sign and encrypt")
    ));
    security.set_position(88, 174);
    security.set_size(230, 24);
    header.add(&security);
    win.add(&header);

    // Attachment panel (bottom, shown only with attachments).
    let attach_panel = anyui::View::new();
    attach_panel.set_dock(anyui::DOCK_BOTTOM);
    attach_panel.set_size(WIN_W, 96);
    attach_panel.set_color(colors.card_bg);
    let attach_title = anyui::Label::new("");
    attach_title.set_position(12, 4);
    attach_title.set_size(500, 18);
    attach_title.set_text_color(colors.text_secondary);
    attach_panel.add(&attach_title);
    let attach_list = anyui::ListBox::new("");
    attach_list.set_position(12, 26);
    attach_list.set_size(WIN_W - 150, 64);
    attach_panel.add(&attach_list);
    let remove_btn = style::Pill::new(&attach_panel, (WIN_W - 126) as i32, 26, 110, 30, t("Remove"), style::Kind::Secondary);
    win.add(&attach_panel);

    win.add(&editor);

    // Content.
    for (cid, data) in &inline_res {
        editor.add_resource(cid, data);
    }
    if !body_html.is_empty() {
        editor.set_html(&body_html);
    } else {
        editor.set_plain_text(&body_plain);
    }
    let sig_set = SigSet::parse(&account.signature, t("Signature"));
    let sig_choice = if draft_like {
        // A draft keeps the signature text it was saved with.
        if editor.has_signature() { sig_set.default_choice().max(1).min(sig_set.items.len()) } else { 0 }
    } else {
        sig_set.default_choice()
    };
    sig_list.set_selected_index(sig_choice as u32);

    let ui = Ui {
        win,
        to,
        cc,
        bcc,
        subject: subject_field,
        editor,
        from_list,
        priority,
        sig_list,
        receipt,
        plain_only,
        security,
        attach_list,
        attach_panel,
        attach_title,
    };
    if !draft_like {
        apply_signature(&ui, &account, sig_choice);
    }
    if reply_below {
        editor.caret_to_end();
    } else {
        editor.caret_to_start();
    }

    let (from_name, from_email) = from_entries
        .get(from_sel)
        .map(|e| (e.1.clone(), e.2.clone()))
        .unwrap_or_else(|| (account.display_name.clone(), account.email.clone()));
    let state: Shared = Rc::new(RefCell::new(State {
        account_id: account.id.clone(),
        from_name,
        from_email,
        from_entries,
        attachments,
        in_reply_to,
        references,
        draft_uid,
        dirty: false,
        done: false,
        sig_choice,
    }));
    refresh_attachments(&ui, &state.borrow());

    // Files can be dropped anywhere in the compose window.  The files
    // payload is NUL-separated and may contain more than one path.
    win.set_drop_target(true);
    win.set_drop_formats(
        anyui::dnd_format_mask(anyui::DND_FORMAT_FILES)
            | anyui::dnd_format_mask(anyui::DND_FORMAT_URI_LIST),
    );
    win.on_drag_enter(|_| {
        anyui::drag_accept(anyui::DND_EFFECT_COPY);
    });
    {
        let state = state.clone();
        win.on_drop(move |_| {
            let (bytes, format) = anyui::drag_get_payload();
            let paths: Vec<String> = if format == anyui::DND_FORMAT_FILES {
                bytes
                    .split(|b| *b == 0)
                    .filter(|p| !p.is_empty())
                    .map(|p| String::from_utf8_lossy(p).into_owned())
                    .collect()
            } else if format == anyui::DND_FORMAT_URI_LIST {
                String::from_utf8_lossy(&bytes)
                    .lines()
                    .filter(|line| !line.starts_with('#'))
                    .filter_map(|line| line.trim().strip_prefix("file://"))
                    .map(String::from)
                    .collect()
            } else {
                Vec::new()
            };
            for path in paths {
                add_attachment_path(&ui, &state, &path);
            }
        });
    }

    // ── Callbacks ────────────────────────────────────────────────────
    for (pill, field, title) in [
        (to_pick, to, t("To")),
        (cc_pick, cc, t("Cc")),
        (bcc_pick, bcc, t("Bcc")),
    ] {
        let owner = ui.win.clone();
        pill.on_click(move |_| address_book_dialog(&owner, field, title));
    }
    {
        let state = state.clone();
        tb.send.on_click(move |_| send(&ui, &state));
    }
    {
        let state = state.clone();
        btn_later.on_click(move |_| schedule_dialog(&ui, &state));
    }
    {
        let state = state.clone();
        tb.attach.on_click(move |_| add_attachment(&ui, &state));
    }
    {
        let state = state.clone();
        tb.save_draft.on_click(move |_| save_draft(&ui, &state, false));
    }
    {
        // Toolbar button: switch the signature off, or on again (default one).
        let state = state.clone();
        btn_sig.on_click(move |_| {
            let (idx, choice) = {
                let st = state.borrow();
                (st.account_idx(), st.sig_choice)
            };
            let a = app();
            let Some(acc) = a.config.accounts.get(idx) else { return };
            let set = SigSet::parse(&acc.signature, t("Signature"));
            let new_choice = if choice != 0 {
                0
            } else if set.items.is_empty() {
                // Nothing to insert yet: open the manager.
                let state2 = state.clone();
                signature_dialog(&ui.win, idx, move || {
                    after_signatures_changed(&ui, &state2, true);
                });
                return;
            } else {
                set.default_choice().max(1)
            };
            {
                let mut st = state.borrow_mut();
                st.sig_choice = new_choice;
                st.dirty = true;
            }
            ui.sig_list.set_selected_index(new_choice as u32);
            apply_signature(&ui, acc, new_choice);
        });
    }
    {
        let state = state.clone();
        btn_sig_edit.on_click(move |_| {
            let idx = state.borrow().account_idx();
            let state = state.clone();
            signature_dialog(&ui.win, idx, move || after_signatures_changed(&ui, &state, false));
        });
    }
    {
        let state = state.clone();
        sig_list.on_selection_changed(move |e| {
            let (idx, changed) = {
                let mut st = state.borrow_mut();
                let changed = st.sig_choice != e.index as usize;
                st.sig_choice = e.index as usize;
                if changed {
                    st.dirty = true;
                }
                (st.account_idx(), changed)
            };
            if changed {
                if let Some(acc) = app().config.accounts.get(idx) {
                    apply_signature(&ui, acc, e.index as usize);
                }
            }
        });
    }
    {
        let state = state.clone();
        remove_btn.on_click(move |_| {
            let sel = ui.attach_list.selected_index() as usize;
            let mut st = state.borrow_mut();
            if sel < st.attachments.len() {
                st.attachments.remove(sel);
                st.dirty = true;
                refresh_attachments(&ui, &st);
            }
        });
    }
    {
        // Switching the sender swaps the signature.
        let state = state.clone();
        from_list.on_selection_changed(move |e| {
            let a = app();
            let (new_idx, same_account, had_sig) = {
                let mut st = state.borrow_mut();
                let Some((acct, name, email)) = st.from_entries.get(e.index as usize).cloned() else {
                    return;
                };
                let same = st.account_id == acct;
                st.account_id = acct;
                let acct = st.account_idx();
                st.from_name = name;
                st.from_email = email;
                st.dirty = true;
                (acct, same, st.sig_choice != 0)
            };
            if new_idx >= a.config.accounts.len() {
                return;
            }
            // Another alias of the same account keeps the signature as is.
            if !same_account {
                let acc = &a.config.accounts[new_idx];
                let set = SigSet::parse(&acc.signature, t("Signature"));
                let choice = if had_sig { set.default_choice().max(1).min(set.items.len()) } else { 0 };
                state.borrow_mut().sig_choice = choice;
                refresh_signature_list(&ui, acc, choice);
                apply_signature(&ui, acc, choice);
            }
        });
    }
    {
        let state = state.clone();
        editor.on_text_changed(move |_| state.borrow_mut().dirty = true);
    }
    {
        let state = state.clone();
        win.on_key_down(move |e| {
            let c = e.char_code;
            if e.ctrl() && (c == b's' as u32 || c == b'S' as u32) {
                save_draft(&ui, &state, false);
            } else if e.ctrl() && e.keycode == anyui::KEY_ENTER {
                send(&ui, &state);
            } else if e.ctrl() && (c == b'k' as u32 || c == b'K' as u32) {
                format_bar::link_dialog(&ui.win, ui.editor, t);
            } else if e.ctrl() && (c == b'f' as u32 || c == b'F' as u32 || c == b'h' as u32 || c == b'H' as u32) {
                format_bar::find_dialog(ui.editor, t);
            }
        });
    }

    // Formatting state follows the caret; auto-save keeps the draft fresh.
    let ui_timer = {
        let bar = bar.clone();
        anyui::set_timer(250, move || bar.refresh())
    };
    let autosave_timer = {
        let state = state.clone();
        anyui::set_timer(AUTOSAVE_MS, move || {
            let dirty = state.borrow().dirty;
            if dirty && !is_empty_compose(&ui, &state) {
                save_draft(&ui, &state, true);
            }
        })
    };
    {
        let state = state.clone();
        win.on_resize(move |_| {
            let (w, _) = ui.win.get_size();
            let fw = w.saturating_sub(76 + 16).max(200);
            ui.from_list.set_size(fw, 26);
            ui.to.set_size(fw, 26);
            ui.cc.set_size(fw, 26);
            ui.bcc.set_size(fw, 26);
            ui.subject.set_size(fw, 26);
            ui.attach_list.set_size(w.saturating_sub(150).max(100), 64);
            ui.sig_list.set_size(w.saturating_sub(618 + 16).max(100), 24);
            let _ = &state;
        });
    }
    {
        let state = state.clone();
        win.on_close(move |_| {
            anyui::kill_timer(ui_timer);
            anyui::kill_timer(autosave_timer);
            let (dirty, done) = {
                let st = state.borrow();
                (st.dirty, st.done)
            };
            // Keep unsent work as a draft instead of losing it.
            if dirty && !done && !is_empty_compose(&ui, &state) {
                save_draft(&ui, &state, true);
            }
        });
    }

    if field_text(&ui.to).trim().is_empty() {
        ui.to.focus();
    } else {
        ui.editor.focus();
    }
}
