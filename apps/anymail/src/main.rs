// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! anyMail — native mail client for anyOS.
//!
//! Supports IMAP4rev1, POP3, and SMTP with TLS/STARTTLS.
//! Layout: Toolbar | Filter Bar | Folder Tree | Message Grid | Preview | Status Bar

#![no_std]
#![no_main]

mod account_prefs;
mod account_sync;
mod inbox_id;
mod internet;
mod invite;
mod keys_win;
mod autodiscover;
mod applog;
mod columns;
mod compose_win;
mod conversation;
mod delivery;
mod dialogs;
mod extras;
mod folder_mgmt;
mod html_view;
mod idle;
mod image_loader;
mod link;
mod oauth;
mod outbox;
mod mail;
mod layout;
mod msgview;
mod search;
mod secure;
mod protocol;
mod rules;
mod settings;
mod snooze;
mod signatures;
mod state;
mod storage;
mod sync_worker;
mod testaccount;
mod unsub;
mod vacation;
mod ui;

use alloc::rc::Rc;
use anyos_std::format;
use anyos_std::vec;
use anyos_std::String;
use anyos_std::Vec;
use core::cell::Cell;

use libanyui_client as anyui;
use libanyui_client::IconType;
use libanyui_client::Widget;

use crate::mail::message::*;
use crate::mail::rfc2822::EmailAddress;
use crate::protocol::imap::{ImapClient, ImapFolder, SpecialUse};
use crate::protocol::pop3::Pop3Client;
use crate::protocol::smtp::SmtpClient;
use crate::storage::account::*;
use crate::storage::contacts::{AddressBook, Contact};
use crate::storage::maildir;
use crate::sync_worker::SyncPhase;
use crate::ui::style;
use crate::state::{AccountProvider, AppState, CategoryFilter, FolderInfo};

anyos_std::entry!(main);

// ═══════════════════════════════════════════════════════════════════════════
// Constants
// ═══════════════════════════════════════════════════════════════════════════


anyos_std::global_app_state!(AppState);

// ═══════════════════════════════════════════════════════════════════════════
// Helpers
// ═══════════════════════════════════════════════════════════════════════════

fn home_dir() -> String {
    let mut buf = [0u8; 256];
    let len = anyos_std::env::get("HOME", &mut buf);
    if len == u32::MAX || len == 0 {
        return String::from("/tmp");
    }
    String::from(core::str::from_utf8(&buf[..len as usize]).unwrap_or("/tmp"))
}

pub(crate) fn now_string() -> String {
    let mut buf = [0u8; 8];
    anyos_std::sys::time(&mut buf);
    let year = buf[0] as u16 | ((buf[1] as u16) << 8);
    let month = buf[2];
    let day = buf[3];
    let hour = buf[4];
    let min = buf[5];
    format!("{:04}-{:02}-{:02} {:02}:{:02}", year, month, day, hour, min)
}

fn set_status(text: &str) {
    app().status_label.set_text(text);
}

fn tc() -> &'static anyui::theme::ThemeColors {
    anyui::theme::colors()
}

fn category_label(filter: CategoryFilter) -> &'static str {
    match filter {
        CategoryFilter::All => "All Mail",
        CategoryFilter::Primary => "Primary",
        CategoryFilter::Transactions => "Transactions",
        CategoryFilter::Updates => "Updates",
        CategoryFilter::Promotions => "Promotions",
    }
}

/// OAuth2 provider behind a mail provider preset, if any.
fn oauth_provider_for(provider: AccountProvider) -> Option<oauth::Provider> {
    match provider {
        AccountProvider::Gmail => Some(oauth::Provider::Google),
        AccountProvider::Outlook => Some(oauth::Provider::Microsoft),
        AccountProvider::ExchangeEws => Some(oauth::Provider::MicrosoftEws),
        AccountProvider::MicrosoftGraph => Some(oauth::Provider::MicrosoftGraph),
        _ => None,
    }
}

/// Report the outcome of a browser sign-in to the user.
fn oauth_tick() {
    match oauth::poll() {
        oauth::Poll::Done(grant) => {
            applog::info(&grant.email, "OAuth sign-in successful");
            set_status(&format!("{}: {}", anyos_std::i18n::t("Signed in"), grant.email));
            anyui::MessageBox::show(
                anyui::MessageBoxType::Info,
                anyos_std::i18n::t("Signed in. Continue and save the account."),
                Some("OK"),
            );
        }
        oauth::Poll::Failed(msg) => {
            applog::error("", &format!("OAuth sign-in failed: {}", msg));
            set_status(anyos_std::i18n::t("Sign-in failed"));
            anyui::MessageBox::show(anyui::MessageBoxType::Alert, &msg, Some("OK"));
        }
        _ => {}
    }
}

fn provider_items() -> &'static str {
    "iCloud|Google Gmail|Microsoft Outlook|Yahoo Mail|Fastmail|GMX|WEB.DE|Exchange (EWS)|Microsoft Graph|Custom"
}

fn provider_from_index(index: u32) -> AccountProvider {
    match index {
        0 => AccountProvider::ICloud,
        1 => AccountProvider::Gmail,
        2 => AccountProvider::Outlook,
        3 => AccountProvider::Yahoo,
        4 => AccountProvider::Fastmail,
        5 => AccountProvider::Gmx,
        6 => AccountProvider::WebDe,
        7 => AccountProvider::ExchangeEws,
        8 => AccountProvider::MicrosoftGraph,
        _ => AccountProvider::Custom,
    }
}

fn provider_to_index(provider: AccountProvider) -> u32 {
    match provider {
        AccountProvider::ICloud => 0,
        AccountProvider::Gmail => 1,
        AccountProvider::Outlook => 2,
        AccountProvider::Yahoo => 3,
        AccountProvider::Fastmail => 4,
        AccountProvider::Gmx => 5,
        AccountProvider::WebDe => 6,
        AccountProvider::ExchangeEws => 7,
        AccountProvider::MicrosoftGraph => 8,
        AccountProvider::Custom => 9,
    }
}

fn detect_provider(email: &str) -> AccountProvider {
    let domain = email.split('@').nth(1).unwrap_or("");
    let domain_lower = to_lower(domain);
    if domain_lower == "icloud.com" || domain_lower == "me.com" || domain_lower == "mac.com" {
        AccountProvider::ICloud
    } else if domain_lower == "gmail.com" || domain_lower == "googlemail.com" {
        AccountProvider::Gmail
    } else if domain_lower == "outlook.com"
        || domain_lower == "hotmail.com"
        || domain_lower == "live.com"
        || domain_lower.ends_with(".outlook.com")
    {
        AccountProvider::Outlook
    } else if domain_lower.starts_with("yahoo.") || domain_lower == "ymail.com" {
        AccountProvider::Yahoo
    } else if domain_lower.contains("fastmail") {
        AccountProvider::Fastmail
    } else if domain_lower.ends_with("gmx.net")
        || domain_lower.ends_with("gmx.de")
        || domain_lower.ends_with("gmx.com")
        || domain_lower.ends_with("gmx.at")
    {
        AccountProvider::Gmx
    } else if domain_lower == "web.de" {
        AccountProvider::WebDe
    } else {
        AccountProvider::Custom
    }
}

fn provider_heading(provider: AccountProvider) -> (&'static str, &'static str, &'static str) {
    match provider {
        AccountProvider::ICloud => (
            "iCloud Mail",
            "Optimized defaults for Apple-hosted mailboxes.",
            "Use your full iCloud address and an app-specific password if two-factor authentication is enabled.",
        ),
        AccountProvider::Gmail => (
            "Google Gmail",
            "Fast setup for Gmail and Google Workspace inboxes.",
            "Gmail often requires an app password when standard password login is enabled for mail apps.",
        ),
        AccountProvider::Outlook => (
            "Microsoft Outlook",
            "Preset for Outlook.com, Hotmail, Live and Microsoft 365.",
            "Your mailbox usually signs in with the full email address on both IMAP and SMTP.",
        ),
        AccountProvider::Yahoo => (
            "Yahoo Mail",
            "Yahoo defaults with secure incoming and outgoing servers.",
            "Yahoo commonly needs an app password for third-party mail clients.",
        ),
        AccountProvider::Fastmail => (
            "Fastmail",
            "Balanced preset for Fastmail-hosted personal and team mail.",
            "Fastmail usually works with your full email address and standard IMAP plus SMTP credentials.",
        ),
        AccountProvider::Gmx => (
            "GMX",
            "GMX defaults tuned for common German-speaking mailbox setups.",
            "Incoming and outgoing login typically use the same mailbox credentials.",
        ),
        AccountProvider::WebDe => (
            "WEB.DE",
            "WEB.DE preset with the expected secure server names.",
            "If login fails, verify whether the account allows external IMAP/SMTP clients.",
        ),
        AccountProvider::ExchangeEws => (
            "Exchange (EWS)",
            "Exchange Online and on-premise Exchange servers via Exchange Web Services.",
            "Enter your credentials and review the EWS server on the next page.",
        ),
        AccountProvider::MicrosoftGraph => (
            "Microsoft 365 (Graph)",
            "Microsoft 365 / Exchange Online mailboxes through the Microsoft Graph API.",
            "Use your work or school address, then sign in with Microsoft.",
        ),
        AccountProvider::Custom => (
            "Custom Mail Provider",
            "Enter your provider manually or start with sensible generic defaults.",
            "Ideal for self-hosted domains, company mail, or providers outside the built-in list.",
        ),
    }
}

fn protocol_to_index(protocol: IncomingProtocol) -> u32 {
    match protocol {
        IncomingProtocol::Imap | IncomingProtocol::Local => 0,
        IncomingProtocol::Pop3 => 1,
        IncomingProtocol::Ews => 2,
        IncomingProtocol::Graph => 3,
    }
}

fn protocol_from_combo(combo: &anyui::ComboBox) -> IncomingProtocol {
    match combo.selected_index().unwrap_or(0) {
        1 => IncomingProtocol::Pop3,
        2 => IncomingProtocol::Ews,
        3 => IncomingProtocol::Graph,
        _ => IncomingProtocol::Imap,
    }
}

fn security_to_index(security: Security) -> u32 {
    match security {
        Security::Tls => 0,
        Security::StartTls => 1,
        Security::None => 2,
    }
}

fn security_from_combo(combo: &anyui::ComboBox) -> Security {
    match combo.selected_index().unwrap_or(0) {
        1 => Security::StartTls,
        2 => Security::None,
        _ => Security::Tls,
    }
}

fn set_widget_text(widget: &impl Widget, text: &str) {
    anyui::Control::from_id(widget.id()).set_text(text);
}

fn get_widget_text(widget: &impl Widget) -> String {
    let ctrl = anyui::Control::from_id(widget.id());
    let mut buf = [0u8; 1024];
    let len = ctrl.get_text(&mut buf);
    String::from(core::str::from_utf8(&buf[..len as usize]).unwrap_or(""))
}

fn set_text_if_empty(widget: &impl Widget, text: &str, force: bool) {
    if force || get_widget_text(widget).is_empty() {
        set_widget_text(widget, text);
    }
}

fn maybe_set_combo(combo: &anyui::ComboBox, idx: u32, force: bool) {
    if force || combo.selected_index().is_none() {
        combo.set_selected_index(Some(idx));
    }
}

fn apply_provider_defaults_to_form(
    provider: AccountProvider,
    email: &str,
    protocol: &anyui::ComboBox,
    incoming_host: &anyui::TextField,
    incoming_port: &anyui::TextField,
    incoming_security: &anyui::ComboBox,
    smtp_host: &anyui::TextField,
    smtp_port: &anyui::TextField,
    smtp_security: &anyui::ComboBox,
    force: bool,
) {
    let mut incoming_port_text = "993";
    let mut incoming_security_mode = Security::Tls;
    let mut smtp_port_text = "587";
    let mut smtp_security_mode = Security::StartTls;
    let (in_host, out_host, proto) = match provider {
        AccountProvider::ICloud => (
            "imap.mail.me.com",
            "smtp.mail.me.com",
            IncomingProtocol::Imap,
        ),
        AccountProvider::Gmail => ("imap.gmail.com", "smtp.gmail.com", IncomingProtocol::Imap),
        AccountProvider::Outlook => (
            "outlook.office365.com",
            "smtp.office365.com",
            IncomingProtocol::Imap,
        ),
        AccountProvider::Yahoo => (
            "imap.mail.yahoo.com",
            "smtp.mail.yahoo.com",
            IncomingProtocol::Imap,
        ),
        AccountProvider::Fastmail => (
            "imap.fastmail.com",
            "smtp.fastmail.com",
            IncomingProtocol::Imap,
        ),
        AccountProvider::Gmx => ("imap.gmx.net", "mail.gmx.net", IncomingProtocol::Imap),
        AccountProvider::WebDe => ("imap.web.de", "smtp.web.de", IncomingProtocol::Imap),
        AccountProvider::ExchangeEws => (
            "outlook.office365.com",
            "",
            IncomingProtocol::Ews,
        ),
        AccountProvider::MicrosoftGraph => (
            "graph.microsoft.com",
            "",
            IncomingProtocol::Graph,
        ),
        AccountProvider::Custom => (
            "imap.example.com",
            "smtp.example.com",
            IncomingProtocol::Imap,
        ),
    };

    if provider == AccountProvider::Fastmail {
        smtp_port_text = "465";
        smtp_security_mode = Security::Tls;
    }
    if matches!(provider, AccountProvider::ExchangeEws | AccountProvider::MicrosoftGraph) {
        incoming_port_text = "443";
        incoming_security_mode = Security::Tls;
    }
    if provider == AccountProvider::Custom {
        incoming_port_text = "993";
        incoming_security_mode = Security::Tls;
        smtp_port_text = "587";
        smtp_security_mode = Security::StartTls;
    }

    set_text_if_empty(incoming_host, in_host, force);
    set_text_if_empty(incoming_port, incoming_port_text, force);
    set_text_if_empty(smtp_host, out_host, force);
    set_text_if_empty(smtp_port, smtp_port_text, force);
    maybe_set_combo(protocol, protocol_to_index(proto), force);
    maybe_set_combo(
        incoming_security,
        security_to_index(incoming_security_mode),
        force,
    );
    maybe_set_combo(smtp_security, security_to_index(smtp_security_mode), force);

    if !email.is_empty() && get_widget_text(incoming_host).contains("example.com") {
        let domain = email.split('@').nth(1).unwrap_or("");
        if !domain.is_empty() {
            if provider == AccountProvider::Custom {
                set_text_if_empty(incoming_host, &format!("imap.{}", domain), true);
                set_text_if_empty(smtp_host, &format!("smtp.{}", domain), true);
            }
        }
    }
    if !email.is_empty()
        && get_widget_text(smtp_host).contains("example.com")
        && provider == AccountProvider::Custom
    {
        let domain = email.split('@').nth(1).unwrap_or("");
        if !domain.is_empty() {
            set_text_if_empty(smtp_host, &format!("smtp.{}", domain), true);
        }
    }
}

fn provider_from_selector(listbox: &anyui::ListBox) -> AccountProvider {
    provider_from_index(listbox.selected_index())
}

fn update_provider_copy(
    provider: AccountProvider,
    title: &anyui::Label,
    subtitle: &anyui::Label,
    note: &anyui::Label,
) {
    let (heading, subheading, guidance) = provider_heading(provider);
    title.set_text(heading);
    subtitle.set_text(subheading);
    note.set_text(guidance);
}

fn update_wizard_step(
    step: u32,
    page_provider: &anyui::View,
    page_login: &anyui::View,
    page_review: &anyui::View,
    btn_back: &anyui::Button,
    btn_next: &anyui::Button,
    btn_test: &anyui::Button,
) {
    page_provider.set_visible(step == 0);
    page_login.set_visible(step == 1);
    page_review.set_visible(step == 2);
    btn_back.set_visible(step > 0);
    btn_test.set_visible(step == 2);
    match step {
        0 => btn_next.set_text("Continue"),
        1 => btn_next.set_text("Review"),
        _ => btn_next.set_text("Save Account"),
    }
}

fn message_category(summary: &MessageSummary) -> String {
    if summary.category.is_empty() {
        String::from("Primary")
    } else {
        summary.category.clone()
    }
}

fn thread_depth(msg: &MessageSummary, all: &[MessageSummary]) -> usize {
    let mut depth = 0usize;
    let mut parent_id = if !msg.in_reply_to.is_empty() {
        msg.in_reply_to.as_str()
    } else {
        ""
    };

    while !parent_id.is_empty() && depth < 6 {
        if let Some(parent) = all.iter().find(|m| m.message_id == parent_id) {
            depth += 1;
            if !parent.in_reply_to.is_empty() {
                parent_id = parent.in_reply_to.as_str();
            } else {
                break;
            }
        } else {
            break;
        }
    }
    depth
}

fn threaded_subject(msg: &MessageSummary, all: &[MessageSummary]) -> String {
    let depth = thread_depth(msg, all);
    if depth == 0 {
        return msg.subject.clone();
    }
    let mut out = String::new();
    for _ in 0..depth {
        out.push(' ');
        out.push(' ');
    }
    out.push_str("↳ ");
    out.push_str(&msg.subject);
    out
}

fn domain_of_email(email: &str) -> &str {
    email.split('@').nth(1).unwrap_or("localhost")
}

fn build_account_from_form(
    name_field: &anyui::TextField,
    email_field: &anyui::TextField,
    user_field: &anyui::TextField,
    pass_field: &anyui::TextField,
    proto_combo: &anyui::ComboBox,
    in_host: &anyui::TextField,
    in_port: &anyui::TextField,
    in_sec: &anyui::ComboBox,
    smtp_host: &anyui::TextField,
    smtp_port: &anyui::TextField,
    smtp_sec: &anyui::ComboBox,
) -> Account {
    let mut acc = Account::new();
    acc.display_name = get_widget_text(name_field);
    acc.email = get_widget_text(email_field);
    acc.id = Account::generate_id(&acc.email);
    acc.incoming_protocol = protocol_from_combo(proto_combo);
    acc.incoming_host = get_widget_text(in_host);
    acc.incoming_port = get_widget_text(in_port).parse().unwrap_or(993);
    acc.incoming_security = security_from_combo(in_sec);
    acc.incoming_user = get_widget_text(user_field);
    acc.incoming_pass = get_widget_text(pass_field);
    acc.smtp_host = get_widget_text(smtp_host);
    acc.smtp_port = get_widget_text(smtp_port).parse().unwrap_or(587);
    acc.smtp_security = security_from_combo(smtp_sec);
    acc.smtp_user = if acc.incoming_user.is_empty() {
        acc.email.clone()
    } else {
        acc.incoming_user.clone()
    };
    acc.smtp_pass = acc.incoming_pass.clone();
    oauth::attach(&mut acc, &app().config.accounts);
    acc
}

