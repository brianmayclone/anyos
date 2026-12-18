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
use crate::storage::account::Account;
use crate::storage::maildir;
use crate::ui::{self, format_bar, style};
use crate::{app, applog, link, oauth, set_status, tc};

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
    account_idx: usize,
    attachments: Vec<Attachment>,
    in_reply_to: String,
    references: String,
    /// UID of this message in the local Drafts folder (once saved).
    draft_uid: Option<u32>,
    /// Content changed since the last save.
    dirty: bool,
    /// Window is closing after a successful send; skip the draft save.
    done: bool,
    sig_enabled: bool,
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
    receipt: anyui::Checkbox,
    plain_only: anyui::Checkbox,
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

/// Apply the account's signature (or none) to the editor.
fn apply_signature(ui: &Ui, account: &Account, enabled: bool) {
    if enabled && !account.signature.trim().is_empty() {
        ui.editor
            .set_signature(&account.signature, is_html_text(&account.signature));
    } else {
        ui.editor.set_signature("", false);
    }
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
        items.push_str(&rfc2822::format_size(a.data.len() as u64));
        items.push(')');
        total += a.data.len();
    }
    ui.attach_list.set_items(&items);
    ui.attach_title.set_text(&format!(
        "{}: {}  ({})",
        t("Attachments"),
        st.attachments.len(),
        rfc2822::format_size(total as u64)
    ));
    ui.attach_panel.set_visible(!st.attachments.is_empty());
}

fn add_attachment(ui: &Ui, state: &Shared) {
    let path = match anyui::FileDialog::open_file() {
        Some(p) => p,
        None => return,
    };
    let data = match anyos_std::fs::read_to_vec(&path) {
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
    let account = a.config.accounts.get(st.account_idx)?.clone();
    let from = EmailAddress::with_name(&account.display_name, &account.email);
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
    let extra = mime_compose::Extras {
        bcc: if for_draft { &bcc } else { &[] },
        priority,
        return_receipt: ui.receipt.get_state() != 0,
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
        (st.account_idx, st.draft_uid)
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
        }
        set_status(t("Draft saved"));
    }
    reload_if_showing(account_idx, "Drafts");
}

