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
// Each seed owns its own index. Reopening an older account must never
// substitute unrelated messages under the same cached IMAP UIDs.
const EXAMPLES_DE: &str = "examples-de-v1";
const EXAMPLES_EN: &str = "examples-en-v1";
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
fn start_server(id: &str) {
    if server_answers() {
        crate::applog::info("", "Test mail server already running on 127.0.0.1:143");
        return;
    }
    let args = match id {
        EXAMPLES_DE => "testmaild --examples-de",
        EXAMPLES_EN => "testmaild --examples-en",
        _ => "testmaild",
    };
    let tid = anyos_std::process::spawn(SERVER, args);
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
    if let Some(account) = config.accounts.iter().find(|a| a.email == EMAIL) {
        start_server(&account.id);
    }
}

fn create_account() {
    let a = crate::app();
    if !a.config.accounts.iter().any(|x| x.email == EMAIL) {
        let mut acc = Account::new();
        acc.id = String::from(if anyos_std::i18n::lang() == "de" { EXAMPLES_DE } else { EXAMPLES_EN });
        acc.display_name = String::from("Alex");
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
    ensure_server(&a.config);
    crate::populate_folder_tree();
    crate::set_status(anyos_std::i18n::t("Test account test@anyos created"));
    crate::start_sync(None);
}

/// Direct routes into the account wizard. The local sample is opt-in.
pub(crate) fn welcome() {
    use crate::state::AccountProvider;
    let t = anyos_std::i18n::t;
    let tc = crate::tc();
    let win = anyui::Window::new_with_flags(t("Add Account"), -1, -1, 564, 404,
        anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_NO_MINIMIZE | anyui::WIN_FLAG_NO_MAXIMIZE);
    win.set_color(tc.window_bg);
    win.keep_above(&crate::app().win);

    let brand = style::rounded(58, 58, 17, tc.accent);
    brand.set_position(28, 26);
    win.add(&brand);
    let glyph = anyui::ImageView::new(36, 36);
    glyph.set_system_icon("mail", anyui::IconType::Outline, 0xffffffff, 36);
    glyph.set_position(39, 37);
    win.add(&glyph);
    win.add(&style::text(t("Welcome to anyMail"), 104, 26, 420, 23, tc.text, true));
    win.add(&style::text(t("Choose a mailbox to get started."), 105, 58, 420, 14, tc.text_secondary, false));

    let providers = [
        ("microsoft", "Microsoft 365", "Exchange Online with Microsoft Entra", Some(AccountProvider::MicrosoftGraph)),
        ("exchange", "Exchange Server", "Connect to your organization with EWS", Some(AccountProvider::ExchangeEws)),
        ("gmail", "Gmail", "Google and Google Workspace", Some(AccountProvider::Gmail)),
        ("other", "Other accounts", "iCloud, Outlook, IMAP and POP3", None),
    ];
    for (i,(icon,title,note,provider)) in providers.into_iter().enumerate() {
        let y = 106 + i as i32 * 60;
        let row = style::rounded(508, 56, 12, tc.card_bg);
        row.set_position(28, y);
        win.add(&row);
        let glyph = anyui::ImageView::new(28, 28);
        let size = anyui::dpi::scale_size(28, anyui::theme::get_scale_factor());
        let path = alloc::format!("/System/media/icons/providers/{}.ico", icon);
        if let Some(ic) = anyui::Icon::load_scaled(&path, size) {
            glyph.set_pixels(&ic.pixels, ic.width, ic.height);
        }
        glyph.set_position(44, y + 14);
        win.add(&glyph);
        win.add(&style::text(t(title), 88, y + 9, 400, 15, tc.text, true));
        win.add(&style::text(t(note), 88, y + 30, 400, 12, tc.text_secondary, false));
        win.add(&style::text("›", 504, y + 15, 20, 20, tc.text_secondary, false));
        let hit = style::text("", 28, y, 508, 12, tc.text, false);
        hit.set_size(508, 56);
        let source = win.clone();
        hit.on_click(move |_| {
            source.destroy();
            if provider == Some(AccountProvider::MicrosoftGraph) {
                crate::internet::manage();
            } else {
                crate::open_account_dialog(true, false, None, provider);
            }
        });
        win.add(&hit);
    }
    if anyos_std::process::getuid() == 0 && !schema().read_bool(OFFERED).unwrap_or(false) {
        let demo = style::text(t("Explore with a local sample inbox"), 34, 358, 312, 13, tc.accent, false);
        let source = win.clone();
        demo.on_click(move |_| {
            source.destroy();
            mark_offered();
            if crate::app().config.accounts.is_empty() { create_account(); }
        });
        win.add(&demo);
    }
    let later = style::Pill::new(&win, 424, 354, 112, 30, t("Not now"), style::Kind::Secondary);
    later.on_click({ let source = win.clone(); move |_| source.destroy() });
    win.on_close(|_| {});
}