fn test_account_settings(account: &Account) -> Result<(), String> {
    if account.email.is_empty() {
        return Err(String::from("Please enter an email address."));
    }
    if account.incoming_host.is_empty() {
        return Err(String::from("Incoming server is missing."));
    }

    match account.incoming_protocol {
        IncomingProtocol::Local => return Ok(()),
        IncomingProtocol::Ews | IncomingProtocol::Graph => {
            return protocol::exchange::test(account);
        }
        IncomingProtocol::Imap => {
            let mut client = connect_imap_client(account)?;
            client.logout();
        }
        IncomingProtocol::Pop3 => {
            let mut client = Pop3Client::new();
            client
                .connect(
                    &account.incoming_host,
                    account.incoming_port,
                    account.incoming_use_tls(),
                )
                .map_err(|e| format!("{}", e))?;
            if account.incoming_security == Security::StartTls {
                client.starttls().map_err(|e| format!("{}", e))?;
            }
            let user = if account.incoming_user.is_empty() {
                &account.email
            } else {
                &account.incoming_user
            };
            if account.is_oauth() {
                return Err(String::from("OAuth sign-in is only available for IMAP accounts."));
            }
            client
                .login(user, &account.incoming_pass)
                .map_err(|e| format!("{}", e))?;
            client.quit();
        }
    }

    if !account.smtp_host.is_empty() {
        let mut smtp = SmtpClient::new();
        smtp.connect(
            &account.smtp_host,
            account.smtp_port,
            account.smtp_use_tls(),
        )
        .map_err(|e| format!("{}", e))?;
        smtp.ehlo(domain_of_email(&account.email))
            .map_err(|e| format!("{}", e))?;
        if account.smtp_use_starttls() {
            smtp.starttls().map_err(|e| format!("{}", e))?;
            smtp.ehlo(domain_of_email(&account.email))
                .map_err(|e| format!("{}", e))?;
        }
        let smtp_user = if account.smtp_user.is_empty() {
            &account.email
        } else {
            &account.smtp_user
        };
        let smtp_pass = if account.smtp_pass.is_empty() {
            &account.incoming_pass
        } else {
            &account.smtp_pass
        };
        if account.is_oauth() {
            oauth::smtp_login(&mut smtp, account, smtp_user)?;
        } else if smtp.has_capability("AUTH PLAIN") {
            smtp.auth_plain(smtp_user, smtp_pass)
                .map_err(|e| format!("{}", e))?;
        } else if smtp.has_capability("AUTH LOGIN") {
            smtp.auth_login(smtp_user, smtp_pass)
                .map_err(|e| format!("{}", e))?;
        }
        smtp.quit();
    }

    Ok(())
}

/// Download a body that is not stored locally (headers-only accounts, or
/// bodies removed by the storage limit) and keep it for next time.
fn fetch_body_on_demand(account: &Account, folder: &str, uid: u32) -> Option<Vec<u8>> {
    if !account.is_imap() {
        return None;
    }
    set_status(anyos_std::i18n::t("Downloading message..."));
    let mut client = connect_imap_client(account).ok()?;
    let ok = client.select(&account.remote_folder(folder)).is_ok();
    let body = if ok { client.fetch_body(uid).ok() } else { None };
    client.logout();
    let body = body?;
    maildir::save_message(&maildir::message_path(&app().base_dir, &account.id, folder, uid), &body);
    Some(body)
}

/// Apply the offline limits (size, age) of every IMAP account.
pub(crate) fn enforce_storage_limits() {
    let a = app();
    let today = now_string();
    for acc in &a.config.accounts {
        if !acc.is_imap() || (acc.max_local_mb == 0 && acc.keep_days == 0) {
            continue;
        }
        let cutoff = if acc.keep_days > 0 {
            maildir::date_minus_days(&today, acc.keep_days)
        } else {
            None
        };
        let rep = maildir::prune_bodies(
            &a.base_dir,
            &acc.id,
            acc.max_local_mb as u64 * 1024 * 1024,
            cutoff.as_deref(),
        );
        if rep.removed > 0 {
            applog::info(
                &acc.email,
                &format!("Storage limit: {} bodies removed ({} KB)", rep.removed, rep.freed_bytes / 1024),
            );
        }
    }
}

fn remote_imap_apply_flag(
    account: &Account,
    folder: &str,
    uid: u32,
    flag: &str,
    set: bool,
) -> Result<(), String> {
    let mut client = connect_imap_client(account)?;
    client
        .select(&account.remote_folder(folder))
        .map_err(|e| format!("{:?}", e))?;
    let action = if set { "+FLAGS" } else { "-FLAGS" };
    client
        .store_flags(uid, action, flag)
        .map_err(|e| format!("{:?}", e))?;
    client.logout();
    Ok(())
}

fn remote_imap_move(
    account: &Account,
    from_folder: &str,
    uid: u32,
    to_folder: &str,
) -> Result<(), String> {
    let mut client = connect_imap_client(account)?;
    client
        .select(&account.remote_folder(from_folder))
        .map_err(|e| format!("{:?}", e))?;
    client
        .move_message(uid, &account.remote_folder(to_folder))
        .map_err(|e| format!("{:?}", e))?;
    client.logout();
    Ok(())
}

fn remote_imap_move_many(
    account: &Account,
    from_folder: &str,
    uids: &[u32],
    to_folder: &str,
) -> Result<(), String> {
    let mut client = connect_imap_client(account)?;
    client
        .select(&account.remote_folder(from_folder))
        .map_err(|e| format!("{:?}", e))?;
    client
        .move_messages(uids, &account.remote_folder(to_folder))
        .map_err(|e| format!("{:?}", e))?;
    client.logout();
    Ok(())
}

fn remote_imap_delete_many(account: &Account, folder: &str, uids: &[u32]) -> Result<(), String> {
    let mut client = connect_imap_client(account)?;
    client
        .select(&account.remote_folder(folder))
        .map_err(|e| format!("{:?}", e))?;
    client.delete_messages(uids).map_err(|e| format!("{:?}", e))?;
    client.logout();
    Ok(())
}

fn remote_imap_flag_many(
    account: &Account,
    folder: &str,
    uids: &[u32],
    flag: &str,
    set: bool,
) -> Result<(), String> {
    let mut client = connect_imap_client(account)?;
    client
        .select(&account.remote_folder(folder))
        .map_err(|e| format!("{:?}", e))?;
    let action = if set { "+FLAGS" } else { "-FLAGS" };
    client
        .store_flags_many(uids, action, flag)
        .map_err(|e| format!("{:?}", e))?;
    client.logout();
    Ok(())
}

fn remote_imap_append(account: &Account, folder: &str, message: &[u8]) -> Result<(), String> {
    let mut client = connect_imap_client(account)?;
    client
        .append(&account.remote_folder(folder), "\\Seen", message)
        .map_err(|e| format!("{:?}", e))?;
    client.logout();
    Ok(())
}

/// Log a failed send step and show it in the status bar.
fn smtp_fail(account: &str, what: &str, why: &impl core::fmt::Display) {
    applog::error(account, &format!("{}: {}", what, why));
    set_status(&format!("{}: {}", what, why));
}

fn connect_imap_client(account: &Account) -> Result<ImapClient, String> {
    let r = connect_imap_client_inner(account);
    match &r {
        Ok(_) => applog::info(&account.email, &format!("IMAP connected to {}:{}", account.incoming_host, account.incoming_port)),
        Err(e) => applog::error(&account.email, &format!("IMAP connection to {}:{} failed: {}", account.incoming_host, account.incoming_port, e)),
    }
    r
}

fn connect_imap_client_inner(account: &Account) -> Result<ImapClient, String> {
    let mut client = ImapClient::new();
    client
        .connect(
            &account.incoming_host,
            account.incoming_port,
            account.incoming_use_tls(),
        )
        .map_err(|e| format!("{}", e))?;
    if account.incoming_security == Security::StartTls {
        client.starttls().map_err(|e| format!("{}", e))?;
    }
    if account.is_oauth() {
        let user = if account.incoming_user.is_empty() { &account.email } else { &account.incoming_user };
        oauth::imap_login(&mut client, account, user)?;
    } else {
        client
            .login(&account.incoming_user, &account.incoming_pass)
            .map_err(|e| format!("{}", e))?;
    }
    Ok(client)
}

fn category_matches(summary: &MessageSummary, filter: CategoryFilter) -> bool {
    let category = message_category(summary);
    match filter {
        CategoryFilter::All => true,
        CategoryFilter::Primary => category == "Primary",
        CategoryFilter::Transactions => category == "Transactions",
        CategoryFilter::Updates => category == "Updates",
        CategoryFilter::Promotions => category == "Promotions",
    }
}

fn category_color(category: &str) -> u32 {
    match category {
        "Primary" => tc().accent,
        "Transactions" => tc().success,
        "Updates" => tc().accent_hover,
        "Promotions" => tc().warning,
        _ => tc().text_secondary,
    }
}

fn update_category_summary() {
    let a = app();
    let unread = a.all_messages.iter().filter(|msg| !msg.is_seen()).count();
    a.category_summary.set_text(&format!("{} messages   ·   {} unread", a.all_messages.len(), unread));
}

// ═══════════════════════════════════════════════════════════════════════════
// Entry Point
// ═══════════════════════════════════════════════════════════════════════════