fn delete_draft(state: &Shared) {
    let (account_idx, uid) = {
        let st = state.borrow();
        (st.account_idx, st.draft_uid)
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

fn send(ui: &Ui, state: &Shared) {
    let (account_idx, total_attach) = {
        let st = state.borrow();
        (
            st.account_idx,
            st.attachments.iter().map(|a| a.data.len()).sum::<usize>(),
        )
    };
    let a = app();
    let account = match a.config.accounts.get(account_idx) {
        Some(acc) => acc.clone(),
        None => return,
    };
    if account.is_local() {
        set_status(t("Local storage accounts cannot send mail."));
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
        let ok = matches!(at, Some(i) if i > 0 && addr.address[i + 1..].contains('.'));
        if !ok {
            warn(&format!("{}: {}", t("Invalid recipient address"), addr.address));
            return;
        }
    }
    if total_attach > MAX_ATTACH_BYTES {
        warn(t("The attachments exceed the 25 MB limit."));
        return;
    }
    let built = match build(ui, state, false) {
        Some(b) => b,
        None => return,
    };

    set_status(&format!("Sending via {}:{}...", account.smtp_host, account.smtp_port));
    let recipients: Vec<&str> = built
        .to
        .iter()
        .chain(built.cc.iter())
        .chain(bcc.iter())
        .map(|a| a.address.as_str())
        .collect();
    if !deliver(&account, &recipients, &built.data) {
        return;
    }
    applog::info(
        &account.email,
        &format!("Message sent to {} recipient(s) via {}", recipients.len(), account.smtp_host),
    );

    // Copy to the Sent folder.
    let base = a.base_dir.clone();
    let sent_idx_path = maildir::index_path(&base, &account.id, "Sent");
    let mut sent_msgs = maildir::load_index(&sent_idx_path);
    let next_uid = sent_msgs.iter().map(|m| m.uid).max().unwrap_or(0) + 1;
    let mut summary = MessageSummary::new();
    summary.uid = next_uid;
    summary.from = built.from.clone();
    summary.to = built.to.clone();
    summary.subject = built.subject.clone();
    summary.date = crate::now_string();
    summary.size = built.data.len() as u64;
    summary.flags = FLAG_SEEN;
    if !state.borrow().attachments.is_empty() {
        summary.flags |= FLAG_HAS_ATTACHMENT;
    }
    maildir::save_message(&maildir::message_path(&base, &account.id, "Sent", next_uid), &built.data);
    sent_msgs.push(summary);
    maildir::save_index(&sent_idx_path, &sent_msgs);

    let mut status = String::from(t("Message sent successfully"));
    if account.is_imap() {
        if let Err(err) = crate::remote_imap_append(&account, "Sent", &built.data) {
            status = format!("Sent locally, IMAP append pending: {}", err);
        }
    }

    delete_draft(state);
    state.borrow_mut().done = true;
    set_status(&status);
    reload_if_showing(account_idx, "Sent");
    ui.win.destroy();
}

/// Connect to the SMTP server and hand over the message.
fn deliver(account: &Account, recipients: &[&str], message: &[u8]) -> bool {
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

// ── Signature editor ─────────────────────────────────────────────────

/// Dialog to edit the signature of `account_idx`; calls `on_saved` after saving.
fn signature_dialog(owner: &anyui::Window, account_idx: usize, on_saved: impl FnMut() + 'static) {
    let a = app();
    let account = match a.config.accounts.get(account_idx) {
        Some(acc) => acc.clone(),
        None => return,
    };
    let colors = tc();
    let win = anyui::Window::new(
        &format!("{}: {}", t("Signature"), account.email),
        -1,
        -1,
        760,
        420,
    );
    win.set_color(colors.window_bg);
    win.set_modal(owner);

    let editor = anyui::RichTextEditor::new();
    editor.set_color(colors.editor_bg);
    editor.set_text_color(colors.text);
    editor.set_dock(anyui::DOCK_FILL);
    if is_html_text(&account.signature) {
        editor.set_html(&account.signature);
    } else {
        editor.set_plain_text(&account.signature);
    }

    let win_for_link = win.clone();
    let bar = format_bar::build(editor, 760, t, move || {
        format_bar::link_dialog(&win_for_link, editor, t);
    });
    win.add(&bar.view);

    let footer = anyui::View::new();
    footer.set_dock(anyui::DOCK_BOTTOM);
    footer.set_size(760, 48);
    footer.set_color(colors.toolbar_bg);
    win.add(&footer);
    let cancel = style::Pill::new(&footer, 560, 8, 90, 32, t("Cancel"), style::Kind::Secondary);
    let save = style::Pill::new(&footer, 660, 8, 90, 32, t("Save"), style::Kind::Primary);
    let hint = anyui::Label::new(t("Added below the message after a \"-- \" line."));
    hint.set_position(14, 14);
    hint.set_size(520, 20);
    hint.set_text_color(colors.text_secondary);
    footer.add(&hint);
    win.add(&editor);

    let timer = {
        let bar = bar.clone();
        anyui::set_timer(250, move || bar.refresh())
    };
    let w = win.clone();
    cancel.on_click(move |_| w.destroy());
    let w = win.clone();
    let mut on_saved = on_saved;
    save.on_click(move |_| {
        let a = app();
        if let Some(acc) = a.config.accounts.get_mut(account_idx) {
            acc.signature = if editor.char_count() == 0 { String::new() } else { editor.html() };
            a.config.save();
        }
        on_saved();
        w.destroy();
    });
    win.on_close(move |_| anyui::kill_timer(timer));
    editor.focus();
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
    let account_idx = a.current_account.min(a.config.accounts.len() - 1);
    let account = a.config.accounts[account_idx].clone();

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
            // Do not reply to ourselves.
            let own = account.email.to_ascii_lowercase();
            let others = |l: Vec<EmailAddress>| -> Vec<EmailAddress> {
                l.into_iter().filter(|x| x.address.to_ascii_lowercase() != own).collect()
            };
            to_str = join_addresses(&to);
            cc_str = join_addresses(&others(cc));
            subject = subj;
            body_plain = body;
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
        ComposeMode::Draft => {
            let full = match a.current_full_msg.as_ref() {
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
            // Re-saving replaces this draft instead of adding a copy.
            if a.current_folder == "Drafts" {
                draft_uid = Some(full.summary.uid);
            }
        }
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

    // Editor first (the format bar needs its handle); added to the window last.
    let editor = anyui::RichTextEditor::new();
    editor.set_dock(anyui::DOCK_FILL);
    editor.set_color(colors.editor_bg);
    editor.set_text_color(colors.text);

    let win_for_link = win.clone();
    let bar = format_bar::build(editor, WIN_W, t, move || {
        format_bar::link_dialog(&win_for_link, editor, t);
    });
    win.add(&bar.view);

    // Header fields.
    let header = anyui::View::new();
    header.set_dock(anyui::DOCK_TOP);
    header.set_size(WIN_W, 170);
    header.set_color(colors.card_bg);
    let field_w = WIN_W - 76 - 16;
    let mk_label = |text: &str, y: i32| {
        let l = anyui::Label::new(&format!("{}:", text));
        l.set_position(12, y + 3);
        l.set_size(60, 20);
        l.set_text_color(colors.text_secondary);
        header.add(&l);
    };

    mk_label(t("From"), 6);
    let accounts: Vec<String> = a.config.accounts.iter().map(|x| label_of(x).replace('|', " ")).collect();
    let from_list = anyui::DropDown::new(&accounts.join("|"));
    from_list.set_position(76, 4);
    from_list.set_size(field_w, 26);
    from_list.set_selected_index(account_idx as u32);
    header.add(&from_list);

    let suggestions = crate::build_contact_suggestions(&a.address_book);
    let mk_addr = |label: &str, y: i32, text: &str| {
        mk_label(label, y);
        let f = anyui::AutoCompleteTextField::new();
        f.set_position(76, y);
        f.set_size(field_w, 26);
        f.set_text(text);
        f.set_placeholder(t("recipient@example.com"));
        f.set_suggestions(&suggestions);
        header.add(&f);
        f
    };
    let to = mk_addr(t("To"), 34, &to_str);
    let cc = mk_addr(t("Cc"), 62, &cc_str);
    let bcc = mk_addr(t("Bcc"), 90, &bcc_str);
    mk_label(t("Subject"), 118);
    let subject_field = anyui::TextField::new();
    subject_field.set_position(76, 118);
    subject_field.set_size(field_w, 26);
    subject_field.set_text(&subject);
    header.add(&subject_field);

    let prio_label = anyui::Label::new(&format!("{}:", t("Priority")));
    prio_label.set_position(12, 150);
    prio_label.set_size(60, 20);
    prio_label.set_text_color(colors.text_secondary);
    header.add(&prio_label);
    let priority = anyui::DropDown::new(&format!("{}|{}|{}", t("Normal"), t("High"), t("Low")));
    priority.set_position(76, 146);
    priority.set_size(110, 24);
    header.add(&priority);
    let receipt = anyui::Checkbox::new(t("Return receipt"));
    receipt.set_position(204, 148);
    receipt.set_size(150, 20);
    header.add(&receipt);
    let plain_only = anyui::Checkbox::new(t("Plain text only"));
    plain_only.set_position(364, 148);
    plain_only.set_size(170, 20);
    header.add(&plain_only);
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
    if !body_html.is_empty() {
        editor.set_html(&body_html);
    } else {
        editor.set_plain_text(&body_plain);
    }
    let sig_enabled = if mode == ComposeMode::Draft {
        editor.has_signature()
    } else {
        !account.signature.trim().is_empty()
    };

    let ui = Ui {
        win,
        to,
        cc,
        bcc,
        subject: subject_field,
        editor,
        from_list,
        priority,
        receipt,
        plain_only,
        attach_list,
        attach_panel,
        attach_title,
    };
    if mode != ComposeMode::Draft {
        apply_signature(&ui, &account, sig_enabled);
    }
    editor.caret_to_start();

    let state: Shared = Rc::new(RefCell::new(State {
        account_idx,
        attachments,
        in_reply_to,
        references,
        draft_uid,
        dirty: false,
        done: false,
        sig_enabled,
    }));
    refresh_attachments(&ui, &state.borrow());

    // ── Callbacks ────────────────────────────────────────────────────
    {
        let state = state.clone();
        tb.send.on_click(move |_| send(&ui, &state));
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
        let state = state.clone();
        btn_sig.on_click(move |_| {
            let (idx, enabled) = {
                let mut st = state.borrow_mut();
                st.sig_enabled = !st.sig_enabled;
                st.dirty = true;
                (st.account_idx, st.sig_enabled)
            };
            let a = app();
            if let Some(acc) = a.config.accounts.get(idx) {
                if enabled && acc.signature.trim().is_empty() {
                    // Nothing to insert yet: open the editor.
                    signature_dialog(&ui.win, idx, move || {});
                } else {
                    apply_signature(&ui, acc, enabled);
                }
            }
        });
    }
    {
        let state = state.clone();
        btn_sig_edit.on_click(move |_| {
            let idx = state.borrow().account_idx;
            let state = state.clone();
            signature_dialog(&ui.win, idx, move || {
                let (idx, enabled) = {
                    let mut st = state.borrow_mut();
                    st.sig_enabled = true;
                    st.dirty = true;
                    (st.account_idx, true)
                };
                if let Some(acc) = app().config.accounts.get(idx) {
                    apply_signature(&ui, acc, enabled);
                }
            });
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
            let new_idx = e.index as usize;
            if new_idx >= a.config.accounts.len() {
                return;
            }
            let enabled = {
                let mut st = state.borrow_mut();
                st.account_idx = new_idx;
                st.dirty = true;
                st.sig_enabled
            };
            apply_signature(&ui, &a.config.accounts[new_idx], enabled);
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
