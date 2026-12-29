// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Compose window: rich text editor (fonts, bold/italic/underline, colors,
//! lists, quotes, alignment, links), To/Cc/Bcc with address completion,
//! attachments, per-account signature, priority, return receipt, drafts
//! with auto-save, and sending via SMTP as `multipart/alternative`.

mod attachments;
mod header;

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
    /// Account and UID of the last local draft.
    draft: Option<mime_compose::DraftId>,
    /// Content changed since the last save.
    dirty: bool,
    /// Formatting and draft timers owned by this window.
    timers: Option<[u32; 2]>,
    /// Selected signature: 0 = none, n = n-th signature of the account.
    sig_choice: usize,
    receipt: bool,
    plain_only: bool,
}

impl State {
    fn current_draft(&self, base: &str, account: &str) -> Option<(Vec<MessageSummary>, usize)> {
        let draft = self.draft.as_ref()?;
        let uid = draft.uid_for(account)?;
        let rows = maildir::load_index(&maildir::index_path(base, account, "Drafts"));
        let raw = maildir::load_message(&maildir::message_path(base, account, "Drafts", uid));
        let pos = draft.position(account, &rows, raw.as_deref())?;
        Some((rows, pos))
    }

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
    /// 0 none, 1-3 S/MIME (sign, encrypt, both), 4-6 OpenPGP.
    security: anyui::DropDown,
    attach_panel: anyui::ScrollView,
}

type Shared = Rc<RefCell<State>>;

/// Direct destruction bypasses the window close callback. Stop both
/// periodic callbacks before removing any of the controls they use.
fn close_compose(ui: &Ui, state: &Shared) {
    let Some(timers) = state.borrow_mut().timers.take() else { return };
    for timer in timers {
        anyui::kill_timer(timer);
    }
    ui.win.destroy();
}

fn field_text(c: &anyui::Control) -> String {
    let mut buf = [0u8; 8192];
    let n = c.get_text(&mut buf) as usize;
    String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""))
}

