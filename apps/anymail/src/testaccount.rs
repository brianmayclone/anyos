// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Test account `test@anyos` backed by the local `testmaild` server.
//!
//! On the first start as the system administrator (uid 0) anyMail offers to
//! create this account so it can be tested without entering any settings.

use anyos_std::String;
use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::storage::account::{Account, IncomingProtocol, Security};
use crate::storage::{maildir, schema::schema};
use crate::ui::style;

const EMAIL: &str = "test@anyos";
const SERVER: &str = "/System/bin/testmaild";
const OFFERED: &str = "state/test_account_offered";

fn mark_offered() {
    let _ = schema().write_bool(OFFERED, true);
}

const LOG_PATH: &str = "/tmp/testmaild.log";

fn read_server_log() -> String {
    let fd = anyos_std::fs::open(LOG_PATH, 0);
    if fd == u32::MAX {
        return String::from("(no /tmp/testmaild.log: the server never ran)");
    }
    let mut buf = [0u8; 1500];
    let n = anyos_std::fs::read(fd, &mut buf);
    anyos_std::fs::close(fd);
    if n == u32::MAX || n == 0 {
        return String::from("(empty server log)");
    }
    String::from_utf8_lossy(&buf[..n as usize]).into_owned()
}

fn server_answers() -> bool {
    let sock = anyos_std::net::tcp_connect(&[127, 0, 0, 1], 143, 400);
    if sock == u32::MAX {
        return false;
    }
    anyos_std::net::tcp_close(sock);
    true
}

/// Start the test mail server (detached) and wait until the IMAP port
/// answers. Problems are written to the anyMail log. A second instance exits
/// at once because the ports are already taken.
pub(crate) fn start_server() {
    if server_answers() {
        crate::applog::info("", "Test mail server already running on 127.0.0.1:143");
        return;
    }
    let tid = anyos_std::process::spawn(SERVER, "testmaild");
    if tid == u32::MAX {
        crate::applog::error("", "Could not start /System/bin/testmaild (spawn failed)");
        return;
    }
    anyos_std::process::detach(tid);
    for _ in 0..20 {
        anyos_std::process::sleep(150);
        if server_answers() {
            crate::applog::info("", "Test mail server started (IMAP 127.0.0.1:143, SMTP :25)");
            return;
        }
    }
    let status = anyos_std::process::try_waitpid(tid);
    let state = if status == anyos_std::process::STILL_RUNNING {
        String::from("still running but not listening")
    } else {
        alloc::format!("exited with status {}", status)
    };
    crate::applog::error(
        "",
        &alloc::format!("Test mail server (tid {}) does not answer on port 143: {}. Server log: {}", tid, state, read_server_log().replace('\n', " | ")),
    );
}

/// Make sure the server runs when the test account exists. Must be called
/// before the first mail check so the ports are open by then.
pub(crate) fn ensure_server(config: &crate::storage::account::MailConfig) {
    if config.accounts.iter().any(|a| a.email == EMAIL) {
        start_server();
    }
}

fn create_account() {
    let a = crate::app();
    if !a.config.accounts.iter().any(|x| x.email == EMAIL) {
        let mut acc = Account::new();
        acc.id = Account::generate_id(EMAIL);
        acc.display_name = String::from("Test User");
        acc.email = String::from(EMAIL);
        acc.incoming_protocol = IncomingProtocol::Imap;
        acc.incoming_host = String::from("127.0.0.1");
        acc.incoming_port = 143;
        acc.incoming_security = Security::None;
        acc.incoming_user = String::from(EMAIL);
        acc.incoming_pass = String::from("test");
        acc.smtp_host = String::from("127.0.0.1");
        acc.smtp_port = 25;
        acc.smtp_security = Security::None;
        acc.smtp_user = String::from(EMAIL);
        acc.smtp_pass = String::from("test");
        maildir::ensure_dirs(&a.base_dir, &acc.id);
        a.config.accounts.push(acc);
        a.config.active_account = a.config.accounts.len() - 1;
        a.current_account = a.config.active_account;
        a.config.save();
    }
    start_server();
    crate::populate_folder_tree();
    crate::set_status("Test account test@anyos created");
    crate::start_sync(None);
}

/// Offer the test account on the first start as administrator.
/// Returns true if the dialog was shown (the caller skips the normal wizard).
pub(crate) fn offer_on_first_run() -> bool {
    if anyos_std::process::getuid() != 0 || schema().read_bool(OFFERED).unwrap_or(false) {
        return false;
    }
    let colors = crate::tc();
    let win = anyui::Window::new("anyMail", -1, -1, 460, 190);
    win.set_color(colors.window_bg);

    let msg = anyui::Label::new("Create the test account test@anyos?");
    msg.set_position(20, 20);
    msg.set_size(420, 24);
    msg.set_text_color(colors.text);
    win.add(&msg);

    let note = anyui::Label::new(
        "It uses the local test mail server (IMAP/SMTP on 127.0.0.1) with two sample mails. Every mail you send is answered automatically.",
    );
    note.set_position(20, 52);
    note.set_size(420, 60);
    note.set_text_color(colors.text_secondary);
    win.add(&note);

    let no = style::Pill::new(&win, 190, 130, 120, 32, "No, thanks", style::Kind::Secondary);
    let yes = style::Pill::new(&win, 320, 130, 120, 32, "Create", style::Kind::Primary);

    no.on_click({
        let win = win.clone();
        move |_| {
            mark_offered();
            win.destroy();
            if crate::app().config.accounts.is_empty() {
                crate::open_account_setup(true);
            }
        }
    });
    yes.on_click({
        let win = win.clone();
        move |_| {
            mark_offered();
            win.destroy();
            create_account();
        }
    });
    win.on_close(|_| {});
    true
}