fn main() {
    // Optional: remote image loading degrades gracefully if libhttp is missing.
    let _ = libhttp_client::init();
    if !anyui::init() {
        return;
    }
    anyos_std::i18n::init();
    let _ = libdb_client::init();

    let home = home_dir();
    let default_base_dir = storage::maildir::normalize_path(&format!("{}/.anymail", home));
    let stored_ref = storage::schema::schema()
        .read_external_ref("state/mail_store_ref")
        .filter(|path| !path.is_empty());
    let base_dir = storage::maildir::prepare_base_dir(stored_ref.as_deref(), &default_base_dir)
        .unwrap_or_else(|| String::from("/tmp/.anymail"));
    applog::init(&base_dir);
    extras::init(&base_dir);
    secure::init(&base_dir);
    let config_path = format!("{}/accounts.json", base_dir);
    let contacts_path = format!("{}/contacts.json", base_dir);
    let _ = storage::schema::schema().write_external_ref("state/mail_store_ref", &base_dir);

    // Load configuration
    let config = MailConfig::load(&config_path);
    let mut args = [0; 256];
    let args = anyos_std::process::args(&mut args).trim();
    let requested = args.strip_prefix("--show-local ");
    let mut source = None;
    if let Some(key) = args.strip_prefix("--show-message ") {
        let Some((id, uid)) = inbox_id::parse(key) else { return };
        let Some(index) = config.accounts.iter().position(|a| a.id == id) else { return };
        let path = maildir::message_path(&base_dir, id, "INBOX", uid);
        let Some(raw) = maildir::load_message(&path) else { return };
        source = Some((index, secure::parse_message(&raw)));
    }
    let interactive = requested.is_none() && source.is_none();
    let selected_local = requested
        .and_then(|index| index.parse::<usize>().ok())
        .filter(|&i| config.accounts.get(i).is_some_and(|a| a.is_local()));
    if requested.is_some() && selected_local.is_none() {
        return;
    }
    if interactive {
        testaccount::ensure_server(&config);
    }
    let address_book = AddressBook::load(&contacts_path);
    let colors = tc();
    let mut storage_notice = if let Some(old_ref) = stored_ref {
        if old_ref != base_dir {
            format!("Mail storage path repaired: {}", base_dir)
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    for account in &config.accounts {
        if !maildir::ensure_dirs(&base_dir, &account.id) {
            storage_notice = format!("Mail storage validation failed under {}", base_dir);
        }
    }

    // ── Window ─────────────────────────────────────────────────────────
    let t = anyos_std::i18n::t;
    let title = selected_local.map(|i| format!("anyMail – {}", config.accounts[i].email));
    let (sw, sh) = anyui::screen_size();
    let win = anyui::Window::new(title.as_deref().unwrap_or("anyMail"), -1, -1,
        sw.saturating_sub(40).clamp(760, 1340), sh.saturating_sub(152).clamp(480, 880));
    win.set_color(colors.window_bg);

    // ── Toolbar (DOCK_TOP) ─────────────────────────────────────────────
    let toolbar = anyui::Toolbar::new();
    toolbar.set_dock(anyui::DOCK_TOP);
    toolbar.set_size(1100, 46);
    toolbar.set_color(colors.window_bg);
    toolbar.set_padding(12, 4, 12, 4);
    let mailbox_title = toolbar.add_label(t("Inbox"));
    mailbox_title.set_size(135, 32);
    mailbox_title.set_font(1);
    mailbox_title.set_font_size(18);
    mailbox_title.set_text_color(colors.text);

    let action = |name: &str, caption: &str, tint| {
        let button = toolbar.add_icon_button("");
        button.set_size(34, 34);
        button.set_system_icon(name, anyui::IconType::Outline, tint, 20);
        button.set_tooltip(t(caption));
        button
    };
    let gap = || toolbar.add_label("").set_size(14, 30);
    let btn_getmail = action("refresh", "Get Mail", colors.text_secondary);
    let btn_new = action("edit", "New Message", colors.accent);
    gap();
    let btn_archive = action("archive", "Archive", colors.text);
    let btn_delete = action("trash", "Delete", colors.text);
    gap();
    let btn_reply = action("arrow-back-up", "Reply", colors.text);
    let btn_reply_all = action("corner-up-left", "Reply All", colors.text);
    let btn_forward = action("mail-forward", "Forward", colors.text);
    gap();
    let more = action("dots", "More", colors.text);
    let menu = anyui::ContextMenu::new(&format!("{}|{}|{}|-|{}|{}|{}|{}",
        t("Show or hide filters"), t("Junk"), t("Contacts"),
        t("Add Account"), t("Filters"), t("Settings"), t("Internet Accounts")));
    more.set_context_menu(&menu);
    let popup = more.clone();
    more.on_click(move |_| popup.open_popup());

    let spacer = toolbar.add_label("");
    spacer.set_size(12, 30);
    let search_field = anyui::SearchField::new();
    search_field.set_placeholder(t("Search messages..."));
    search_field.set_size(198, 30);
    toolbar.add(&search_field);
    let mut last_width = 0;
    anyui::set_timer(200, move || {
        ui::msgpane::resize();
        let width = app().toolbar.get_size().0;
        if width != last_width && width > 0 {
            last_width = width;
            let title = if width >= 760 { 135 } else { 80 };
            let search = if width >= 760 { 198 } else { 125 };
            app().mailbox_title.set_size(title, 32);
            app().search_field.set_size(search, 30);
            app().search_field.set_placeholder(anyos_std::i18n::t(if width >= 760 { "Search messages..." } else { "Search" }));
            spacer.set_size(width.saturating_sub(title + search + 396).max(1), 30);
        }
    });
    win.add(&toolbar);

    // ── Filter Bar (DOCK_TOP) ──────────────────────────────────────────
    let filter_bar = anyui::View::new();
    filter_bar.set_dock(anyui::DOCK_TOP);
    filter_bar.set_size(1100, 48);
    filter_bar.set_color(colors.window_bg);
    filter_bar.set_padding(8, 6, 8, 6);


    let filter_all = anyui::Button::new(t("All Mail"));
    filter_all.set_position(8, 30);
    filter_all.set_size(86, 22);
    filter_bar.add(&filter_all);

    let filter_primary = anyui::Button::new(t("Primary"));
    filter_primary.set_position(100, 30);
    filter_primary.set_size(82, 22);
    filter_bar.add(&filter_primary);

    let filter_transactions = anyui::Button::new(t("Transactions"));
    filter_transactions.set_position(188, 30);
    filter_transactions.set_size(98, 22);
    filter_bar.add(&filter_transactions);

    let filter_updates = anyui::Button::new(t("Updates"));
    filter_updates.set_position(292, 30);
    filter_updates.set_size(78, 22);
    filter_bar.add(&filter_updates);

    let filter_promotions = anyui::Button::new(t("Promotions"));
    filter_promotions.set_position(376, 30);
    filter_promotions.set_size(94, 22);
    filter_bar.add(&filter_promotions);

    let filter_unread = anyui::Button::new(t("Unread"));
    filter_unread.set_position(640, 30);
    filter_unread.set_size(70, 22);
    filter_unread.set_visible(false);
    filter_bar.add(&filter_unread);

    let filter_starred = anyui::Button::new(t("Starred"));
    filter_starred.set_position(716, 30);
    filter_starred.set_size(76, 22);
    filter_starred.set_visible(false);
    filter_bar.add(&filter_starred);

    let filter_attach = anyui::Button::new(t("Attach"));
    filter_attach.set_position(798, 30);
    filter_attach.set_size(74, 22);
    filter_attach.set_visible(false);
    filter_bar.add(&filter_attach);

    // Category filter as a segmented control; the old buttons stay as state
    // holders but are hidden.
    for b in [&filter_all, &filter_primary, &filter_transactions, &filter_updates, &filter_promotions] {
        b.set_visible(false);
    }
    let category_seg = anyui::SegmentedControl::new(&format!(
        "{}|{}|{}|{}|{}",
        t("All Mail"),
        t("Primary"),
        t("Transactions"),
        t("Updates"),
        t("Promotions")
    ));
    category_seg.set_position(12, 9);
    category_seg.set_size(466, 30);
    filter_bar.add(&category_seg);
    category_seg.on_active_changed(|e| {
        app().category_filter = match e.index {
            1 => CategoryFilter::Primary,
            2 => CategoryFilter::Transactions,
            3 => CategoryFilter::Updates,
            4 => CategoryFilter::Promotions,
            _ => CategoryFilter::All,
        };
        apply_filters();
    });

    // Search: list search (sender, subject, preview) plus optional scan of
    // the message texts.
    let body_check = anyui::Checkbox::new(t("Message text"));
    body_check.set_position(492, 12);
    body_check.set_size(170, 24);
    filter_bar.add(&body_check);

    filter_bar.set_visible(false);
    win.add(&filter_bar);

    // ── Status Bar (DOCK_BOTTOM) ───────────────────────────────────────
    let status_bar = anyui::View::new();
    status_bar.set_dock(anyui::DOCK_BOTTOM);
    status_bar.set_size(1100, 24);
    status_bar.set_color(colors.sidebar_bg);
    status_bar.set_padding(8, 2, 8, 2);

    let category_summary = anyui::Label::new("");
    category_summary.set_dock(anyui::DOCK_RIGHT);
    category_summary.set_size(380, 18);
    category_summary.set_text_color(colors.text_secondary);
    category_summary.set_font_size(12);
    status_bar.add(&category_summary);

    let status_label = anyui::Label::new(t("Ready"));
    status_label.set_dock(anyui::DOCK_FILL);
    status_label.set_text_color(colors.text_secondary);
    status_label.set_font_size(12);
    status_bar.add(&status_label);

    win.add(&status_bar);

    // ── Main Split (DOCK_FILL) ─────────────────────────────────────────
    // Horizontal: folder tree (20%) | content (80%)
    let main_split = anyui::SplitView::new();
    main_split.set_dock(anyui::DOCK_FILL);
    main_split.set_split_ratio(20);

    // Left panel: Folder tree
    let (sidebar_panel, folder_tree, folder_ctx_menu) =
        ui::sidebar::build_panel(&colors, t, open_account_add);
    main_split.add(&sidebar_panel);
    // The folder context menu is attached to the tree (`set_context_menu`) and must
    // not be added here: a SplitView only lays out its first two children, so it
    // would take the content pane's place and leave the message list empty.
    let _ = &folder_ctx_menu;

    // Right panel: vertical split (message grid 40% | preview 60%)
    let content_split = anyui::SplitView::new();
    content_split.set_orientation(anyui::ORIENTATION_VERTICAL);
    content_split.set_split_ratio(40);

    // Message grid (top of right)
    columns::load(&base_dir);
    let msg_grid = columns::build_grid(colors.editor_bg, colors.text);
    content_split.add(&msg_grid);

    // Preview pane (bottom of right)
    let (preview_panel, preview_pane) = ui::msgpane::build();
    content_split.add(&preview_panel);

    // Right side: tab bar (only visible while message tabs are open) and the
    // mailbox page; opened messages become further pages next to it.
    let right_view = anyui::View::new();
    let tab_bar = anyui::TabBar::new("");
    tab_bar.set_dock(anyui::DOCK_TOP);
    tab_bar.set_size(800, 30);
    right_view.add(&tab_bar);
    content_split.set_dock(anyui::DOCK_FILL);
    right_view.add(&content_split);
    main_split.add(&right_view);
    msgview::init(&tab_bar, &right_view, &content_split);
    layout::init(&main_split, &sidebar_panel, &content_split, &preview_panel, layout::load(&base_dir));

    win.add(&main_split);

    // ── Context menu for message grid ──────────────────────────────────
    // Index = position in this list (separators count); see `on_context_action`.
    let ctx_items = format!(
        "{}|{}|{}|{}|-|{}|{}|{}|{}|{}|{}|{}|{}|{}|-|{}|{}|{}|{}|{}|{}",
        t("Reply"),
        t("Reply All"),
        t("Forward"),
        t("Edit as New"),
        t("Mark as Read"),
        t("Mark as Unread"),
        t("Toggle Star"),
        t("Mark as Junk"),
        t("Move to Trash"),
        t("Move to Archive"),
        t("Copy to Folder..."),
        t("Delete Permanently"),
        t("Create Filter from Message..."),
        t("Open in New Tab"),
        t("Open in New Window"),
        t("View Source"),
        t("Export Message..."),
        t("Columns..."),
        t("Snooze...")
    );
    let ctx_menu = anyui::ContextMenu::new(&ctx_items);
    msg_grid.set_context_menu(&ctx_menu);

    // ── Initialize state ───────────────────────────────────────────────
    let has_accounts = !config.accounts.is_empty();

    unsafe {
        APP = Some(AppState {
            base_dir: base_dir.clone(),
            config,
            address_book,
            win: win.clone(),
            toolbar: toolbar.clone(),
            filter_bar: filter_bar.clone(),
            search_field: search_field.clone(),
            filter_all: filter_all.clone(),
            filter_primary: filter_primary.clone(),
            filter_transactions: filter_transactions.clone(),
            filter_updates: filter_updates.clone(),
            filter_promotions: filter_promotions.clone(),
            filter_unread: filter_unread.clone(),
            filter_starred: filter_starred.clone(),
            filter_attach: filter_attach.clone(),
            category_summary: category_summary.clone(),
            folder_tree: folder_tree.clone(),
            msg_grid: msg_grid.clone(),
            preview_pane,
            status_label: status_label.clone(),
            btn_new: btn_new.clone(),
            btn_reply: btn_reply.clone(),
            btn_reply_all: btn_reply_all.clone(),
            btn_forward: btn_forward.clone(),
            btn_delete: btn_delete.clone(),
            mailbox_title,
            account_worker: None,
            btn_archive: btn_archive.clone(),
            btn_getmail: btn_getmail.clone(),
            folders: Vec::new(),
            messages: Vec::new(),
            all_messages: Vec::new(),
            current_account: selected_local.or_else(|| source.as_ref().map(|m| m.0)).unwrap_or(0),
            current_folder: String::from("INBOX"),
            selected_msg_idx: None,
            current_full_msg: None,
            filter_text: String::new(),
            category_filter: CategoryFilter::All,
            filter_unread_on: false,
            filter_starred_on: false,
            filter_attach_on: false,
            check_timer_id: 0,
            sync_poll_timer_id: 0,
            folder_total_count: 0,
            folder_loaded_count: 0,
            has_more_messages: false,
            loading_more: false,
            new_mail_count: 0,
            new_mail_sample: String::new(),
            new_mail_account: String::new(),
            notify_armed: false,
        });
    }

    // ── Menu bar ─────────────────────────────────────────────────────────
    let mut mb = anyui::MenuBarBuilder::new()
        .menu("File")
        .item(1, "Check Mail", 0)
        .separator()
        .item(30, "Settings...", 0)
        .separator()
        .item(2, "Quit", 0)
        .end_menu()
        .menu("Message")
        .item(10, "Compose", 0)
        .item(11, "Reply", 0)
        .item(12, "Forward", 0)
        .item(19, "Edit as New", 0)
        .separator()
        .item(13, "Delete", 0)
        .separator()
        .item(14, "Open in New Tab", 0)
        .item(15, "Open in New Window", 0)
        .item(16, "View Source", 0)
        .item(18, "Export Message...", 0)
        .item(31, "Save Attachment...", 0)
        .item(17, "Close Tab", 0)
        .end_menu()
        .menu("View")
        .item(40, "Layout: Folders | List above Preview", 0)
        .item(41, "Layout: Folders | List | Preview", 0)
        .item(42, "Layout: List above Preview (no folders)", 0)
        .item(43, "Layout: Folders | List (no preview)", 0)
        .separator()
        .item(44, "Columns...", 0)
        .separator()
        .item(45, "Zoom In", 0)
        .item(46, "Zoom Out", 0)
        .item(47, "Actual Size", 0)
        .end_menu()
        .menu("Tools")
        .item(20, "Account Settings", 0)
        .item(28, "Add Account", 0)
        .item(29, "Remove Account", 0)
        .item(21, "Address Book", 0)
        .separator()
        .item(22, "Filters", 0)
        .item(23, "Run Filters Now", 0)
        .item(24, "Filter Log", 0)
        .separator()
        .item(25, "Local Storage", 0)
        .item(27, "Log Viewer", 0)
        .end_menu();
    anyui::set_about_text(
        "anyMail\nVersion 1.0\n\nThe mail client of anyOS.\nIMAP, POP3, SMTP, Exchange (EWS) and Microsoft 365 (Graph).\nMultiple accounts, OAuth2, offline storage, filter rules,\nsearch, address book and HTML mail.\n\nTest account: test@anyos (local test mail server).\n\nCopyright (c) 2024-2026 Mike Strathmann",
    );
    let menu_data = mb.build();
    let menu_bar = anyui::MenuBar::set(win.id(), menu_data);
    menu_bar.on_item(|e| match e.item_id {
        1 => on_get_mail(),
        2 => anyui::quit(),
        10 => open_compose(ComposeMode::New),
        11 => open_compose(ComposeMode::Reply),
        12 => open_compose(ComposeMode::Forward),
        13 => on_delete(),
        14 => open_selected(OpenKind::Tab),
        15 => open_selected(OpenKind::Window),
        16 => open_selected(OpenKind::Source),
        17 => {
            msgview::close_active_tab();
        }
        18 => export_selected_message(),
        19 => open_compose(ComposeMode::EditAsNew),
        31 => save_selected_attachment(),
        40..=43 => layout::apply(layout::Layout::from_index(e.item_id - 40), true),
        44 => open_column_chooser(),
        45 => zoom_preview(10),
        46 => zoom_preview(-10),
        47 => zoom_preview(0),
        20 => open_account_setup(false),
        30 => settings::open(settings::Page::Accounts),
        28 => open_account_add(),
        29 => confirm_remove_account(),
        21 => open_contacts(),
        22 => rules::dialog::open(),
        23 => run_filters_now(),
        24 => rules::review::open_log(),
        25 => open_local_storage(),
        27 => ui::logview::open(),
        _ => {}
    });

    // ── Populate folder tree ───────────────────────────────────────────
    populate_folder_tree();
    if selected_local.is_some() {
        anyos_std::println!("anyMail: local profile visible");
        if storage_notice.is_empty() {
            anyos_std::println!("anyMail: local storage validated");
        }
    }

    // ── Wire up events ─────────────────────────────────────────────────
    btn_new.on_click(|_| {
        open_compose(ComposeMode::New);
    });
    btn_reply.on_click(|_| {
        open_compose(ComposeMode::Reply);
    });
    btn_reply_all.on_click(|_| {
        open_compose(ComposeMode::ReplyAll);
    });
    btn_forward.on_click(|_| {
        open_compose(ComposeMode::Forward);
    });
    btn_delete.on_click(|_| {
        on_delete();
    });
    btn_archive.on_click(|_| {
        on_archive();
    });
    btn_getmail.on_click(|_| {
        on_get_mail();
    });
    let mut show_filters = false;
    menu.on_item_click(move |e| match e.index {
        0 => {
            show_filters = !show_filters;
            app().filter_bar.set_visible(show_filters);
        }
        1 => on_mark_junk(),
        2 => open_contacts(),
        4 => open_account_add(),
        5 => settings::open(settings::Page::Filters),
        6 => settings::open(settings::Page::Accounts),
        7 => internet::manage(),
        _ => {}
    });

    body_check.on_checked_changed(|e| {
        search::BODY.store(e.checked, core::sync::atomic::Ordering::Relaxed);
        apply_filters();
    });

    search_field.on_text_changed(|e| {
        let mut buf = [0u8; 256];
        let len = app().search_field.get_text(&mut buf);
        app().filter_text = String::from(core::str::from_utf8(&buf[..len as usize]).unwrap_or(""));
        apply_filters();
    });

    filter_all.on_click(|_| {
        app().category_filter = CategoryFilter::All;
        apply_filters();
    });

    filter_primary.on_click(|_| {
        app().category_filter = CategoryFilter::Primary;
        apply_filters();
    });

    filter_transactions.on_click(|_| {
        app().category_filter = CategoryFilter::Transactions;
        apply_filters();
    });

    filter_updates.on_click(|_| {
        app().category_filter = CategoryFilter::Updates;
        apply_filters();
    });

    filter_promotions.on_click(|_| {
        app().category_filter = CategoryFilter::Promotions;
        apply_filters();
    });

    filter_unread.on_click(|_| {
        app().filter_unread_on = !app().filter_unread_on;
        apply_filters();
    });

    filter_starred.on_click(|_| {
        app().filter_starred_on = !app().filter_starred_on;
        apply_filters();
    });

    filter_attach.on_click(|_| {
        app().filter_attach_on = !app().filter_attach_on;
        apply_filters();
    });

    folder_tree.on_selection_changed(|e| {
        on_folder_selected(e.index);
    });

    folder_ctx_menu.on_item_click(|e| match e.index {
        0 => {
            load_folder_messages();
            let a = app();
            trigger_folder_sync(a.current_account, &a.current_folder.clone());
        }
        1 => on_get_mail(),
        3 => open_compose(ComposeMode::New),
        5 => open_account_add(),
        6 => confirm_remove_account(),
        8 => folder_mgmt::new_folder_dialog(),
        9 => folder_mgmt::delete_current(),
        10 => folder_mgmt::move_current(-1),
        11 => folder_mgmt::move_current(1),
        _ => {}
    });

    msg_grid.on_selection_changed(|_| {
        let row = app().msg_grid.selected_row();
        on_message_selected(row);
    });

    msg_grid.on_submit(|_| {
        // Double-click: drafts open in compose, other mails in a tab.
        if let Some(idx) = app().selected_msg_idx {
            if idx < app().messages.len() {
                if app().messages[idx].is_draft() {
                    open_compose(ComposeMode::Draft);
                } else {
                    open_selected(OpenKind::Tab);
                }
            }
        }
    });

    // Drag a row onto a folder. The payload contains the account and UID so
    // a stale visual selection cannot move the wrong message.
    msg_grid.set_selection_mode(anyui::SELECTION_MULTI);
    msg_grid.set_draggable(true);
    msg_grid.on_drag_start(|_| {
        let a = app();
        let indices = selected_indices();
        if indices.is_empty() { return };
        let mut payload = Vec::with_capacity(4 + 4 * indices.len());
        payload.extend_from_slice(&(a.current_account as u32).to_le_bytes());
        for &i in &indices {
            payload.extend_from_slice(&a.messages[i].uid.to_le_bytes());
        }
        anyui::drag_set_payload(anyui::DND_FORMAT_CUSTOM, &payload, anyui::DND_EFFECT_MOVE);
    });
    folder_tree.set_drop_target(true);
    folder_tree.set_drop_formats(anyui::dnd_format_mask(anyui::DND_FORMAT_CUSTOM));
    folder_tree.on_drag_enter(|_| { anyui::drag_accept(anyui::DND_EFFECT_MOVE); });
    folder_tree.on_drop(|_| {
        let (payload, format) = anyui::drag_get_payload();
        if format != anyui::DND_FORMAT_CUSTOM || payload.len() < 8 || payload.len() % 4 != 0 { return; }
        let account = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        let uids: Vec<u32> = payload[4..]
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let node = app().folder_tree.hovered();
        let target = app().folders.iter().find(|f| f.node_id == node).map(|f| (f.account_idx, f.folder_name.clone()));
        let Some((target_account, folder)) = target else { return };
        if target_account != account || account != app().current_account { return; }
        // The drag started from the grid selection, which is still current.
        if !uids.iter().all(|u| app().messages.iter().any(|m| m.uid == *u)) { return; }
        move_selected_message_to(&folder, 0, anyos_std::i18n::t("Message moved"));
    });

    ctx_menu.on_item_click(|e| {
        on_context_action(e.index);
    });

    win.on_key_down(|e| {
        if e.ctrl() {
            let c = e.char_code;
            if (c == b'c' as u32 || c == b'C' as u32) && !e.shift() {
                html_view::copy_any_selection();
            } else if c == b'n' as u32 || c == b'N' as u32 {
                open_compose(ComposeMode::New);
            } else if c == b'r' as u32 || c == b'R' as u32 {
                if e.shift() {
                    open_compose(ComposeMode::ReplyAll);
                } else {
                    open_compose(ComposeMode::Reply);
                }
            } else if c == b'f' as u32 || c == b'F' as u32 {
                app().search_field.focus();
            } else if c == b'm' as u32 || c == b'M' as u32 {
                on_get_mail();
            } else if c == b'w' as u32 || c == b'W' as u32 {
                msgview::close_active_tab();
            } else if e.keycode == anyui::KEY_TAB {
                msgview::cycle_tab(if e.shift() { -1 } else { 1 });
            } else if c == b'u' as u32 || c == b'U' as u32 {
                open_selected(OpenKind::Source);
            } else if c == b'+' as u32 || c == b'=' as u32 {
                zoom_preview(10);
            } else if c == b'-' as u32 {
                zoom_preview(-10);
            } else if c == b'0' as u32 {
                zoom_preview(0);
            }
        } else {
            let k = e.keycode;
            let c = e.char_code;
            if c == b'j' as u32 || c == b'J' as u32 || k == anyui::KEY_DOWN {
                select_relative_message(1);
            } else if c == b'k' as u32 || c == b'K' as u32 || k == anyui::KEY_UP {
                select_relative_message(-1);
            } else if c == b'r' as u32 || c == b'R' as u32 {
                open_compose(ComposeMode::Reply);
            } else if c == b'a' as u32 || c == b'A' as u32 {
                on_archive();
            } else if c == b's' as u32 || c == b'S' as u32 {
                if let Some(idx) = app().selected_msg_idx {
                    let set = idx < app().messages.len() && !app().messages[idx].is_flagged();
                    mark_message_flag(idx, FLAG_FLAGGED, set);
                }
            } else if c == b'u' as u32 || c == b'U' as u32 {
                if let Some(idx) = app().selected_msg_idx {
                    mark_message_flag(idx, FLAG_SEEN, false);
                }
            } else if k == anyui::KEY_ENTER {
                open_selected(OpenKind::Tab);
            } else if k == anyui::KEY_DELETE {
                on_delete();
            } else if k == anyui::KEY_F5 {
                on_get_mail();
            } else if k == anyui::KEY_F2 {
                open_account_setup(false);
            }
        }
    });

    win.on_close(|_| {
        anyui::quit();
    });

    // ── Start poll timer for async sync (500ms) ────────────────────────
    let sync_poll_timer = anyui::set_timer(500, || {
        poll_sync_state();
    });
    app().sync_poll_timer_id = sync_poll_timer;
    anyui::set_timer(500, oauth_tick);
    anyui::set_timer(1000, || columns::tick(&app().base_dir));
    anyui::set_timer(40, search::tick);
    anyui::set_timer(1000, outbox::tick);
    anyui::set_timer(3000, vacation::tick);
    anyui::set_timer(20000, snooze::tick);
    anyui::set_timer(2000, idle::tick);

    // ── Start periodic mail check timer ──────────────────────────────
    if has_accounts && interactive {
        restart_check_timer();

        // Initial check if configured (now non-blocking)
        if app().config.check_on_startup {
            on_get_mail();
        }
    }

    if !storage_notice.is_empty() {
        set_status(&storage_notice);
    } else if has_accounts {
        set_status(t("Ready"));
    } else {
        set_status("Start by adding a mail account.");
    }

    if let Some((_, full)) = source {
        load_folder_messages();
        msgview::open_tab(full);
        anyos_std::println!("anyMail: cached message opened");
    }

    if interactive { internet::init(!has_accounts); }

    anyui::run();
}

// ═══════════════════════════════════════════════════════════════════════════
// Folder Tree
// ═══════════════════════════════════════════════════════════════════════════

fn populate_folder_tree() {
    let a = app();
    a.folder_tree.clear();
    a.folders.clear();

    if a.config.accounts.is_empty() {
        let root = a
            .folder_tree
            .add_root(anyos_std::i18n::t("No accounts configured"));
        a.folder_tree.set_node_style(root, 0);
        return;
    }

    if a.config.accounts.len() > 1 {
        let unified = a.folder_tree.add_root(anyos_std::i18n::t("Unified Inbox"));
        ui::style::tree_icon(&a.folder_tree, unified, "inbox", tc().accent);
        a.folder_tree.set_node_style(unified, 1);
        a.folders.push(FolderInfo {
            account_idx: usize::MAX,
            folder_name: String::from("Unified Inbox"),
            special_use: SpecialUse::Inbox,
            node_id: unified,
        });
    }

    for (acct_idx, account) in a.config.accounts.iter().enumerate() {
        let acct_label = if account.display_name.is_empty() {
            account.email.clone()
        } else {
            account.display_name.clone()
        };
        let root = a.folder_tree.add_root(&acct_label);
        ui::style::tree_icon(&a.folder_tree, root, if account.is_local() { "database" } else { "mail" }, tc().text_secondary);
        a.folder_tree.set_node_style(root, 1); // bold
        a.folder_tree.set_expanded(root, true);

        // Ensure local dirs
        maildir::ensure_dirs(&a.base_dir, &account.id);

        // Standard folders, folders the user created and folders the server
        // reported, in the order the user arranged them.
        let special_uses = [
            SpecialUse::Inbox,
            SpecialUse::Sent,
            SpecialUse::Drafts,
            SpecialUse::Archive,
            SpecialUse::Trash,
            SpecialUse::Spam,
        ];
        let mut entries: Vec<(String, SpecialUse)> = Vec::new();
        for (i, name) in folder_mgmt::BUILTIN.iter().enumerate() {
            entries.push((String::from(*name), special_uses[i]));
        }
        for name in storage::local::folders(&a.base_dir, &account.id) {
            if !entries.iter().any(|(n, _)| *n == name) {
                entries.push((name, SpecialUse::None));
            }
        }
        for (name, su) in folder_mgmt::extra_of(&account.id) {
            if !entries.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                entries.push((name, su));
            }
        }
        folder_mgmt::apply_order(&a.base_dir, &account.id, &mut entries);

        for (name, su) in entries {
            let node_id = a.folder_tree.add_child(root, &name);
            ui::style::tree_icon(&a.folder_tree, node_id, ui::style::folder_glyph(&name), tc().accent);
            a.folders.push(FolderInfo {
                account_idx: acct_idx,
                folder_name: name,
                special_use: su,
                node_id,
            });
        }
    }
}

fn on_folder_selected(node_idx: u32) {
    // Find the folder info matching this tree node
    let a = app();
    for fi in &a.folders {
        if fi.node_id == node_idx {
            let acct_idx = fi.account_idx;
            let folder_name = fi.folder_name.clone();
            if acct_idx == usize::MAX {
                load_unified_inbox();
                return;
            }
            a.current_account = acct_idx;
            a.current_folder = folder_name.clone();
            a.has_more_messages = false;
            a.loading_more = false;
            // Load from local cache immediately
            load_folder_messages();
            // Then trigger background fetch for fresh data
            trigger_folder_sync(acct_idx, &folder_name);
            return;
        }
    }
}

fn load_unified_inbox() {
    let a = app();
    let mut messages = Vec::new();
    for account in &a.config.accounts {
        let path = maildir::index_path(&a.base_dir, &account.id, "INBOX");
        messages.extend(maildir::load_index(&path));
    }
    messages.sort_by(|left, right| right.date.cmp(&left.date));
    a.current_account = usize::MAX;
    a.current_folder = String::from("Unified Inbox");
    a.all_messages = messages;
    a.selected_msg_idx = None;
    a.current_full_msg = None;
    ui::msgpane::clear(a.preview_pane);
    update_category_summary();
    apply_filters();
    set_status(&format!("{} - {} {}", anyos_std::i18n::t("Unified Inbox"), a.messages.len(), anyos_std::i18n::t("messages")));
}

/// Locate the account that owns a summary displayed in the unified inbox.
fn unified_origin(msg: &MessageSummary) -> Option<(usize, Account)> {
    let a = app();
    for (index, account) in a.config.accounts.iter().enumerate() {
        let path = maildir::index_path(&a.base_dir, &account.id, "INBOX");
        if maildir::load_index(&path).iter().any(|m| m.uid == msg.uid && m.message_id == msg.message_id) {
            return Some((index, account.clone()));
        }
    }
    None
}

fn load_folder_messages() {
    let a = app();
    if a.current_account >= a.config.accounts.len() {
        return;
    }

    let account = &a.config.accounts[a.current_account];
    let idx_path = maildir::index_path(&a.base_dir, &account.id, &a.current_folder);
    a.all_messages = maildir::load_index(&idx_path);
    a.selected_msg_idx = None;
    a.current_full_msg = None;

    // Clear preview
    ui::msgpane::clear(a.preview_pane);

    update_category_summary();
    apply_filters();
    applog::info(
        "",
        &format!(
            "{}: {} messages loaded from the local index, {} shown",
            a.current_folder,
            a.all_messages.len(),
            a.messages.len()
        ),
    );

    let total = a.all_messages.len();
    let unread = a.all_messages.iter().filter(|m| !m.is_seen()).count();
    let t = anyos_std::i18n::t;
    set_status(&format!(
        "{} - {} {}, {} {}",
        a.current_folder,
        total,
        t("messages"),
        unread,
        t("unread")
    ));
}

// ═══════════════════════════════════════════════════════════════════════════
// Filtering & Grid Display
// ═══════════════════════════════════════════════════════════════════════════

/// Category and unread/starred/attachment toggles (without the text query).
fn passes_flag_filters(m: &MessageSummary) -> bool {
    let a = app();
    category_matches(m, a.category_filter)
        && !(a.filter_unread_on && m.is_seen())
        && !(a.filter_starred_on && !m.is_flagged())
        && !(a.filter_attach_on && !m.has_attachment())
}

#[derive(Clone, Copy)]
enum OpenKind {
    Tab,
    Window,
    Source,
}

/// Parse the selected list entry again for use outside the preview pane.
fn load_selected_full() -> Option<FullMessage> {
    let a = app();
    let msg = a.messages.get(a.selected_msg_idx?)?;
    let (account, folder) = if a.current_account == usize::MAX {
        (unified_origin(msg)?.1, "INBOX")
    } else {
        (a.config.accounts.get(a.current_account)?.clone(), a.current_folder.as_str())
    };
    let path = maildir::message_path(&a.base_dir, &account.id, folder, msg.uid);
    let raw = maildir::load_message(&path)
        .or_else(|| fetch_body_on_demand(&account, folder, msg.uid))?;
    Some(crate::secure::parse_message(&raw))
}

/// Open the selected message in a tab, its own window or as raw source. With
/// a message tab in front, "source" applies to that tab.
fn open_selected(kind: OpenKind) {
    if let (OpenKind::Source, Some(full)) = (kind, msgview::active_full()) {
        msgview::open_source(full);
        return;
    }
    let Some(full) = load_selected_full() else {
        set_status(anyos_std::i18n::t("Select a message first."));
        return;
    };
    match kind {
        OpenKind::Tab => msgview::open_tab(full),
        OpenKind::Window => msgview::open_window(full),
        OpenKind::Source => msgview::open_source(&full),
    }
}

/// Mailbox actions work on the list selection; refuse them while a message
/// tab is in front so nothing else gets deleted by accident.
fn mailbox_action_blocked() -> bool {
    if msgview::tab_in_front() {
        set_status(anyos_std::i18n::t("Switch to the Mailbox tab first."));
        return true;
    }
    if app().current_account == usize::MAX {
        set_status(anyos_std::i18n::t("Open the account Inbox before moving or deleting this message."));
        return true;
    }
    false
}

fn apply_filters() {
    let a = app();
    let query = a.filter_text.clone();
    let query_lower = to_lower(&query);
    let category_filter = a.category_filter;
    let show_unread = a.filter_unread_on;
    let show_starred = a.filter_starred_on;
    let show_attach = a.filter_attach_on;
    let source: Vec<MessageSummary> =
        if !query_lower.is_empty() && a.current_account < a.config.accounts.len() {
            let account = &a.config.accounts[a.current_account];
            maildir::search_messages(&a.base_dir, &account.id, Some(&a.current_folder), &query)
        } else {
            a.all_messages.clone()
        };

    let any_snoozed = !extras::get().snoozed.is_empty();
    let snooze_account = a.config.accounts.get(a.current_account).map(|x| x.id.clone()).unwrap_or_default();
    let snooze_folder = a.current_folder.clone();
    a.messages = source
        .into_iter()
        .filter(|m| {
            if any_snoozed && extras::get().is_snoozed(&snooze_account, &snooze_folder, m.uid) {
                return false;
            }
            if !query_lower.is_empty() {
                let from_match = to_lower(m.from.display_short()).contains(&query_lower);
                let subj_match = to_lower(&m.subject).contains(&query_lower);
                let prev_match = to_lower(&m.preview).contains(&query_lower);
                let ref_match = to_lower(&m.references).contains(&query_lower);
                if !from_match && !subj_match && !prev_match && !ref_match {
                    return false;
                }
            }
            if !category_matches(m, category_filter) {
                return false;
            }
            if show_unread && m.is_seen() {
                return false;
            }
            if show_starred && !m.is_flagged() {
                return false;
            }
            if show_attach && !m.has_attachment() {
                return false;
            }
            true
        })
        .collect();

    // Group into conversations: newest conversation first, replies below
    // their parent message.
    {
        let keys: Vec<conversation::Key> = a
            .messages
            .iter()
            .map(|m| conversation::Key {
                message_id: &m.message_id,
                in_reply_to: &m.in_reply_to,
                references: &m.references,
                subject: &m.subject,
                date: &m.date,
            })
            .collect();
        let order: Vec<usize> = conversation::group(&keys).iter().map(|r| r.index).collect();
        drop(keys);
        let mut slots: Vec<Option<MessageSummary>> = core::mem::take(&mut a.messages)
            .into_iter()
            .map(Some)
            .collect();
        a.messages = order.into_iter().filter_map(|i| slots[i].take()).collect();
    }

    // Optionally look into the message texts of everything the header
    // search did not match.
    if search::BODY.load(core::sync::atomic::Ordering::Relaxed) && !query_lower.is_empty() {
        let rest: Vec<MessageSummary> = a
            .all_messages
            .iter()
            .filter(|m| !a.messages.iter().any(|h| h.uid == m.uid))
            .cloned()
            .collect();
        search::start(rest, &query);
    } else {
        search::cancel();
    }

    let unread = a.all_messages.iter().filter(|m| !m.is_seen()).count();
    let filter_text = format!(
        "{} | {} shown | {} unread",
        category_label(category_filter),
        a.messages.len(),
        unread
    );
    a.category_summary.set_text(&filter_text);
    refresh_grid();
}

fn refresh_grid() {
    let a = app();
    let colors = tc();
    let count = a.messages.len();
    let folder = if a.current_folder.eq_ignore_ascii_case("inbox") || a.current_folder.is_empty() {
        anyos_std::i18n::t("Inbox")
    } else {
        a.current_folder.rsplit('/').next().unwrap_or("")
    };
    a.mailbox_title.set_text(folder);
    a.msg_grid.set_row_count(count as u32);

    if count == 0 {
        return;
    }

    // Build cell data and colors
    if layout::current() == layout::Layout::Wide {
        let mut ink = Vec::with_capacity(count);
        for (row,msg) in a.messages.iter().enumerate() {
            let from = msg.from.display_short();
            let subject = threaded_subject(msg, &a.all_messages);
            let flags = if msg.is_flagged() { "★ " } else if !msg.is_seen() { "•  " } else { "" };
            let date = if msg.date.is_ascii() && msg.date.as_bytes().get(4) == Some(&b'-') {
                let formatted = crate::mail::rfc2822::format_date_short(&msg.date);
                String::from(formatted.split_whitespace().next().unwrap_or(""))
            } else {
                msg.date.chars().take(10).filter(|c| !c.is_control()).collect()
            };
            let clean = |text: &str| -> String {
                text.chars().take(100).map(|c| if c.is_control() { ' ' } else { c }).collect()
            };
            let cell = format!("{}{}\t{}\n{}\n{}", flags, clean(&from), date,
                clean(&subject), clean(&msg.preview));
            a.msg_grid.set_cell(row as u32, 0, &cell);
            ink.push(colors.text);
        }
        a.msg_grid.set_cell_colors(&ink);
        return;
    }
    let cols: Vec<columns::Col> = columns::logical().to_vec();
    let ncols = cols.len().max(1);
    let mut text_colors = vec![colors.text_secondary; count * ncols];
    let bg_colors = vec![0u32; count * ncols];

    for (row, msg) in a.messages.iter().enumerate() {
        let category = message_category(msg);
        for (ci, col) in cols.iter().enumerate() {
            let text = match col {
                columns::Col::Flags => {
                    let mut s = String::new();
                    if msg.is_flagged() {
                        s.push('*');
                    }
                    if !msg.is_seen() {
                        s.push('!');
                    }
                    if msg.has_attachment() {
                        s.push('@');
                    }
                    s
                }
                columns::Col::From => String::from(msg.from.display_short()),
                columns::Col::To => format_to_list(&msg.to),
                columns::Col::Subject => threaded_subject(msg, &a.all_messages),
                columns::Col::Category => category.clone(),
                columns::Col::Date => crate::mail::rfc2822::format_date_short(&msg.date),
                columns::Col::Size => crate::mail::rfc2822::format_size(msg.size),
            };
            a.msg_grid.set_cell(row as u32, ci as u32, &text);
        }

        // Determine text color based on message state
        let row_color = if msg.is_deleted() {
            colors.text_disabled
        } else if msg.is_junk() {
            colors.warning
        } else if msg.is_flagged() {
            colors.warning
        } else if !msg.is_seen() {
            colors.text
        } else {
            colors.text_secondary
        };

        let row_color = rules::tags::color_of(&msg.message_id).unwrap_or(row_color);
        for ci in 0..cols.len() {
            text_colors[row * ncols + ci] = row_color;
        }
        if let Some(ci) = columns::index_of(columns::Col::Category) {
            text_colors[row * ncols + ci] = category_color(&category);
        }
    }

    a.msg_grid.set_cell_colors(&text_colors);
    a.msg_grid.set_cell_bg_colors(&bg_colors);
}

// ═══════════════════════════════════════════════════════════════════════════
// Message Selection & Preview
// ═══════════════════════════════════════════════════════════════════════════

fn on_message_selected(row: u32) {
    let a = app();
    let idx = row as usize;
    if idx >= a.messages.len() {
        a.selected_msg_idx = None;
        ui::msgpane::clear(a.preview_pane);
        return;
    }

    a.selected_msg_idx = Some(idx);
    let msg = &a.messages[idx];

    // Load the full message for the preview pane.
    let pane = a.preview_pane;
    let mut shown = false;
    let origin = if a.current_account == usize::MAX {
        unified_origin(msg).map(|(_, account)| (account, String::from("INBOX")))
    } else {
        a.config.accounts.get(a.current_account).cloned().map(|account| (account, a.current_folder.clone()))
    };
    if let Some((account, folder)) = origin {
        let msg_path = maildir::message_path(&a.base_dir, &account.id, &folder, msg.uid);
        if let Some(raw) = maildir::load_message(&msg_path)
            .or_else(|| fetch_body_on_demand(&account, &folder, msg.uid))
        {
            let full = crate::secure::parse_message(&raw);
            ui::msgpane::show(pane, &full);
            // Stored sizes of older syncs may be 0: use the real one.
            if a.messages[idx].size != raw.len() as u64 && !raw.is_empty() {
                a.messages[idx].size = raw.len() as u64;
                if let Some(ci) = columns::index_of(columns::Col::Size) {
                    let txt = crate::mail::rfc2822::format_size(raw.len() as u64);
                    a.msg_grid.set_cell(idx as u32, ci as u32, &txt);
                }
            }
            a.current_full_msg = Some(full);
            shown = true;
        }
    }
    if !shown {
        let msg = &a.messages[idx];
        ui::msgpane::show_preview_text(pane, &msg.from, &msg.subject, &msg.date, &msg.to, &msg.preview);
        a.current_full_msg = None;
    }
    let msg = &a.messages[idx];

    // Mark as read if not already
    if !msg.is_seen() {
        mark_message_seen(idx);
    }
}

/// Move the list selection by one message (J/K and arrow-key navigation).
fn select_relative_message(delta: i32) {
    let a = app();
    if a.messages.is_empty() {
        return;
    }
    let current = a.selected_msg_idx.unwrap_or(if delta < 0 { a.messages.len() } else { 0 });
    let next = if delta < 0 {
        current.saturating_sub(1)
    } else {
        current.saturating_add(1).min(a.messages.len() - 1)
    };
    a.msg_grid.set_selected_row(next as u32);
    on_message_selected(next as u32);
}

fn zoom_preview(delta: i16) {
    let current = html_view::zoom(0) as i16;
    let next = if delta == 0 { 100 } else { (current + delta).clamp(50, 200) } as u16;
    html_view::set_zoom(0, next);
    ui::msgpane::set_font_size(app().preview_pane, (13u32 * next as u32 / 100).clamp(8, 26));
    set_status(&format!("{}: {}%", anyos_std::i18n::t("Message zoom"), next));
}

fn mark_message_seen(idx: usize) {
    let a = app();
    if idx >= a.messages.len() {
        return;
    }

    let uid = a.messages[idx].uid;
    a.messages[idx].flags |= FLAG_SEEN;

    let mut remote_err = None;
    if a.current_account < a.config.accounts.len() {
        let account = a.config.accounts[a.current_account].clone();
        if account.is_imap() && a.current_folder != "Sent" && a.current_folder != "Drafts" {
            remote_err =
                remote_imap_apply_flag(&account, &a.current_folder, uid, "\\Seen", true).err();
        } else if account.is_exchange() {
            remote_err = protocol::exchange::apply_flag(&account, &a.base_dir, uid, true, true).err();
        }
    }

    for m in &mut a.all_messages {
        if m.uid == uid {
            m.flags |= FLAG_SEEN;
            break;
        }
    }

    // Save index
    save_current_index();
    refresh_grid();
    if let Some(err) = remote_err {
        set_status(&format!("Seen synced locally, IMAP pending: {}", err));
    }
}

fn save_current_index() {
    let a = app();
    if a.current_account >= a.config.accounts.len() {
        return;
    }
    let account = &a.config.accounts[a.current_account];
    let idx_path = maildir::index_path(&a.base_dir, &account.id, &a.current_folder);
    maildir::save_index(&idx_path, &a.all_messages);
    update_category_summary();
}

/// Indices (into `messages`) of every selected row. The grid allows
/// Ctrl/Shift multi-selection; without any marked row the single selection
/// counts.
fn selected_indices() -> Vec<usize> {
    let a = app();
    let mut out = Vec::new();
    for row in 0..a.messages.len() {
        if a.msg_grid.is_row_selected(row as u32) {
            out.push(row);
        }
    }
    if out.is_empty() {
        if let Some(idx) = a.selected_msg_idx {
            if idx < a.messages.len() {
                out.push(idx);
            }
        }
    }
    out
}

/// Status text with the count for bulk actions ("3 messages moved").
fn bulk_status(base: &str, count: usize) -> String {
    if count > 1 {
        format!("{} ({})", base, count)
    } else {
        String::from(base)
    }
}

fn move_selected_message_to(target_folder: &str, extra_flags: u32, status_text: &str) {
    let a = app();
    let indices = selected_indices();
    if indices.is_empty() || a.current_account >= a.config.accounts.len() {
        return;
    }
    let uids: Vec<u32> = indices.iter().map(|&i| a.messages[i].uid).collect();

    let account = a.config.accounts[a.current_account].clone();
    let current_folder = a.current_folder.clone();
    let remote_result = if account.is_imap()
        && current_folder != "Drafts"
        && current_folder != "Sent"
        && current_folder != target_folder
    {
        remote_imap_move_many(&account, &current_folder, &uids, target_folder).err()
    } else if account.is_exchange() && current_folder != target_folder {
        let mut err = None;
        for &uid in &uids {
            if let Err(e) = protocol::exchange::move_message(&account, &a.base_dir, uid, target_folder) {
                err = Some(e);
            }
        }
        err
    } else {
        None
    };

    if current_folder != target_folder {
        let target_path = maildir::index_path(&a.base_dir, &account.id, target_folder);
        let mut target_messages = maildir::load_index(&target_path);
        target_messages.retain(|m| !uids.contains(&m.uid));
        for &uid in &uids {
            let Some(src) = a.all_messages.iter().find(|m| m.uid == uid) else { continue };
            let mut moved = src.clone();
            moved.flags |= extra_flags;
            moved.category = maildir::classify_message(&moved, target_folder);
            target_messages.push(moved);
            maildir::move_message(&a.base_dir, &account.id, &current_folder, target_folder, uid);
        }
        maildir::save_index(&target_path, &target_messages);
    }

    a.all_messages.retain(|m| !uids.contains(&m.uid));
    save_current_index();
    a.selected_msg_idx = None;
    a.current_full_msg = None;
    ui::msgpane::clear(a.preview_pane);
    apply_filters();
    let text = bulk_status(status_text, uids.len());
    if let Some(err) = remote_result {
        set_status(&format!("{} ({})", text, err));
    } else {
        set_status(&text);
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Actions
// ═══════════════════════════════════════════════════════════════════════════

fn on_delete() {
    if mailbox_action_blocked() {
        return;
    }
    let a = app();
    let indices = selected_indices();
    if indices.is_empty() {
        return;
    }
    // If in Trash already, permanently delete
    if a.current_folder == "Trash" {
        let uids: Vec<u32> = indices.iter().map(|&i| a.messages[i].uid).collect();
        a.all_messages.retain(|m| !uids.contains(&m.uid));
        let mut remote_err = None;
        if a.current_account < a.config.accounts.len() {
            let account = a.config.accounts[a.current_account].clone();
            for &uid in &uids {
                let msg_path = maildir::message_path(&a.base_dir, &account.id, "Trash", uid);
                maildir::delete_message(&msg_path);
            }
            if account.is_imap() {
                remote_err = remote_imap_delete_many(&account, "Trash", &uids).err();
            }
        }
        save_current_index();
        update_category_summary();
        a.selected_msg_idx = None;
        a.current_full_msg = None;
        ui::msgpane::clear(a.preview_pane);
        apply_filters();
        let text = bulk_status(anyos_std::i18n::t("Message deleted"), uids.len());
        match remote_err {
            Some(err) => set_status(&format!("{} ({})", text, err)),
            None => set_status(&text),
        }
    } else {
        move_selected_message_to(
            "Trash",
            FLAG_DELETED,
            anyos_std::i18n::t("Message moved to Trash"),
        );
    }
}

fn on_mark_junk() {
    if mailbox_action_blocked() {
        return;
    }
    let a = app();
    let indices = selected_indices();
    if indices.is_empty() {
        return;
    }
    let uids: Vec<u32> = indices.iter().map(|&i| a.messages[i].uid).collect();
    let mut junk_uids = Vec::new();
    for m in &mut a.all_messages {
        if uids.contains(&m.uid) {
            m.flags ^= FLAG_JUNK;
            m.category = maildir::classify_message(m, &a.current_folder);
            if m.is_junk() {
                junk_uids.push(m.uid);
            }
        }
    }
    save_current_index();
    apply_filters();
    if junk_uids.is_empty() || a.current_account >= a.config.accounts.len() || a.current_folder == "Spam" {
        return;
    }
    let account = a.config.accounts[a.current_account].clone();
    if account.is_imap() {
        if let Err(err) = remote_imap_move_many(&account, &a.current_folder, &junk_uids, "Spam") {
            set_status(&format!("Marked junk locally, IMAP pending: {}", err));
        }
    } else if account.is_exchange() {
        for &uid in &junk_uids {
            if let Err(err) = protocol::exchange::move_message(&account, &a.base_dir, uid, "Spam") {
                set_status(&format!("Marked junk locally, server sync pending: {}", err));
            }
        }
    }
}

fn on_archive() {
    if mailbox_action_blocked() {
        return;
    }
    if app().current_folder == "Archive" {
        return;
    }
    move_selected_message_to("Archive", FLAG_SEEN, anyos_std::i18n::t("Message archived"));
}

fn on_context_action(index: u32) {
    match index {
        0 => open_compose(ComposeMode::Reply),
        1 => open_compose(ComposeMode::ReplyAll),
        2 => open_compose(ComposeMode::Forward),
        3 => open_compose(ComposeMode::EditAsNew),
        5 => {
            // Mark as Read
            mark_messages_flag(&selected_indices(), FLAG_SEEN, true);
        }
        6 => {
            // Mark as Unread
            mark_messages_flag(&selected_indices(), FLAG_SEEN, false);
        }
        7 => {
            // Toggle Star: all selected get the opposite of the first one
            let sel = selected_indices();
            if let Some(&first) = sel.first() {
                let flagged = app().messages[first].is_flagged();
                mark_messages_flag(&sel, FLAG_FLAGGED, !flagged);
            }
        }
        8 => on_mark_junk(),
        9 => on_delete(),  // Move to Trash
        10 => on_archive(), // Move to Archive
        12 => on_delete(),  // Delete Permanently
        13 => create_filter_from_selected(),
        15 => open_selected(OpenKind::Tab),
        16 => open_selected(OpenKind::Window),
        17 => open_selected(OpenKind::Source),
        18 => export_selected_message(),
        19 => open_column_chooser(),
        20 => snooze::start(),
        _ => {}
    }
}

fn open_column_chooser() {
    if layout::current() == layout::Layout::Wide {
        layout::apply(layout::Layout::Classic, true);
    }
    columns::open_chooser(|| {
        columns::rebuild(&app().msg_grid);
        refresh_grid();
    });
}

/// Save the selected message as an `.eml` file.
fn export_selected_message() {
    let a = app();
    let Some(idx) = a.selected_msg_idx else { return };
    let Some(msg) = a.messages.get(idx) else { return };
    let Some(account) = a.config.accounts.get(a.current_account) else { return };
    let path = maildir::message_path(&a.base_dir, &account.id, &a.current_folder, msg.uid);
    let raw = maildir::load_message(&path).or_else(|| fetch_body_on_demand(account, &a.current_folder, msg.uid));
    let Some(raw) = raw else {
        set_status(anyos_std::i18n::t("Message body is not available."));
        return;
    };
    let name = export_file_name(&msg.subject);
    if let Some(dest) = anyui::FileDialog::save_file(&name) {
        match anyos_std::fs::write_bytes(&dest, &raw) {
            Ok(_) => set_status(&format!("{} {}", anyos_std::i18n::t("Message exported to"), dest)),
            Err(_) => set_status(anyos_std::i18n::t("Export failed.")),
        }
    }
}

fn save_selected_attachment() {
    ui::msgpane::save_selected_attachment(app().preview_pane);
}

/// `<subject>.eml` with characters that are unsafe in file names replaced.
pub(crate) fn export_file_name(subject: &str) -> String {
    let mut n: String = subject
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .take(60)
        .collect();
    let n2 = String::from(n.trim());
    n = if n2.is_empty() { String::from("message") } else { n2 };
    n.push_str(".eml");
    n
}

fn mark_message_flag(idx: usize, flag: u32, set: bool) {
    mark_messages_flag(&[idx], flag, set);
}

/// Set or clear a flag on many messages with one IMAP connection.
fn mark_messages_flag(indices: &[usize], flag: u32, set: bool) {
    let a = app();
    let uids: Vec<u32> = indices
        .iter()
        .filter_map(|&i| a.messages.get(i).map(|m| m.uid))
        .collect();
    if uids.is_empty() {
        return;
    }
    let folder = a.current_folder.clone();
    let mut remote_err = None;

    for m in a.messages.iter_mut().chain(a.all_messages.iter_mut()) {
        if uids.contains(&m.uid) {
            if set {
                m.flags |= flag;
            } else {
                m.flags &= !flag;
            }
        }
    }

    save_current_index();
    refresh_grid();

    if a.current_account < a.config.accounts.len() {
        let account = a.config.accounts[a.current_account].clone();
        let imap_flag = match flag {
            FLAG_SEEN => Some("\\Seen"),
            FLAG_FLAGGED => Some("\\Flagged"),
            _ => None,
        };
        if account.is_imap() {
            if let Some(f) = imap_flag {
                remote_err = remote_imap_flag_many(&account, &folder, &uids, f, set).err();
            }
        } else if account.is_exchange() && imap_flag.is_some() {
            for &uid in &uids {
                let seen = flag == FLAG_SEEN;
                if let Err(e) = protocol::exchange::apply_flag(&account, &a.base_dir, uid, seen, set) {
                    remote_err = Some(e);
                }
            }
        }
    }
    if let Some(err) = remote_err {
        set_status(&format!("Updated locally, server sync pending: {}", err));
    }
}

/// Spawn a detached background thread (don't wait on drop).
pub(crate) fn spawn_detached(entry: fn(), stack_size: usize, name: &str) {
    if let Ok(handle) = anyos_std::process::Thread::spawn_with_stack(entry, stack_size, name) {
        core::mem::forget(handle); // Don't block on drop; worker manages its own lifecycle
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Get Mail (Sync)
// ═══════════════════════════════════════════════════════════════════════════

/// Granularity of the automatic check: every tick looks which account is due.
const CHECK_TICK_MS: u32 = 30_000;

/// Effective check interval of an account in minutes (0 = never): its own
/// setting, or the global one when the account has none.
pub(crate) fn account_interval_minutes(acc: &Account) -> u32 {
    if acc.check_interval_secs >= INTERVAL_NEVER {
        0
    } else if acc.check_interval_secs > 0 {
        (acc.check_interval_secs + 59) / 60
    } else {
        app().config.check_interval_minutes
    }
}

/// Last automatic check per account id (uptime in ms).
static mut LAST_CHECKS: Vec<(String, u32)> = Vec::new();

fn last_checks() -> &'static mut Vec<(String, u32)> {
    unsafe { &mut *core::ptr::addr_of_mut!(LAST_CHECKS) }
}

fn mark_checked(id: &str) {
    let now = anyos_std::sys::uptime_ms();
    let v = last_checks();
    match v.iter_mut().find(|(i, _)| i == id) {
        Some(e) => e.1 = now,
        None => v.push((String::from(id), now)),
    }
}

/// (Re)start the automatic mail check. Each account follows its own
/// interval, falling back to `config.check_interval_minutes`.
pub(crate) fn restart_check_timer() {
    let a = app();
    if a.check_timer_id != 0 {
        anyui::kill_timer(a.check_timer_id);
        a.check_timer_id = 0;
    }
    let now = anyos_std::sys::uptime_ms();
    for acc in &a.config.accounts {
        // A changed interval counts from now on.
        let id = acc.id.clone();
        match last_checks().iter_mut().find(|(i, _)| *i == id) {
            Some(e) => e.1 = now,
            None => last_checks().push((id, now)),
        }
    }
    if a.config.accounts.iter().any(|x| !x.is_local() && account_interval_minutes(x) > 0) {
        a.check_timer_id = anyui::set_timer(CHECK_TICK_MS, auto_check);
    }
}

/// Timer tick: check the account whose interval has run out, unless a sync
/// is already running (a manual `on_get_mail` would cancel it).
fn auto_check() {
    let a = app();
    if a.config.accounts.is_empty()
        || sync_worker::sync_state()
            .worker_active
            .load(core::sync::atomic::Ordering::Relaxed)
    {
        return;
    }
    let now = anyos_std::sys::uptime_ms();
    let due = a.config.accounts.iter().position(|acc| {
        if acc.is_local() {
            return false;
        }
        let minutes = account_interval_minutes(acc);
        if minutes == 0 {
            return false;
        }
        let last = last_checks().iter().find(|(i, _)| *i == acc.id).map(|e| e.1).unwrap_or(0);
        now.wrapping_sub(last) >= minutes.saturating_mul(60_000)
    });
    if let Some(idx) = due {
        mark_checked(&a.config.accounts[idx].id.clone());
        start_sync(Some(idx));
    }
}

fn on_get_mail() {
    internet::refresh();
    let a = app();
    if a.config.accounts.is_empty() {
        set_status(anyos_std::i18n::t(
            "No accounts configured. Click 'Accounts' to add one.",
        ));
        return;
    }

    let ss = sync_worker::sync_state();

    // If already running, cancel instead
    if ss.worker_active.load(core::sync::atomic::Ordering::Relaxed) {
        ss.cancel_requested
            .store(true, core::sync::atomic::Ordering::Release);
        set_status(anyos_std::i18n::t("Cancelling sync..."));
        return;
    }

    for acc in &a.config.accounts {
        mark_checked(&acc.id.clone());
    }
    start_sync(None);
}

/// Re-check the account for new mail right after a message was sent (replies
/// and delivery notices often arrive within seconds). Skipped while a sync runs.
pub(crate) fn sync_after_send(account_idx: usize) {
    let a = app();
    if account_idx >= a.config.accounts.len() {
        return;
    }
    let ss = sync_worker::sync_state();
    if ss.worker_active.load(core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    mark_checked(&a.config.accounts[account_idx].id.clone());
    start_sync(Some(account_idx));
}

/// Start the sync worker for one account (`Some`) or all accounts (`None`).
pub(crate) fn start_sync(target: Option<usize>) {
    let a = app();
    let ss = sync_worker::sync_state();

    // Prepare sync input
    ss.acquire();
    ss.accounts = a.config.accounts.clone();
    ss.base_dir = a.base_dir.clone();
    ss.target_account_idx = target; // None = all accounts
    ss.target_folder = None; // sync default folders
    ss.uid_offset = 0;
    ss.fetch_limit = sync_worker::LAZY_BATCH_SIZE;
    ss.reset_output();
    ss.release();

    ss.worker_active
        .store(true, core::sync::atomic::Ordering::Release);
    ss.phase.store(
        SyncPhase::Connecting as u32,
        core::sync::atomic::Ordering::Release,
    );

    // Spawn background thread (128KB stack for network buffers + TLS)
    spawn_detached(sync_worker::sync_worker_entry, 128 * 1024, "mail-sync");

    a.btn_getmail.set_tooltip(anyos_std::i18n::t("Cancel"));
    set_status(anyos_std::i18n::t("Syncing mail..."));
}

/// Trigger background fetch for a specific folder (used on folder selection).
fn trigger_folder_sync(acct_idx: usize, folder_name: &str) {
    let a = app();
    if acct_idx >= a.config.accounts.len() {
        return;
    }

    let ss = sync_worker::sync_state();
    if ss.worker_active.load(core::sync::atomic::Ordering::Relaxed) {
        return;
    }

    ss.acquire();
    ss.accounts = a.config.accounts.clone();
    ss.base_dir = a.base_dir.clone();
    ss.target_account_idx = Some(acct_idx);
    ss.target_folder = Some(String::from(folder_name));
    ss.uid_offset = a.all_messages.iter().map(|m| m.uid).max().unwrap_or(0);
    ss.fetch_limit = sync_worker::LAZY_BATCH_SIZE;
    ss.reset_output();
    ss.release();

    ss.worker_active
        .store(true, core::sync::atomic::Ordering::Release);
    ss.phase.store(
        SyncPhase::Connecting as u32,
        core::sync::atomic::Ordering::Release,
    );

    spawn_detached(sync_worker::sync_worker_entry, 128 * 1024, "mail-folder");
}

/// Poll the sync worker state and update UI. Called by 500ms timer.
fn poll_sync_state() {
    use core::sync::atomic::Ordering;
    let ss = sync_worker::sync_state();

    // 1. Status updates
    if ss.status_ready.swap(false, Ordering::AcqRel) {
        ss.acquire();
        let text = ss.status_text.clone();
        let current = ss.progress_current;
        let total = ss.progress_total;
        ss.release();
        if total > 0 {
            set_status(&format!("{} ({}/{})", text, current, total));
        } else {
            set_status(&text);
        }
    }

    // 2. Folder structure updates
    if ss.folders_ready.swap(false, Ordering::AcqRel) {
        ss.acquire();
        let results: Vec<sync_worker::FolderSyncResult> = core::mem::take(&mut ss.folder_results);
        ss.release();
        for result in &results {
            update_folder_tree(result.account_idx, &result.folders);
        }
    }

    // 3. New message batches
    if ss.messages_ready.swap(false, Ordering::AcqRel) {
        ss.acquire();
        let batches: Vec<sync_worker::MessageBatch> = core::mem::take(&mut ss.message_batches);
        ss.release();

        let a = app();
        for batch in &batches {
            note_new_mail(batch);
            // Check if this batch is for the currently viewed folder
            let is_current = a
                .config
                .accounts
                .get(a.current_account)
                .map(|acc| acc.id == batch.account_id && a.current_folder == batch.folder_name)
                .unwrap_or(false);

            if is_current && batch.reload {
                load_folder_messages();
                continue;
            }
            if is_current {
                // Append new messages
                for msg in &batch.messages {
                    if !a.all_messages.iter().any(|m| m.uid == msg.uid) {
                        a.all_messages.push(msg.clone());
                    }
                }
                apply_filters();

                a.folder_loaded_count = a.all_messages.len() as u32;
                a.folder_total_count = batch.total_on_server;
                a.has_more_messages = a.folder_loaded_count < a.folder_total_count;

                if batch.is_final {
                    a.loading_more = false;
                }

                let total = a.all_messages.len();
                let unread = a.all_messages.iter().filter(|m| !m.is_seen()).count();
                let t = anyos_std::i18n::t;
                if a.has_more_messages {
                    set_status(&format!(
                        "{} - {} {} ({} {}), {} {}",
                        a.current_folder,
                        total,
                        t("messages"),
                        a.folder_total_count,
                        t("on server"),
                        unread,
                        t("unread")
                    ));
                } else {
                    set_status(&format!(
                        "{} - {} {}, {} {}",
                        a.current_folder,
                        total,
                        t("messages"),
                        unread,
                        t("unread")
                    ));
                }
            }
        }
    }

    // 4. Completion or error
    let phase = ss.phase.load(Ordering::Acquire);
    if phase == SyncPhase::Done as u32 {
        ss.phase.store(SyncPhase::Idle as u32, Ordering::Release);
        let a = app();
        a.btn_getmail.set_tooltip(anyos_std::i18n::t("Get Mail"));
        a.loading_more = false;
        // Auto-apply filter rules on all watched folders.
        {
            let rules_list = rules::store::load(&a.base_dir);
            if rules_list.iter().any(|r| r.enabled) {
                let known: Vec<(usize, String)> =
                    a.folders.iter().map(|f| (f.account_idx, f.folder_name.clone())).collect();
                let rep = rules::apply::run_all(&a.base_dir, &rules_list, &a.config.accounts, &known);
                if rep.matched > 0 || rep.errors > 0 {
                    set_status(&rules::apply::summary(&rep));
                }
            }
        }
        show_new_mail_notification();
        enforce_storage_limits();
        // Reload current folder from disk (final authoritative state)
        load_folder_messages();
        let (warns, errors) = applog::run_counts();
        let mut text = format!(
            "{} ({})",
            anyos_std::i18n::t("Mail check complete"),
            now_string()
        );
        if errors > 0 || warns > 0 {
            text.push_str(" - ");
            if errors > 0 {
                text.push_str(&format!("{} {}", errors, if errors == 1 { "error" } else { "errors" }));
            }
            if errors > 0 && warns > 0 {
                text.push_str(", ");
            }
            if warns > 0 {
                text.push_str(&format!("{} {}", warns, if warns == 1 { "warning" } else { "warnings" }));
            }
            text.push_str(" (see Settings > Log)");
        }
        set_status(&text);
    } else if phase == SyncPhase::Error as u32 {
        ss.phase.store(SyncPhase::Idle as u32, Ordering::Release);
        ss.acquire();
        let err = ss.error_text.clone();
        ss.release();
        let a = app();
        a.btn_getmail.set_tooltip(anyos_std::i18n::t("Get Mail"));
        a.loading_more = false;
        set_status(&err);
    }

    // 5. Lazy loading: check if user scrolled near end
    check_lazy_load_needed();
}

/// Count unseen mail that a sync delivered to an inbox.
fn note_new_mail(batch: &sync_worker::MessageBatch) {
    let a = app();
    if !batch.reload && !a.loading_more {
        vacation::note_batch(&batch.account_id, &batch.folder_name, &batch.messages);
    }
    if batch.reload || a.loading_more || !batch.folder_name.eq_ignore_ascii_case("INBOX") {
        return;
    }
    // Old mail fetched by a first sync is not "new".
    let today = now_string();
    let today = &today[..10.min(today.len())];
    let Some(acc) = a.config.accounts.iter().find(|x| x.id == batch.account_id) else { return };
    if !a.config.notify_new_mail || !acc.notify {
        return;
    }
    for m in &batch.messages {
        if m.is_seen() || m.is_junk() || !m.date.starts_with(today) {
            continue;
        }
        if a.new_mail_count == 0 {
            let who = m.from.display_short();
            a.new_mail_sample = format!("{}: {}", who, m.subject);
            a.new_mail_account = acc.label().into();
        }
        a.new_mail_count += 1;
    }
}

/// Desktop notification after a sync. The first sync after startup only
/// arms it: mail that piled up while the app was closed is not announced.
fn show_new_mail_notification() {
    let a = app();
    let count = core::mem::take(&mut a.new_mail_count);
    let sample = core::mem::take(&mut a.new_mail_sample);
    let account = core::mem::take(&mut a.new_mail_account);
    if !core::mem::replace(&mut a.notify_armed, true) || count == 0 {
        return;
    }
    let t = anyos_std::i18n::t;
    let (title, body) = if count == 1 {
        (format!("{} - {}", t("New mail"), account), sample)
    } else {
        (
            format!("{} - {}", t("New mail"), account),
            format!("{} {} ({})", count, t("new messages"), sample),
        )
    };
    anyui::show_notification(&clip_bytes(&title, 63), &clip_bytes(&body, 127), None, 6000);
}

/// Cut `s` to at most `max` bytes on a character boundary.
fn clip_bytes(s: &str, max: usize) -> String {
    if s.len() <= max {
        return String::from(s);
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    String::from(&s[..end])
}

/// Check if user has scrolled near the bottom and trigger lazy loading.
fn check_lazy_load_needed() {
    let a = app();
    if !a.has_more_messages || a.loading_more {
        return;
    }

    let ss = sync_worker::sync_state();
    if ss.worker_active.load(core::sync::atomic::Ordering::Relaxed) {
        return;
    }

    let scroll_offset = a.msg_grid.scroll_offset();
    let visible_rows = 15u32; // approximate: grid_height / row_height
    let total_rows = a.messages.len() as u32;

    if total_rows > 0 && scroll_offset + visible_rows + 20 >= total_rows {
        a.loading_more = true;

        // Fetch UIDs older than the oldest we have
        let min_uid = a.all_messages.iter().map(|m| m.uid).min().unwrap_or(0);

        ss.acquire();
        ss.accounts = a.config.accounts.clone();
        ss.base_dir = a.base_dir.clone();
        ss.target_account_idx = Some(a.current_account);
        ss.target_folder = Some(a.current_folder.clone());
        ss.uid_offset = 0; // fetch from beginning to find older UIDs
        ss.fetch_limit = sync_worker::LAZY_BATCH_SIZE;
        ss.reset_output();
        ss.release();

        ss.worker_active
            .store(true, core::sync::atomic::Ordering::Release);
        ss.phase.store(
            SyncPhase::Connecting as u32,
            core::sync::atomic::Ordering::Release,
        );

        spawn_detached(sync_worker::sync_worker_entry, 128 * 1024, "mail-lazy");
        set_status(anyos_std::i18n::t("Loading more messages..."));
    }
}

fn update_folder_tree(acct_idx: usize, imap_folders: &[ImapFolder]) {
    let a = app();

    // Remember which server folders hold Sent, Trash, ... (kept when set).
    if let Some(acc) = a.config.accounts.get_mut(acct_idx) {
        if acc.detect_special_folders(imap_folders) {
            a.config.save();
        }
    }

    // Folders reported by the server that are not standard folders or mapped
    // to one (those show up under the standard entries).
    let mut extras: Vec<(String, SpecialUse)> = Vec::new();
    for imap_folder in imap_folders {
        let is_default = folder_mgmt::BUILTIN.iter().any(|d| d.eq_ignore_ascii_case(&imap_folder.name));
        let is_assigned = a
            .config
            .accounts
            .get(acct_idx)
            .map(|acc| acc.local_folder(&imap_folder.name) != imap_folder.name)
            .unwrap_or(false);
        if !is_default && !is_assigned {
            extras.push((imap_folder.name.clone(), imap_folder.special_use));
        }
    }
    if let Some(acc) = a.config.accounts.get(acct_idx) {
        folder_mgmt::set_extra(&acc.id.clone(), extras);
    }

    populate_folder_tree();
}

// ═══════════════════════════════════════════════════════════════════════════
// Build contact suggestions for autocomplete
// ═══════════════════════════════════════════════════════════════════════════

fn build_contact_suggestions(address_book: &AddressBook) -> String {
    let mut suggestions = Vec::new();
    for contact in &address_book.contacts {
        if !contact.name.is_empty() {
            suggestions.push(format!("{} <{}>", contact.name, contact.email));
        } else {
            suggestions.push(contact.email.clone());
        }
    }
    suggestions.join("|")
}

// ═══════════════════════════════════════════════════════════════════════════
// Compose Window
// ═══════════════════════════════════════════════════════════════════════════

fn open_compose(mode: ComposeMode) {
    open_compose_with(mode, None);
}

/// Open the compose window; `prefill` (from a `mailto:` link) only applies
/// to new messages.
fn open_compose_with(mode: ComposeMode, prefill: Option<link::Mailto>) {
    open_compose_src(mode, prefill, msgview::active_full());
}

/// Reply/forward `full` (message of a tab or window).
fn open_compose_from(mode: ComposeMode, full: &FullMessage) {
    open_compose_src(mode, None, Some(full));
}

fn open_compose_src(mode: ComposeMode, prefill: Option<link::Mailto>, src: Option<&FullMessage>) {
    compose_win::open(mode, prefill, src);
}

// ═══════════════════════════════════════════════════════════════════════════
// Account Setup Dialog
// ═══════════════════════════════════════════════════════════════════════════

/// Ask for confirmation, then remove the currently selected account.
fn confirm_remove_account() {
    let a = app();
    if a.current_account >= a.config.accounts.len() {
        set_status(anyos_std::i18n::t("No account selected"));
        return;
    }
    let t = anyos_std::i18n::t;
    let idx = a.current_account;
    let account = &a.config.accounts[idx];
    if account.system_id.is_some() { internet::manage(); return; }
    let original_id = account.id.clone();
    let label = if account.display_name.is_empty() {
        account.email.clone()
    } else {
        format!("{} <{}>", account.display_name, account.email)
    };

    let colors = tc();
    let win = anyui::Window::new(t("Remove Account"), -1, -1, 440, 170);
    win.set_color(colors.window_bg);

    let msg = anyui::Label::new(&format!(
        "{} {}?",
        t("Remove the account"),
        label
    ));
    msg.set_position(20, 20);
    msg.set_size(400, 24);
    msg.set_text_color(colors.text);
    win.add(&msg);

    let note = anyui::Label::new(t(
        "Mail already downloaded stays on disk; the saved password is deleted.",
    ));
    note.set_position(20, 52);
    note.set_size(400, 40);
    note.set_text_color(colors.text_secondary);
    win.add(&note);

    let btn_cancel = style::Pill::new(&win, 220, 110, 100, 32, t("Cancel"), style::Kind::Secondary);

    let btn_ok = style::Pill::new(&win, 330, 110, 90, 32, t("Remove"), style::Kind::Danger);

    btn_cancel.on_click({
        let win = win.clone();
        move |_| win.destroy()
    });
    btn_ok.on_click({
        let win = win.clone();
        move |_| {
            if let Some(current) = app().config.accounts.iter().position(|a| a.id == original_id && a.system_id.is_none()) {
                remove_account(current);
            }
            win.destroy();
        }
    });
    win.on_close(|_| {});
}

fn remove_account(idx: usize) {
    let a = app();
    if idx >= a.config.accounts.len() {
        return;
    }

    // Stop a running sync: it works on a stale copy of the account list.
    let ss = sync_worker::sync_state();
    if ss.worker_active.load(core::sync::atomic::Ordering::Relaxed) {
        ss.cancel_requested
            .store(true, core::sync::atomic::Ordering::Release);
    }

    let previous = a.current_account;
    let removed = a.config.accounts.remove(idx);

    a.current_account = if a.config.accounts.is_empty() {
        0
    } else {
        idx.min(a.config.accounts.len() - 1)
    };
    a.config.active_account = a.current_account;
    if a.config.try_save().is_none() {
        a.config.accounts.insert(idx, removed);
        a.current_account = previous;
        a.config.active_account = previous;
        set_status(anyos_std::i18n::t("Could not save accounts. Check the keyring and try again."));
        return;
    }
    delete_secrets(&removed.id);
    a.current_folder = String::from("INBOX");

    populate_folder_tree();
    a.all_messages.clear();
    a.messages.clear();
    a.selected_msg_idx = None;
    a.current_full_msg = None;
    msgview::close_all_tabs();
    search::cancel();
    if a.config.accounts.is_empty() {
        ui::msgpane::clear(a.preview_pane);
        set_status("Start by adding a mail account.");
        open_account_setup(true);
    } else {
        load_folder_messages();
        set_status(anyos_std::i18n::t("Account removed"));
    }
}

fn open_account_setup(first_run: bool) {
    if app().config.accounts.get(app().current_account).is_some_and(|a| a.system_id.is_some()) {
        internet::manage();
        return;
    }
    open_account_dialog(first_run, false, None, None);
}

/// Open the wizard to add another account next to the existing ones.
fn open_account_add() {
    open_account_dialog(false, true, None, None);
}

/// Settings of a storage-only account. It becomes an IMAP account only when
/// the user asks for it here.
fn open_local_account_settings(idx: usize) {
    let t = anyos_std::i18n::t;
    let colors = tc();
    let win = anyui::Window::new(t("Local Storage"), -1, -1, 460, 250);
    win.set_color(colors.window_bg);
    win.set_modal(&app().win);
    let p = anyui::View::new();
    p.set_dock(anyui::DOCK_FILL);
    p.set_color(colors.window_bg);
    win.add(&p);

    let info = anyui::Label::new(t("A local account only stores mail on this computer. It never connects to a server."));
    info.set_position(12, 8);
    info.set_size(436, 36);
    info.set_text_color(colors.text_secondary);
    p.add(&info);
    let l = anyui::Label::new(&format!("{}:", t("Name")));
    l.set_position(12, 56);
    l.set_size(60, 20);
    l.set_text_color(colors.text_secondary);
    p.add(&l);
    let name = anyui::TextField::new();
    name.set_position(76, 54);
    name.set_size(250, 24);
    name.set_text(app().config.accounts[idx].label());
    p.add(&name);
    let save = style::Pill::new(&p, 334, 52, 100, 28, t("Save"), style::Kind::Primary);

    let note = anyui::Label::new(t("Converting keeps all stored mail and turns the account into an IMAP account that connects to a server."));
    note.set_position(12, 110);
    note.set_size(436, 36);
    note.set_text_color(colors.text_secondary);
    p.add(&note);
    let convert = style::Pill::new(&p, 12, 152, 230, 28, t("Convert to IMAP account..."), style::Kind::Primary);
    let msg = anyui::Label::new("");
    msg.set_position(12, 192);
    msg.set_size(436, 20);
    msg.set_text_color(colors.text_secondary);
    p.add(&msg);

    save.on_click(move |_| {
        let n = get_field_text(&name);
        let n = n.trim();
        if n.is_empty() {
            msg.set_text(anyos_std::i18n::t("Enter a valid name."));
            return;
        }
        let a = app();
        if let Some(acc) = a.config.accounts.get_mut(idx) {
            acc.display_name = String::from(n);
            a.config.save();
            populate_folder_tree();
            msg.set_text(anyos_std::i18n::t("Account saved"));
        }
    });
    convert.on_click(move |_| {
        win.destroy();
        open_account_dialog(false, false, Some(idx), None);
    });
    win.on_close(|_| {});
}

fn open_account_dialog(first_run: bool, add_new: bool, convert: Option<usize>, preset: Option<AccountProvider>) {
    let t = anyos_std::i18n::t;
    if convert.is_none() && !first_run && !add_new {
        let a = app();
        if a.config.accounts.get(a.current_account).map(|x| x.is_local()).unwrap_or(false) {
            let idx = a.current_account;
            open_local_account_settings(idx);
            return;
        }
    }
    let title = if convert.is_some() {
        t("Convert to IMAP account")
    } else if first_run || add_new {
        "Add Mail Account"
    } else {
        t("Account Settings")
    };
    let setup_win = anyui::Window::new(title, -1, -1, 620, 560);
    let colors = tc();
    setup_win.set_color(colors.window_bg);

    let editing_index = {
        let a = app();
        if convert.is_none() && !first_run && !add_new && a.current_account < a.config.accounts.len() {
            Some(a.current_account)
        } else {
            None
        }
    };

    let editing_id = convert.or(editing_index)
        .and_then(|i| app().config.accounts.get(i)).map(|a| a.id.clone());
    let root = anyui::View::new();
    root.set_dock(anyui::DOCK_FILL);
    root.set_color(colors.window_bg);
    root.set_padding(20, 20, 20, 20);

    let hero = anyui::View::new();
    hero.set_position(0, 0);
    hero.set_size(580, 92);
    hero.set_color(colors.sidebar_bg);
    root.add(&hero);

    let hero_title = anyui::Label::new(if first_run {
        "Welcome to anyMail"
    } else if add_new {
        "Add another account"
    } else {
        "Refine your mail account"
    });
    hero_title.set_position(18, 16);
    hero_title.set_size(360, 28);
    hero_title.set_font_size(24);
    hero_title.set_text_color(colors.text);
    hero.add(&hero_title);

    let hero_subtitle = anyui::Label::new(if first_run {
        "Choose a provider and let anyMail prepare a clean account setup."
    } else if add_new {
        "Connect an additional mailbox. All accounts appear side by side in the folder list."
    } else {
        "Adjust provider defaults, credentials and transport settings in one guided flow."
    });
    hero_subtitle.set_position(18, 48);
    hero_subtitle.set_size(540, 24);
    hero_subtitle.set_text_color(colors.text_secondary);
    hero.add(&hero_subtitle);

    let page_provider = anyui::View::new();
    page_provider.set_position(0, 108);
    page_provider.set_size(580, 340);
    page_provider.set_color(colors.window_bg);
    root.add(&page_provider);

    let provider_intro = anyui::Label::new("Mail provider");
    provider_intro.set_position(4, 0);
    provider_intro.set_size(160, 22);
    provider_intro.set_font_size(18);
    provider_intro.set_text_color(colors.text);
    page_provider.add(&provider_intro);

    let provider_help = anyui::Label::new(
        "Pick the provider you want to connect. You can still fine-tune server settings before saving.",
    );
    provider_help.set_position(4, 28);
    provider_help.set_size(560, 22);
    provider_help.set_text_color(colors.text_secondary);
    page_provider.add(&provider_help);

    let provider_list = anyui::ListBox::new(provider_items());
    provider_list.set_position(4, 66);
    provider_list.set_size(240, 220);
    page_provider.add(&provider_list);

    let provider_card_title = anyui::Label::new("");
    provider_card_title.set_position(272, 72);
    provider_card_title.set_size(280, 24);
    provider_card_title.set_font_size(20);
    provider_card_title.set_text_color(colors.text);
    page_provider.add(&provider_card_title);

    let provider_card_subtitle = anyui::Label::new("");
    provider_card_subtitle.set_position(272, 104);
    provider_card_subtitle.set_size(280, 54);
    provider_card_subtitle.set_text_color(colors.text_secondary);
    page_provider.add(&provider_card_subtitle);

    let provider_card_note = anyui::Label::new("");
    provider_card_note.set_position(272, 176);
    provider_card_note.set_size(280, 88);
    provider_card_note.set_text_color(colors.text);
    page_provider.add(&provider_card_note);

    let btn_import = anyui::Button::new(t("Import"));
    btn_import.set_position(4, 300);
    btn_import.set_size(110, 30);
    page_provider.add(&btn_import);

    let btn_export = anyui::Button::new(t("Export"));
    btn_export.set_position(124, 300);
    btn_export.set_size(110, 30);
    page_provider.add(&btn_export);

    let page_login = anyui::View::new();
    page_login.set_position(0, 108);
    page_login.set_size(580, 340);
    page_login.set_color(colors.window_bg);
    page_login.set_visible(false);
    root.add(&page_login);

    let login_title = anyui::Label::new("Sign in");
    login_title.set_position(4, 0);
    login_title.set_size(160, 22);
    login_title.set_font_size(18);
    login_title.set_text_color(colors.text);
    page_login.add(&login_title);

    let login_note = anyui::Label::new("");
    login_note.set_position(4, 30);
    login_note.set_size(560, 42);
    login_note.set_text_color(colors.text_secondary);
    page_login.add(&login_note);

    let mut y = 86i32;
    let label_w = 140u32;
    let field_w = 380u32;
    let row_h = 34i32;

    let lbl_name = anyui::Label::new(&format!("{}:", t("Display Name")));
    lbl_name.set_position(8, y);
    lbl_name.set_size(label_w, 22);
    lbl_name.set_text_color(colors.text_secondary);
    page_login.add(&lbl_name);
    let name_field = anyui::TextField::new();
    name_field.set_position(160, y);
    name_field.set_size(field_w, 24);
    name_field.set_placeholder(t("Your Name"));
    page_login.add(&name_field);
    y += row_h;

    let lbl_email = anyui::Label::new(&format!("{}:", t("Email Address")));
    lbl_email.set_position(8, y);
    lbl_email.set_size(label_w, 22);
    lbl_email.set_text_color(colors.text_secondary);
    page_login.add(&lbl_email);
    let email_field = anyui::TextField::new();
    email_field.set_position(160, y);
    email_field.set_size(field_w, 24);
    email_field.set_placeholder("user@example.com");
    page_login.add(&email_field);
    y += row_h;

    let lbl_user = anyui::Label::new(&format!("{}:", t("Username")));
    lbl_user.set_position(8, y);
    lbl_user.set_size(label_w, 22);
    lbl_user.set_text_color(colors.text_secondary);
    page_login.add(&lbl_user);
    let user_field = anyui::TextField::new();
    user_field.set_position(160, y);
    user_field.set_size(field_w, 24);
    user_field.set_placeholder("user@example.com");
    page_login.add(&user_field);
    y += row_h;

    let lbl_pass = anyui::Label::new(&format!("{}:", t("Password")));
    lbl_pass.set_position(8, y);
    lbl_pass.set_size(label_w, 22);
    lbl_pass.set_text_color(colors.text_secondary);
    page_login.add(&lbl_pass);
    let pass_field = anyui::TextField::new();
    pass_field.set_position(160, y);
    pass_field.set_size(field_w, 24);
    pass_field.set_password_mode(true);
    page_login.add(&pass_field);
    y += row_h + 12;

    let autofill_note = anyui::Label::new(
        "You can review the server settings before saving.",
    );
    autofill_note.set_position(8, y);
    autofill_note.set_size(548, 44);
    autofill_note.set_text_color(colors.text_secondary);
    page_login.add(&autofill_note);

    // Browser sign-in (OAuth2) for providers that support it.
    let btn_oauth = anyui::Button::new(t("Sign in with browser"));
    btn_oauth.set_position(8, y + 52);
    btn_oauth.set_size(220, 28);
    page_login.add(&btn_oauth);

    let page_review = anyui::View::new();
    page_review.set_position(0, 108);
    page_review.set_size(580, 340);
    page_review.set_color(colors.window_bg);
    page_review.set_visible(false);
    root.add(&page_review);

    let review_title = anyui::Label::new("Review server settings");
    review_title.set_position(4, 0);
    review_title.set_size(240, 22);
    review_title.set_font_size(18);
    review_title.set_text_color(colors.text);
    page_review.add(&review_title);

    let review_note = anyui::Label::new(
        "Provider defaults are ready below. Fine-tune anything you need before saving the account.",
    );
    review_note.set_position(4, 30);
    review_note.set_size(560, 40);
    review_note.set_text_color(colors.text_secondary);
    page_review.add(&review_note);

    y = 82;
    let proto_label = anyui::Label::new(&format!("{}:", t("Protocol")));
    proto_label.set_position(8, y);
    proto_label.set_size(label_w, 22);
    proto_label.set_text_color(colors.text_secondary);
    page_review.add(&proto_label);
    let proto_combo = anyui::ComboBox::new();
    proto_combo.set_position(160, y);
    proto_combo.set_size(220, 26);
    proto_combo.set_items("IMAP|POP3|Exchange (EWS)|Microsoft Graph");
    proto_combo.set_selected_index(Some(0));
    page_review.add(&proto_combo);
    y += row_h;

    let incoming_label = anyui::Label::new(&format!("{}:", t("Incoming Server")));
    incoming_label.set_position(8, y);
    incoming_label.set_size(label_w, 22);
    incoming_label.set_text_color(colors.text_secondary);
    page_review.add(&incoming_label);
    let in_host = anyui::TextField::new();
    in_host.set_position(160, y);
    in_host.set_size(296, 24);
    in_host.set_placeholder("imap.example.com");
    page_review.add(&in_host);
    let in_port = anyui::TextField::new();
    in_port.set_position(466, y);
    in_port.set_size(74, 24);
    in_port.set_placeholder("993");
    page_review.add(&in_port);
    y += row_h;

    let incoming_sec_label = anyui::Label::new(&format!("{}:", t("Security")));
    incoming_sec_label.set_position(8, y);
    incoming_sec_label.set_size(label_w, 22);
    incoming_sec_label.set_text_color(colors.text_secondary);
    page_review.add(&incoming_sec_label);
    let in_sec = anyui::ComboBox::new();
    in_sec.set_position(160, y);
    in_sec.set_size(220, 26);
    in_sec.set_items("TLS|STARTTLS|None");
    in_sec.set_selected_index(Some(0));
    page_review.add(&in_sec);
    y += row_h + 10;

    let smtp_header = anyui::Label::new("Outgoing (SMTP)");
    smtp_header.set_position(8, y);
    smtp_header.set_size(220, 22);
    smtp_header.set_font_size(18);
    smtp_header.set_text_color(colors.text);
    page_review.add(&smtp_header);
    y += 32;

    let smtp_label = anyui::Label::new(&format!("{}:", t("Outgoing Server")));
    smtp_label.set_position(8, y);
    smtp_label.set_size(label_w, 22);
    smtp_label.set_text_color(colors.text_secondary);
    page_review.add(&smtp_label);
    let smtp_host = anyui::TextField::new();
    smtp_host.set_position(160, y);
    smtp_host.set_size(296, 24);
    smtp_host.set_placeholder("smtp.example.com");
    page_review.add(&smtp_host);
    let smtp_port = anyui::TextField::new();
    smtp_port.set_position(466, y);
    smtp_port.set_size(74, 24);
    smtp_port.set_placeholder("587");
    page_review.add(&smtp_port);
    y += row_h;

    let smtp_sec_label = anyui::Label::new(&format!("{}:", t("Security")));
    smtp_sec_label.set_position(8, y);
    smtp_sec_label.set_size(label_w, 22);
    smtp_sec_label.set_text_color(colors.text_secondary);
    page_review.add(&smtp_sec_label);
    let smtp_sec = anyui::ComboBox::new();
    smtp_sec.set_position(160, y);
    smtp_sec.set_size(220, 26);
    smtp_sec.set_items("TLS|STARTTLS|None");
    smtp_sec.set_selected_index(Some(1));
    page_review.add(&smtp_sec);

    let footer = anyui::View::new();
    footer.set_position(0, 462);
    footer.set_size(580, 56);
    footer.set_color(colors.window_bg);
    root.add(&footer);

    let btn_back = anyui::Button::new("Back");
    btn_back.set_position(230, 10);
    btn_back.set_size(100, 32);
    btn_back.set_visible(false);
    footer.add(&btn_back);

    let btn_test = anyui::Button::new(t("Test Connection"));
    btn_test.set_position(340, 10);
    btn_test.set_size(120, 32);
    btn_test.set_visible(false);
    footer.add(&btn_test);

    let btn_next = anyui::Button::new("Continue");
    btn_next.set_position(470, 10);
    btn_next.set_size(110, 32);
    footer.add(&btn_next);

    setup_win.add(&root);

    let initial_provider = if let Some(provider) = preset { provider } else if let Some(idx) = editing_index {
        let a = app();
        match a.config.accounts[idx].incoming_protocol {
            IncomingProtocol::Ews => AccountProvider::ExchangeEws,
            IncomingProtocol::Graph => AccountProvider::MicrosoftGraph,
            _ => detect_provider(&a.config.accounts[idx].email),
        }
    } else {
        AccountProvider::Gmail
    };
    provider_list.set_selected_index(provider_to_index(initial_provider));
    update_provider_copy(
        initial_provider,
        &provider_card_title,
        &provider_card_subtitle,
        &provider_card_note,
    );
    login_note.set_text(provider_heading(initial_provider).2);
    btn_oauth.set_visible(oauth_provider_for(initial_provider).is_some());
    if initial_provider == AccountProvider::MicrosoftGraph {
        btn_oauth.set_text(t("Sign in with Microsoft"));
        lbl_pass.set_visible(false);
        pass_field.set_visible(false);
        lbl_user.set_visible(false);
        user_field.set_visible(false);
    }

    if let Some(idx) = editing_index {
        let a = app();
        let acc = &a.config.accounts[idx];
        name_field.set_text(&acc.display_name);
        email_field.set_text(&acc.email);
        user_field.set_text(&acc.incoming_user);
        pass_field.set_text(&acc.incoming_pass);
        in_host.set_text(&acc.incoming_host);
        in_port.set_text(&format!("{}", acc.incoming_port));
        in_sec.set_selected_index(Some(security_to_index(acc.incoming_security)));
        proto_combo.set_selected_index(Some(protocol_to_index(acc.incoming_protocol)));
        smtp_host.set_text(&acc.smtp_host);
        smtp_port.set_text(&format!("{}", acc.smtp_port));
        smtp_sec.set_selected_index(Some(security_to_index(acc.smtp_security)));
    }

    let step = Rc::new(Cell::new(u32::from(preset.is_some())));

    provider_list.on_selection_changed({
        let lbl_pass = lbl_pass.clone();
        let pass_field = pass_field.clone();
        let lbl_user = lbl_user.clone();
        let user_field = user_field.clone();
        let provider_card_title = provider_card_title.clone();
        let provider_card_subtitle = provider_card_subtitle.clone();
        let provider_card_note = provider_card_note.clone();
        let login_note = login_note.clone();
        let btn_oauth = btn_oauth.clone();
        move |_| {
            let provider = provider_from_selector(&provider_list);
            btn_oauth.set_visible(oauth_provider_for(provider).is_some());
            let graph = provider == AccountProvider::MicrosoftGraph;
            btn_oauth.set_text(if graph { "Sign in with Microsoft" } else { "Sign in with browser" });
            lbl_pass.set_visible(!graph);
            pass_field.set_visible(!graph);
            lbl_user.set_visible(!graph);
            user_field.set_visible(!graph);
            update_provider_copy(
                provider,
                &provider_card_title,
                &provider_card_subtitle,
                &provider_card_note,
            );
            login_note.set_text(provider_heading(provider).2);
        }
    });

    email_field.on_text_changed({
        let user_field = user_field.clone();
        move |_| {
            let email = get_widget_text(&email_field);
            if !email.is_empty() && get_widget_text(&user_field).is_empty() {
                user_field.set_text(&email);
            }
        }
    });

    btn_oauth.on_click({
        let dialog = setup_win.clone();
        let provider_list = provider_list.clone();
        let email_field = email_field.clone();
        move |_| {
            if provider_from_selector(&provider_list) == AccountProvider::MicrosoftGraph && editing_index.is_none() {
                dialog.destroy();
                internet::manage();
                return;
            }
            let email = get_widget_text(&email_field);
            if email.is_empty() {
                anyui::MessageBox::show(
                    anyui::MessageBoxType::Warning,
                    "Please enter an email address before signing in.",
                    Some("OK"),
                );
                return;
            }
            let Some(provider) = oauth_provider_for(provider_from_selector(&provider_list)) else {
                return;
            };
            match oauth::start_login(provider, &email) {
                Ok(()) => set_status(anyos_std::i18n::t("Waiting for the browser sign-in...")),
                Err(e) => anyui::MessageBox::show(anyui::MessageBoxType::Alert, &e, Some("OK")),
            }
        }
    });

    btn_import.on_click(|_| {
        import_accounts();
    });

    btn_export.on_click(|_| {
        export_accounts();
    });

    btn_back.on_click({
        let page_provider = page_provider.clone();
        let page_login = page_login.clone();
        let page_review = page_review.clone();
        let btn_back = btn_back.clone();
        let btn_next = btn_next.clone();
        let btn_test = btn_test.clone();
        let step = step.clone();
        move |_| {
            let current = step.get();
            if current > 0 {
                let next = current - 1;
                step.set(next);
                update_wizard_step(
                    next,
                    &page_provider,
                    &page_login,
                    &page_review,
                    &btn_back,
                    &btn_next,
                    &btn_test,
                );
            }
        }
    });

    btn_next.on_click({
        let page_provider = page_provider.clone();
        let page_login = page_login.clone();
        let page_review = page_review.clone();
        let btn_back = btn_back.clone();
        let btn_next = btn_next.clone();
        let btn_test = btn_test.clone();
        let step = step.clone();
        let provider_list = provider_list.clone();
        let email_field = email_field.clone();
        let user_field = user_field.clone();
        let proto_combo = proto_combo.clone();
        let in_host = in_host.clone();
        let in_port = in_port.clone();
        let in_sec = in_sec.clone();
        let smtp_host = smtp_host.clone();
        let smtp_port = smtp_port.clone();
        let smtp_sec = smtp_sec.clone();
        let name_field = name_field.clone();
        let pass_field = pass_field.clone();
        move |_| match step.get() {
            0 => {
                step.set(1);
                update_wizard_step(
                    1,
                    &page_provider,
                    &page_login,
                    &page_review,
                    &btn_back,
                    &btn_next,
                    &btn_test,
                );
                email_field.focus();
            }
            1 => {
                let email = get_widget_text(&email_field);
                if email.is_empty() {
                    anyui::MessageBox::show(
                        anyui::MessageBoxType::Warning,
                        "Please enter an email address before continuing.",
                        Some("OK"),
                    );
                    return;
                }
                let provider = provider_from_selector(&provider_list);
                let force_defaults = editing_index.is_none();
                apply_provider_defaults_to_form(
                    provider,
                    &email,
                    &proto_combo,
                    &in_host,
                    &in_port,
                    &in_sec,
                    &smtp_host,
                    &smtp_port,
                    &smtp_sec,
                    force_defaults,
                );
                // Custom provider: ask the domain (autoconfig / ISP database /
                // common host names) for the real server settings.
                if provider == AccountProvider::Custom && editing_index.is_none() {
                    set_status(anyos_std::i18n::t("Looking up server settings..."));
                    match autodiscover::discover(&email) {
                        Some(d) => {
                            proto_combo.set_selected_index(Some(protocol_to_index(d.protocol)));
                            in_host.set_text(&d.in_host);
                            in_port.set_text(&format!("{}", d.in_port));
                            in_sec.set_selected_index(Some(security_to_index(d.in_security)));
                            smtp_host.set_text(&d.smtp_host);
                            smtp_port.set_text(&format!("{}", d.smtp_port));
                            smtp_sec.set_selected_index(Some(security_to_index(d.smtp_security)));
                            user_field.set_text(&d.in_user);
                            set_status(&format!(
                                "{} ({})",
                                anyos_std::i18n::t("Server settings found"),
                                d.source
                            ));
                        }
                        None => set_status(anyos_std::i18n::t(
                            "No server settings found. Please enter them manually.",
                        )),
                    }
                }
                if get_widget_text(&name_field).is_empty() {
                    let local_part = email.split('@').next().unwrap_or("");
                    if !local_part.is_empty() {
                        name_field.set_text(local_part);
                    }
                }
                if get_widget_text(&pass_field).is_empty() && oauth_provider_for(provider).is_none() {
                    set_status("Enter your password, then test and save the account.");
                }
                step.set(2);
                update_wizard_step(
                    2,
                    &page_provider,
                    &page_login,
                    &page_review,
                    &btn_back,
                    &btn_next,
                    &btn_test,
                );
            }
            _ => {
                let acc = build_account_from_form(
                    &name_field,
                    &email_field,
                    &user_field,
                    &pass_field,
                    &proto_combo,
                    &in_host,
                    &in_port,
                    &in_sec,
                    &smtp_host,
                    &smtp_port,
                    &smtp_sec,
                );
                if acc.email.is_empty() {
                    anyui::MessageBox::show(
                        anyui::MessageBoxType::Warning,
                        "Please complete the email address before saving.",
                        Some("OK"),
                    );
                    return;
                }
                let a = app();
                let mut acc = acc;
                if let Some(ci) = convert {
                    // Keep the id so all stored mail stays with the account.
                    match a.config.accounts.get(ci) {
                        Some(old) => acc.id = old.id.clone(),
                        None => return,
                    }
                }
                if let Some(i) = convert.or(editing_index) {
                    if a.config.accounts.get(i).map(|a| &a.id) != editing_id.as_ref() {
                        set_status(anyos_std::i18n::t("Accounts changed. Reopen account settings."));
                        return;
                    }
                }
                let target_idx = convert.or(editing_index).or_else(|| {
                    a.config
                        .accounts
                        .iter()
                        .position(|existing| existing.id == acc.id)
                });
                // A storage-only account changes type only through "Convert".
                if convert.is_none()
                    && target_idx.and_then(|i| a.config.accounts.get(i)).map(|x| x.is_local()).unwrap_or(false)
                {
                    set_status(anyos_std::i18n::t("Use \"Convert to IMAP account\" to connect a local account."));
                    return;
                }
                let is_new_account = target_idx.is_none() || convert.is_some();
                if target_idx.and_then(|idx| a.config.accounts.get(idx))
                    .is_some_and(Account::credentials_unavailable)
                {
                    set_status(anyos_std::i18n::t("Some credentials could not be loaded. Reopen anyMail before editing this account."));
                    return;
                }
                let previous = a.current_account;
                let old_account = target_idx.map(|idx| a.config.accounts[idx].clone());
                if let Some(idx) = target_idx {
                    a.config.accounts[idx] = acc.clone();
                    a.current_account = idx;
                } else {
                    a.config.accounts.push(acc.clone());
                    a.current_account = a.config.accounts.len().saturating_sub(1);
                }
                a.config.active_account = a.current_account;
                if a.config.try_save().is_none() {
                    if let Some(old) = old_account {
                        a.config.accounts[a.current_account] = old;
                    } else {
                        a.config.accounts.pop();
                    }
                    a.current_account = previous;
                    a.config.active_account = previous;
                    set_status(anyos_std::i18n::t("Could not save accounts. Check the keyring and try again."));
                    return;
                }
                a.current_folder = String::from("INBOX");
                maildir::ensure_dirs(&a.base_dir, &acc.id);
                populate_folder_tree();
                load_folder_messages();
                if is_new_account {
                    on_get_mail();
                }
                set_status(anyos_std::i18n::t("Account saved"));
                anyui::MessageBox::show(
                    anyui::MessageBoxType::Info,
                    anyos_std::i18n::t("Account saved successfully."),
                    Some("OK"),
                );
            }
        }
    });

    btn_test.on_click({
        let name_field = name_field.clone();
        let email_field = email_field.clone();
        let user_field = user_field.clone();
        let pass_field = pass_field.clone();
        let proto_combo = proto_combo.clone();
        let in_host = in_host.clone();
        let in_port = in_port.clone();
        let in_sec = in_sec.clone();
        let smtp_host = smtp_host.clone();
        let smtp_port = smtp_port.clone();
        let smtp_sec = smtp_sec.clone();
        move |_| {
            let acc = build_account_from_form(
                &name_field,
                &email_field,
                &user_field,
                &pass_field,
                &proto_combo,
                &in_host,
                &in_port,
                &in_sec,
                &smtp_host,
                &smtp_port,
                &smtp_sec,
            );
            set_status(&format!(
                "Testing {} and {} ...",
                acc.incoming_host,
                if acc.smtp_host.is_empty() {
                    "outgoing server"
                } else {
                    &acc.smtp_host
                }
            ));
            match test_account_settings(&acc) {
                Ok(()) => {
                    applog::info(&acc.email, "Connection test successful");
                    set_status(anyos_std::i18n::t("Connection test successful!"));
                    anyui::MessageBox::show(
                        anyui::MessageBoxType::Info,
                        "Incoming and outgoing login look good.",
                        Some("OK"),
                    );
                }
                Err(err) => {
                    applog::error(&acc.email, &format!("Connection test failed: {}", err));
                    set_status(&format!("Connection failed: {}", err));
                    anyui::MessageBox::show(anyui::MessageBoxType::Alert, &err, Some("OK"));
                }
            }
        }
    });

    update_wizard_step(
        step.get(),
        &page_provider,
        &page_login,
        &page_review,
        &btn_back,
        &btn_next,
        &btn_test,
    );
    setup_win.on_close(|_| {});
}

// ═══════════════════════════════════════════════════════════════════════════
// Account Export / Import
// ═══════════════════════════════════════════════════════════════════════════

fn export_accounts() {
    if let Some(path) = anyui::FileDialog::save_file("anymail-accounts.json") {
        let a = app();
        a.config.save_to_path(&path);
        set_status(&format!(
            "{}: {}",
            anyos_std::i18n::t("Accounts exported to"),
            path
        ));
        anyui::MessageBox::show(
            anyui::MessageBoxType::Info,
            anyos_std::i18n::t("Accounts exported successfully."),
            Some("OK"),
        );
    }
}

fn import_accounts() {
    if let Some(path) = anyui::FileDialog::open_file() {
        let imported = MailConfig::load_from_path(&path);
        if imported.accounts.is_empty() {
            anyui::MessageBox::show(
                anyui::MessageBoxType::Warning,
                &format!(
                    "{}\n{}: {}",
                    anyos_std::i18n::t("No accounts found in the selected file."),
                    anyos_std::i18n::t("Path"),
                    path
                ),
                Some("OK"),
            );
            return;
        }

        // Show import dialog with Merge / Replace options
        let t = anyos_std::i18n::t;
        let import_win = anyui::Window::new(t("Import Accounts"), -1, -1, 400, 180);
        let colors = tc();
        import_win.set_color(colors.window_bg);

        let panel = anyui::View::new();
        panel.set_dock(anyui::DOCK_FILL);
        panel.set_color(colors.window_bg);
        panel.set_padding(16, 16, 16, 16);

        let info = anyui::Label::new(&format!(
            "{}: {} {}",
            t("Found"),
            imported.accounts.len(),
            t("accounts")
        ));
        info.set_position(16, 16);
        info.set_size(360, 24);
        info.set_text_color(colors.text);
        panel.add(&info);

        let question = anyui::Label::new(t("Merge with existing or replace all?"));
        question.set_position(16, 48);
        question.set_size(360, 24);
        question.set_text_color(colors.text_secondary);
        panel.add(&question);

        let btn_merge = style::Pill::new(&panel, 80, 90, 100, 30, t("Merge"), style::Kind::Primary);

        let btn_replace = style::Pill::new(&panel, 200, 90, 100, 30, t("Replace All"), style::Kind::Danger);

        import_win.add(&panel);

        // Clone imported config for closures
        let imported_accounts = imported.accounts.clone();
        let imported_check = imported.check_on_startup;

        let imported_accounts2 = imported_accounts.clone();

        btn_merge.on_click(move |_| {
            let a = app();
            for acc in &imported_accounts {
                if !a
                    .config
                    .accounts
                    .iter()
                    .any(|existing| existing.id == acc.id)
                {
                    a.config.accounts.push(acc.clone());
                    maildir::ensure_dirs(&a.base_dir, &acc.id);
                }
            }
            a.config.save();
            populate_folder_tree();
            set_status(anyos_std::i18n::t("Accounts imported (merged)"));
            anyui::MessageBox::show(
                anyui::MessageBoxType::Info,
                &format!(
                    "{}\n{}",
                    anyos_std::i18n::t("Accounts merged successfully."),
                    anyos_std::i18n::t("Edit account settings to add missing passwords.")
                ),
                Some("OK"),
            );
        });

        btn_replace.on_click(move |_| {
            let a = app();
            a.config.accounts = imported_accounts2.clone();
            a.config.check_on_startup = imported_check;
            for acc in &a.config.accounts {
                maildir::ensure_dirs(&a.base_dir, &acc.id);
            }
            a.config.save();
            populate_folder_tree();
            set_status(anyos_std::i18n::t("Accounts imported (replaced)"));
            anyui::MessageBox::show(
                anyui::MessageBoxType::Info,
                &format!(
                    "{}\n{}",
                    anyos_std::i18n::t("All accounts replaced successfully."),
                    anyos_std::i18n::t("Edit account settings to add missing passwords.")
                ),
                Some("OK"),
            );
        });

        import_win.on_close(|_| {});
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Contacts Dialog
// ═══════════════════════════════════════════════════════════════════════════

/// Plans and executes all enabled filter rules on every watched folder.
pub(crate) fn run_filters_now() {
    let a = app();
    let rules = rules::store::load(&a.base_dir);
    let known: Vec<(usize, String)> = a.folders.iter().map(|f| (f.account_idx, f.folder_name.clone())).collect();
    let rep = rules::apply::run_all(&a.base_dir, &rules, &a.config.accounts, &known);
    reload_after_filters(&rules::apply::summary(&rep));
}

/// Refresh the current folder after filters changed the store.
pub(crate) fn reload_after_filters(status: &str) {
    if rules::apply::FOLDERS_DIRTY.swap(false, core::sync::atomic::Ordering::AcqRel) {
        populate_folder_tree();
    }
    load_folder_messages();
    set_status(status);
}

/// Opens an SMTP session for `account` (EHLO, STARTTLS and AUTH done).
pub(crate) fn connect_smtp_client(account: &Account) -> Result<SmtpClient, String> {
    let r = connect_smtp_client_inner(account);
    match &r {
        Ok(_) => applog::info(&account.email, &format!("SMTP connected to {}:{}", account.smtp_host, account.smtp_port)),
        Err(e) => applog::error(&account.email, &format!("SMTP connection to {}:{} failed: {}", account.smtp_host, account.smtp_port, e)),
    }
    r
}

fn connect_smtp_client_inner(account: &Account) -> Result<SmtpClient, String> {
    let mut smtp = SmtpClient::new();
    smtp.connect(&account.smtp_host, account.smtp_port, account.smtp_use_tls())
        .map_err(|e| format!("{}", e))?;
    let domain = crate::mail::rfc2822::domain_of(&account.email);
    smtp.ehlo(domain).map_err(|e| format!("{}", e))?;
    if account.smtp_use_starttls() {
        smtp.starttls().map_err(|e| format!("{}", e))?;
        let _ = smtp.ehlo(domain);
    }
    let user = if account.smtp_user.is_empty() { &account.incoming_user } else { &account.smtp_user };
    let pass = if account.smtp_pass.is_empty() { &account.incoming_pass } else { &account.smtp_pass };
    let auth = if account.is_oauth() {
        oauth::smtp_login(&mut smtp, account, user)
    } else if smtp.has_capability("AUTH PLAIN") {
        smtp.auth_plain(user, pass).map_err(|e| format!("{}", e))
    } else {
        smtp.auth_login(user, pass).map_err(|e| format!("{}", e))
    };
    if let Err(e) = auth {
        smtp.quit();
        return Err(e);
    }
    Ok(smtp)
}

/// Context menu: new filter prefilled from the selected message.
fn create_filter_from_selected() {
    use rules::engine::*;
    let a = app();
    let Some(idx) = a.selected_msg_idx else { return };
    let Some(msg) = a.messages.get(idx).cloned() else { return };
    let Some(account) = a.config.accounts.get(a.current_account).cloned() else { return };
    let mut rule = Rule::new(&format!("{} {}", anyos_std::i18n::t("Filter:"), msg.from.display_short()));
    rule.account = account.id.clone();
    if a.current_folder != "INBOX" {
        rule.folder = a.current_folder.clone();
    }
    // Mailing lists are better identified by List-Id than by sender.
    let list_id = maildir::load_message(&maildir::message_path(&a.base_dir, &account.id, &a.current_folder, msg.uid))
        .and_then(|raw| parse_headers(&raw).into_iter().find(|(n, _)| n == "list-id"))
        .map(|(_, v)| v);
    rule.cond.children.push(Node::Leaf(match list_id {
        Some(v) => Leaf { field: Field::Header, arg: String::from("List-Id"), op: Op::Equals, value: v, negate: false },
        None => Leaf { field: Field::From, arg: String::new(), op: Op::Equals, value: msg.from.address.clone(), negate: false },
    }));
    rules::dialog::open_with(Some(rule));
}

/// Dialog: create a storage-only account and folders in it.
fn open_local_storage() {
    let t = anyos_std::i18n::t;
    let win = anyui::Window::new(t("Local Storage"), -1, -1, 440, 250);
    let colors = tc();
    win.set_color(colors.window_bg);
    win.set_modal(&app().win);
    let p = anyui::View::new();
    p.set_dock(anyui::DOCK_FILL);
    p.set_color(colors.window_bg);
    win.add(&p);
    let hint = anyui::Label::new(t("A local account only stores mail on this computer. It never connects to a server."));
    hint.set_position(12, 8);
    hint.set_size(416, 36);
    hint.set_text_color(colors.text_secondary);
    p.add(&hint);

    let l1 = anyui::Label::new(&format!("{}:", t("New local account")));
    l1.set_position(12, 54);
    l1.set_size(130, 20);
    l1.set_text_color(colors.text_secondary);
    p.add(&l1);
    let name = anyui::TextField::new();
    name.set_position(146, 52);
    name.set_size(180, 24);
    p.add(&name);
    let b_acc = style::Pill::new(&p, 334, 50, 90, 28, t("Create"), style::Kind::Primary);

    let l2 = anyui::Label::new(&format!("{}:", t("New folder in")));
    l2.set_position(12, 100);
    l2.set_size(130, 20);
    l2.set_text_color(colors.text_secondary);
    p.add(&l2);
    let combo = anyui::ComboBox::new();
    combo.set_position(146, 98);
    combo.set_size(180, 24);
    p.add(&combo);
    let folder = anyui::TextField::new();
    folder.set_placeholder(t("Folder name"));
    folder.set_position(146, 130);
    folder.set_size(180, 24);
    p.add(&folder);
    let b_fold = style::Pill::new(&p, 334, 128, 90, 28, t("Create"), style::Kind::Primary);
    let msg = anyui::Label::new("");
    msg.set_position(12, 176);
    msg.set_size(416, 20);
    msg.set_text_color(colors.text_secondary);
    p.add(&msg);

    fn refresh(combo: &anyui::ComboBox) {
        let mut items = String::new();
        for acc in app().config.accounts.iter().filter(|a| a.is_local()) {
            if !items.is_empty() {
                items.push('|');
            }
            items.push_str(acc.label());
        }
        combo.set_items(&items);
        combo.set_selected_index(if items.is_empty() { None } else { Some(0) });
    }
    refresh(&combo);

    b_acc.on_click(move |_| {
        let n = get_field_text(&name);
        let n = n.trim();
        if !storage::local::valid_folder_name(n) {
            msg.set_text(anyos_std::i18n::t("Enter a valid name."));
            return;
        }
        let a = app();
        let acc = storage::local::new_account(n);
        if a.config.accounts.iter().any(|x| x.id == acc.id) {
            msg.set_text(anyos_std::i18n::t("This name is already in use."));
            return;
        }
        a.config.accounts.push(acc.clone());
        a.config.save();
        maildir::ensure_dirs(&a.base_dir, &acc.id);
        populate_folder_tree();
        name.set_text("");
        refresh(&combo);
        msg.set_text(anyos_std::i18n::t("Local account created."));
    });
    b_fold.on_click(move |_| {
        let a = app();
        let locals: Vec<String> = a.config.accounts.iter().filter(|x| x.is_local()).map(|x| x.id.clone()).collect();
        let Some(id) = combo.selected_index().and_then(|i| locals.get(i as usize)).cloned() else {
            msg.set_text(anyos_std::i18n::t("Create a local account first."));
            return;
        };
        let n = get_field_text(&folder);
        if storage::local::add_folder(&a.base_dir, &id, n.trim()) {
            populate_folder_tree();
            folder.set_text("");
            msg.set_text(anyos_std::i18n::t("Folder created."));
        } else {
            msg.set_text(anyos_std::i18n::t("Invalid or existing folder name."));
        }
    });
    win.on_close(|_| {});
}

fn open_contacts() {
    let t = anyos_std::i18n::t;
    app().address_book.refresh();
    let contacts_win = anyui::Window::new(t("Address Book"), -1, -1, 600, 400);
    let colors = tc();
    contacts_win.set_color(colors.window_bg);

    let toolbar = anyui::Toolbar::new();
    toolbar.set_dock(anyui::DOCK_TOP);
    toolbar.set_size(600, 46);
    toolbar.set_color(colors.toolbar_bg);
    toolbar.set_padding(12, 4, 12, 4);
    let btn_add = toolbar.add_icon_button("");
    btn_add.set_size(34, 34);
    btn_add.set_system_icon("user-plus", IconType::Outline, colors.text, 24);
    btn_add.set_tooltip(t("Add Contact"));

    let btn_del = toolbar.add_icon_button("");
    btn_del.set_size(34, 34);
    btn_del.set_system_icon("user-minus", IconType::Outline, colors.text, 24);
    btn_del.set_tooltip(t("Delete"));

    contacts_win.add(&toolbar);

    let grid = anyui::DataGrid::new(600, 350);
    grid.set_dock(anyui::DOCK_FILL);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("Name")).width(200),
        anyui::ColumnDef::new(t("Email")).width(250),
        anyui::ColumnDef::new(t("Group")).width(100),
    ]);
    grid.set_color(colors.editor_bg);
    grid.set_text_color(colors.text);
    contacts_win.add(&grid);

    // Populate
    let a = app();
    let contacts = &a.address_book.contacts;
    grid.set_row_count(contacts.len() as u32);
    for (i, c) in contacts.iter().enumerate() {
        grid.set_cell(i as u32, 0, &c.name);
        grid.set_cell(i as u32, 1, &c.email);
        grid.set_cell(i as u32, 2, &c.group);
    }

    btn_add.on_click(move |_| {
        // Simple add contact dialog
        let add_win = anyui::Window::new(anyos_std::i18n::t("Add Contact"), -1, -1, 350, 200);
        let colors = tc();
        add_win.set_color(colors.window_bg);
        let panel = anyui::View::new();
        panel.set_dock(anyui::DOCK_FILL);
        panel.set_color(colors.window_bg);
        panel.set_padding(16, 16, 16, 16);

        let t = anyos_std::i18n::t;
        let name_lbl = anyui::Label::new(&format!("{}:", t("Name")));
        name_lbl.set_position(8, 8);
        name_lbl.set_size(60, 20);
        name_lbl.set_text_color(colors.text_secondary);
        panel.add(&name_lbl);
        let name_f = anyui::TextField::new();
        name_f.set_position(70, 8);
        name_f.set_size(260, 22);
        panel.add(&name_f);

        let email_lbl = anyui::Label::new(&format!("{}:", t("Email")));
        email_lbl.set_position(8, 38);
        email_lbl.set_size(60, 20);
        email_lbl.set_text_color(colors.text_secondary);
        panel.add(&email_lbl);
        let email_f = anyui::TextField::new();
        email_f.set_position(70, 38);
        email_f.set_size(260, 22);
        panel.add(&email_f);

        let save_btn = style::Pill::new(&panel, 70, 80, 100, 28, t("Save"), style::Kind::Primary);

        add_win.add(&panel);

        save_btn.on_click(move |_| {
            let name = get_field_text(&name_f);
            let email = get_field_text(&email_f);
            if !email.is_empty() {
                let contact = Contact::new(&name, &email);
                let a = app();
                a.address_book.add(contact);
                a.address_book.save();

                // Refresh the grid
                let contacts = &a.address_book.contacts;
                grid.set_row_count(contacts.len() as u32);
                for (i, c) in contacts.iter().enumerate() {
                    grid.set_cell(i as u32, 0, &c.name);
                    grid.set_cell(i as u32, 1, &c.email);
                    grid.set_cell(i as u32, 2, &c.group);
                }
            }
        });

        add_win.on_close(|_| {});
    });

    btn_del.on_click(move |_| {
        let row = grid.selected_row() as usize;
        let a = app();
        if row < a.address_book.contacts.len() {
            let email = a.address_book.contacts[row].email.clone();
            a.address_book.remove(&email);
            a.address_book.save();

            let contacts = &a.address_book.contacts;
            grid.set_row_count(contacts.len() as u32);
            for (i, c) in contacts.iter().enumerate() {
                grid.set_cell(i as u32, 0, &c.name);
                grid.set_cell(i as u32, 1, &c.email);
                grid.set_cell(i as u32, 2, &c.group);
            }
        }
    });

    contacts_win.on_close(|_| {});
}

// ═══════════════════════════════════════════════════════════════════════════
// Utility functions
// ═══════════════════════════════════════════════════════════════════════════

fn get_field_text(field: &anyui::Control) -> String {
    let mut buf = [0u8; 1024];
    let len = field.get_text(&mut buf);
    String::from(core::str::from_utf8(&buf[..len as usize]).unwrap_or(""))
}

fn format_to_list(addrs: &[EmailAddress]) -> String {
    let mut s = String::new();
    for (i, a) in addrs.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(a.display_short());
    }
    if s.is_empty() {
        s.push_str(anyos_std::i18n::t("(none)"));
    }
    s
}

fn to_lower(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'A' && c <= 'Z' {
            r.push((c as u8 + 32) as char);
        } else {
            r.push(c);
        }
    }
    r
}

fn to_upper(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'a' && c <= 'z' {
            r.push((c as u8 - 32) as char);
        } else {
            r.push(c);
        }
    }
    r
}