fn address_list(c: &anyui::Control) -> Vec<EmailAddress> {
    rfc2822::parse_address_field(&field_text(c))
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
        inline_resource: false,
    });
    st.dirty = true;
    drop(st);
    attachments::refresh(*ui, state);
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
    let html = if st.plain_only {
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
                    inline_resource: true,
                }
            })
            .collect()
    };
    let extra = mime_compose::Extras {
        bcc: if for_draft { &bcc } else { &[] },
        reply_to: &reply_to,
        priority,
        return_receipt: st.receipt,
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
        && field_text(&ui.bcc).trim().is_empty()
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
fn save_draft(ui: &Ui, state: &Shared, silent: bool) -> bool {
    let built = match build(ui, state, true) {
        Some(b) => b,
        None => return false,
    };
    let account_idx = state.borrow().account_idx();
    let a = app();
    let account = match a.config.accounts.get(account_idx) {
        Some(acc) => acc.clone(),
        None => return false,
    };
    let base = a.base_dir.clone();
    let current = state.borrow().current_draft(&base, &account.id);
    let summary = crate::mail::mime::draft_summary(&built.data, 0, crate::now_string());
    let uid = if let Some((mut drafts, pos)) = current {
        let uid = drafts[pos].uid;
        let path = maildir::message_path(&base, &account.id, "Drafts", uid);
        maildir::save_message(&path, &built.data);
        if maildir::load_message(&path).as_deref() != Some(built.data.as_slice()) {
            return false;
        }
        drafts[pos] = MessageSummary { uid, ..summary };
        maildir::save_index(&maildir::index_path(&base, &account.id, "Drafts"), &drafts);
        uid
    } else {
        // Another window may already have saved a newer version.
        let assigned = account.is_exchange().then(|| crate::protocol::exchange::alloc_local_uid(&base, &account.id));
        let Some(saved) = maildir::save_new_message(&base, &account.id, "Drafts", summary, &built.data, assigned) else {
            return false;
        };
        saved.uid
    };

    {
        let mut st = state.borrow_mut();
        st.draft = Some(mime_compose::DraftId::new(&account.id, uid, &built.data));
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
    true
}

fn save_or_warn(ui: &Ui, state: &Shared, silent: bool) -> bool {
    if save_draft(ui, state, silent) {
        return true;
    }
    warn(t("Could not save the draft. The message is still open."));
    false
}

fn delete_draft(state: &Shared) {
    let account_idx = state.borrow().account_idx();
    let a = app();
    let Some(account) = a.config.accounts.get(account_idx) else { return };
    let base = &a.base_dir;
    let Some((mut drafts, pos)) = state.borrow().current_draft(base, &account.id) else { return };
    let uid = drafts.remove(pos).uid;
    maildir::save_index(&maildir::index_path(base, &account.id, "Drafts"), &drafts);
    maildir::delete_message(&maildir::message_path(base, &account.id, "Drafts", uid));
    state.borrow_mut().draft = None;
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
        if save_or_warn(&ui, &state, false) {
            close_compose(&ui, &state);
        }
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
    if !state.borrow().plain_only && !ui.editor.images().is_empty() {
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
        close_compose(ui, state);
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
    close_compose(ui, state);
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

fn toggle_signature(ui: &Ui, state: &Shared) {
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
        let ui = *ui;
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
    apply_signature(ui, acc, new_choice);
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
    let src = src.or(a.current_full_msg.as_ref());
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
    let mut draft: Option<mime_compose::DraftId> = None;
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
            attachments = mime_compose::file_attachments(full);
        }
        ComposeMode::Draft | ComposeMode::EditAsNew => {
            // Edit as New works on the message of a tab/window when given,
            // otherwise on the selected one.
            let full = match if mode == ComposeMode::EditAsNew { src.or(a.current_full_msg.as_ref()) } else { a.current_full_msg.as_ref() } {
                Some(f) => f,
                None => return,
            };
            let (sender, irt, refs) =
                mime_compose::draft_headers(mode, full, &account.id, &from_entries);
            from_sel = sender.unwrap_or(from_sel);
            in_reply_to = irt;
            references = refs;
            to_str = join_addresses(&full.summary.to);
            cc_str = join_addresses(&full.cc);
            bcc_str = join_addresses(&full.bcc);
            subject = full.summary.subject.clone();
            if !full.html_body.is_empty() {
                body_html = full.html_body.clone();
            } else {
                body_plain = full.text_body.clone();
            }
            attachments = mime_compose::file_attachments(full);
            inline_res = full
                .attachments
                .iter()
                .filter(|x| x.inline_resource && !x.data.is_empty())
                .map(|x| {
                    (
                        String::from(x.content_id.trim_matches(|c| c == '<' || c == '>')),
                        x.data.clone(),
                    )
                })
                .collect();
            // Re-saving replaces this draft instead of adding a copy.
            if mode == ComposeMode::Draft && a.current_folder == "Drafts" {
                draft = Some(mime_compose::DraftId::new(&account.id, full.summary.uid, &full.raw));
            }
        }
    }

    let draft_like = matches!(mode, ComposeMode::Draft | ComposeMode::EditAsNew);
    if !draft_like && bcc_str.is_empty() {
        bcc_str = account.auto_bcc.clone();
    }

    let colors = tc();
    let title = if subject.trim().is_empty() { t("Write Mail") } else { subject.trim() };
    let win = anyui::Window::new(title, -1, -1, WIN_W, WIN_H);
    win.set_color(colors.editor_bg);

    // Keep the formatting bar out of the writing area until requested.
    let tb = ui::compose::build_toolbar(colors.toolbar_bg, colors.text, t);
    win.add(&tb.view);
    // Editor first (the format bar needs its handle); added to the window last.
    let editor = anyui::RichTextEditor::new();
    editor.set_dock(anyui::DOCK_FILL);
    editor.set_color(0);
    editor.set_margin(18, 12, 18, 12);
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

    let labels: Vec<String> = from_entries
        .iter()
        .map(|(_, n, e)| {
            let l = if n.is_empty() { e.clone() } else { format!("{} <{}>", n, e) };
            l.replace('|', " ")
        })
        .collect();
    let from_list = anyui::DropDown::new(&labels.join("|"));
    from_list.set_selected_index(from_sel as u32);
    app().address_book.refresh();
    let suggestions = crate::build_contact_suggestions(&app().address_book);
    let address = |text: &str| {
        let field = anyui::AutoCompleteTextField::new();
        field.set_text(text);
        field.set_suggestions(&suggestions);
        field
    };
    let to = address(&to_str);
    let cc = address(&cc_str);
    let bcc = address(&bcc_str);
    let subject_field = anyui::TextField::new();
    subject_field.set_text(&subject);
    let priority = anyui::DropDown::new(&format!("{}|{}|{}", t("Normal"), t("High"), t("Low")));
    let sig_list = anyui::DropDown::new(&SigSet::parse(&account.signature, t("Signature")).dropdown_items(t("(none)")));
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
    let attach_panel = anyui::ScrollView::new();
    attach_panel.set_dock(anyui::DOCK_BOTTOM);
    attach_panel.set_size(WIN_W, 54);
    attach_panel.set_color(colors.editor_bg);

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
        security,
        attach_panel,
    };
    let header = header::Header::new(&ui, bar.view);
    win.add(&attach_panel);
    win.add(&editor);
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
        draft,
        dirty: false,
        timers: None,
        sig_choice,
        receipt: false,
        plain_only: false,
    }));
    attachments::refresh(ui, &state);
    header.bind(ui, &state, tb.format);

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
    {
        let state = state.clone();
        tb.send.on_click(move |_| send(&ui, &state));
    }
    {
        let state = state.clone();
        tb.attach.on_click(move |_| add_attachment(&ui, &state));
    }
    for field in [ui.to, ui.cc, ui.bcc] {
        let state = state.clone();
        field.on_text_changed(move |_| state.borrow_mut().dirty = true);
    }
    {
        let state = state.clone();
        ui.subject.on_text_changed(move |_| {
            let subject = field_text(&ui.subject);
            ui.win.set_title(if subject.trim().is_empty() { t("Write Mail") } else { subject.trim() });
            state.borrow_mut().dirty = true;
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
    state.borrow_mut().timers = Some([ui_timer, autosave_timer]);
    // The default close removes the fields before the callback runs.
    win.on_close_request(move |_| {
        let dirty = state.borrow().dirty;
        if dirty && !is_empty_compose(&ui, &state) && !save_or_warn(&ui, &state, true) {
            return;
        }
        close_compose(&ui, &state);
    });

    if field_text(&ui.to).trim().is_empty() {
        ui.to.focus();
    } else {
        ui.editor.focus();
    }
}
