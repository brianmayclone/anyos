//! Servers that are trusted although their certificate was refused.
use alloc::{format, rc::Rc, string::String};
use core::cell::Cell;
use anyos_std::{i18n::{self, t, tf}, net, process::{self, Thread}, timezone};
use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as ui;
use libkeyring::Keyring;
use ui::Widget;

use crate::layout;

mod authorities;
pub use authorities::is_certificate;

/// `file` is a certificate that was opened in Finder.
pub fn build(parent: &ui::ScrollView, file: Option<&str>) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(
        &panel,
        t("Certificates"),
        t("anyOS checks the identity of every server. Here you see your exceptions."),
    );

    let roots = libtls::roots();
    let mut date = timezone::local(0);
    date.year = (roots.date / 10000) as _;
    date.month = (roots.date / 100 % 100) as _;
    date.day = (roots.date % 100) as _;
    layout::section_title(&panel, t("Certificate authorities"));
    let card = layout::build_auto_card(&panel);
    layout::build_info_row(
        &card,
        &tf("Mozilla’s list, {} authorities", &[&format!("{}", roots.len())]),
        &tf("As of {}", &[&i18n::date(&date)]),
        true,
    );
    layout::build_separator(&card);
    layout::build_info_row(
        &card,
        t("Only for Windows programs"),
        "Microsoft Root Certificate Authority 2011",
        false,
    );
    note(&panel, t("The list is updated automatically every day."));

    authorities::build(&panel, file);

    layout::section_title(&panel, t("Trusted servers"));
    let list = ui::View::new();
    list.set_dock(ui::DOCK_TOP);
    list.set_auto_size(true);
    panel.add(&list);
    fill(list);

    layout::section_title(&panel, t("Add server"));
    let card = layout::build_auto_card(&panel);
    let row = layout::build_setting_row(&card, t("Server name"), true);
    let host = field(&row, 260, "nas.local");
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, t("Port"), false);
    let port = field(&row, 110, "443");
    port.set_text("443");

    let actions = ui::View::new();
    actions.set_dock(ui::DOCK_TOP);
    actions.set_size(500, 32);
    actions.set_margin(24, 4, 24, 4);
    let add = ui::Button::new(t("Check server…"));
    add.set_dock(ui::DOCK_RIGHT);
    add.set_size(150, 32);
    actions.add(&add);
    panel.add(&actions);
    let status = note(&panel, t("Only for servers you know, for example a device in your own network."));

    let start = move || {
        let mut buf = [0u8; 300];
        let len = (host.get_text(&mut buf) as usize).min(buf.len());
        let name = core::str::from_utf8(&buf[..len]).unwrap_or("");
        let mut digits = [0u8; 16];
        let len = (port.get_text(&mut digits) as usize).min(digits.len());
        let number = core::str::from_utf8(&digits[..len]).unwrap_or("");
        match server(name, number) {
            Some((host, port)) => check(host, port, View { list, add, status }),
            None => status.set_text(t("Enter a server name and a port from 1 to 65535.")),
        }
    };
    add.on_click(move |_| start());
    host.on_submit(move |_| start());

    parent.add(&panel);
    panel.id()
}

fn field(row: &ui::View, width: u32, hint: &str) -> ui::TextField {
    let field = ui::TextField::new();
    field.set_dock(ui::DOCK_RIGHT);
    field.set_size(width, 30);
    field.set_margin(8, 7, 0, 7);
    field.set_placeholder(hint);
    row.add(&field);
    field
}

fn note(panel: &ui::View, text: &str) -> ui::Label {
    let label = ui::Label::new(text);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(500, 36);
    label.set_margin(26, 2, 24, 8);
    label.set_font_size(12);
    label.set_text_color(layout::text_dim());
    panel.add(&label);
    label
}

/// Stands for a list without entries, in one line.
fn nothing(list: &ui::View, text: &str) {
    note(list, text).set_size(500, 18);
}

/// The exceptions of this user, newest state of the keyring.
fn fill(list: ui::View) {
    list.clear();
    let entries = Keyring::connect().and_then(|mut keyring| keyring.trusted_certificates());
    let Ok(mut entries) = entries else {
        nothing(&list, t("The keyring is not available."));
        return;
    };
    let now = timezone::now_utc();
    entries.retain(|entry| entry.until == 0 || entry.until > now);
    entries.sort_by(|a, b| a.host.cmp(&b.host));
    let mut card = None;
    // Removing affects every certificate of a server, so it has one row.
    for group in entries.chunk_by(|a, b| a.host == b.host) {
        let entry = &group[0];
        let until = if group.iter().any(|entry| entry.until == 0) {
            0
        } else {
            group.iter().map(|entry| entry.until).max().unwrap_or(0)
        };
        let first = card.is_none();
        let card = card.get_or_insert_with(|| layout::build_auto_card(&list));
        if !first {
            layout::build_separator(card);
        }
        let end = if until == 0 {
            String::from(t("Always trusted"))
        } else {
            tf("Trusted until {}", &[&i18n::date_time(&timezone::local(until))])
        };
        let print = entry.sha256.get(..16).unwrap_or(&entry.sha256).to_ascii_uppercase();
        let detail = if group.len() == 1 { format!("{}  ·  {}…", end, print) } else { end };
        let host = entry.host.clone();
        removable_row(card, &entry.host, &detail, move || {
            let done = Keyring::connect().and_then(|mut keyring| keyring.forget_certificate(&host)).is_ok();
            if done {
                once(1, move || fill(list));
            }
            done
        });
    }
    if card.is_none() {
        nothing(&list, t("There are no exceptions."));
    }
}

/// Name, a quiet second line and "Remove". `remove` tells whether it worked.
/// It must not clear the list itself, because that removes the button.
fn removable_row(card: &ui::Card, name: &str, detail: &str, remove: impl Fn() -> bool + 'static) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 50);
    row.set_margin(20, 4, 20, 4);
    let button = ui::Button::new(t("Remove"));
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size(110, 30);
    button.set_margin(8, 10, 0, 10);
    button.on_click(move |_| {
        if !remove() {
            ui::show_notification(t("Settings"), t("Could not save your preference."), None, 3500);
        }
    });
    row.add(&button);
    for (text, y, size, color) in [(name, 6, 13, layout::text()), (detail, 27, 11, layout::text_dim())] {
        let label = ui::Label::new(text);
        label.set_position(0, y);
        label.set_size(400, 18);
        label.set_font_size(size);
        label.set_text_color(color);
        row.add(&label);
    }
    card.add(&row);
}

fn once(ms: u32, work: impl FnOnce() + 'static) {
    let timer = Rc::new(Cell::new(0));
    let own = timer.clone();
    let mut work = Some(work);
    timer.set(ui::set_timer(ms, move || {
        if let Some(work) = work.take() {
            ui::kill_timer(own.get());
            work();
        }
    }));
}

/// Accepts a name or an address copied from the browser.
fn server(name: &str, port: &str) -> Option<(String, u16)> {
    let name = name.trim();
    let name = name.split_once("://").map_or(name, |(_, rest)| rest);
    let name = name.split(['/', '?', '#']).next()?;
    let (name, port) = name.split_once(':').unwrap_or((name, port.trim()));
    let valid = (1..=253).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    let port = port.parse().ok().filter(|port| *port != 0)?;
    valid.then(|| (name.to_ascii_lowercase(), port))
}

// ── Asking a server for its certificate ─────────────────────────────────────

#[derive(Clone, Copy)]
struct View {
    list: ui::View,
    add: ui::Button,
    status: ui::Label,
}

const RUNNING: u32 = 1;
const UNREACHABLE: u32 = 2;
const VALID: u32 = 3;
const TRUSTED: u32 = 4;
const DECLINED: u32 = 5;
const UNUSABLE: u32 = 6;
const REVOKED: u32 = 7;
/// 0 while nothing is being checked.
static STATE: AtomicU32 = AtomicU32::new(0);
/// Written while `STATE` is 0, read by the thread only.
static mut TARGET: (String, u16) = (String::new(), 0);

fn check(host: String, port: u16, view: View) {
    if STATE.load(Ordering::SeqCst) != 0 {
        return;
    }
    unsafe { *core::ptr::addr_of_mut!(TARGET) = (host, port) };
    STATE.store(RUNNING, Ordering::SeqCst);
    match Thread::spawn_with_stack(work, 256 * 1024, "certificate") {
        Ok(thread) => core::mem::forget(thread),
        Err(_) => {
            STATE.store(0, Ordering::SeqCst);
            view.status.set_text(t("Could not reach the server."));
            return;
        }
    }
    view.add.set_enabled(false);
    view.status.set_text(t("Asking the server for its certificate…"));
    wait(view);
}

fn wait(view: View) {
    once(150, move || {
        let state = STATE.load(Ordering::SeqCst);
        if state == RUNNING {
            return wait(view);
        }
        STATE.store(0, Ordering::SeqCst);
        view.add.set_enabled(true);
        view.status.set_text(t(match state {
            VALID => "This server has a valid certificate. It needs no exception.",
            TRUSTED => "The server is trusted now.",
            DECLINED => "Nothing was changed.",
            UNUSABLE => "The certificate of this server is unusable or does not belong to it. There is no exception for this.",
            REVOKED => "The certificate of this server was revoked. There is no exception for this.",
            _ => "Could not reach the server.",
        }));
        if state == TRUSTED {
            fill(view.list);
        }
    });
}

fn work() {
    let (host, port) = unsafe { &*core::ptr::addr_of!(TARGET) };
    STATE.store(ask(host, *port), Ordering::SeqCst);
}

fn ask(host: &str, port: u16) -> u32 {
    libtls::set_transport(send, receive, process::sleep, random);
    let mut ip = [0u8; 4];
    if let Some(address) = literal(host) {
        ip = address;
    } else if net::dns(host, &mut ip) != 0 {
        return UNREACHABLE;
    }
    let socket = net::tcp_connect(&ip, port, 10_000);
    if socket == u32::MAX {
        return UNREACHABLE;
    }
    let result = libtls::connect(socket, host);
    if result > 0 {
        libtls::close(result as u32);
    }
    net::tcp_close(socket);
    match result {
        1.. => VALID,
        -9 | -10 => UNUSABLE,
        -21 => REVOKED,
        code if libtls::may_be_trusted(code) => {
            if libtls::ask(host) { TRUSTED } else { DECLINED }
        }
        _ => UNREACHABLE,
    }
}

fn literal(host: &str) -> Option<[u8; 4]> {
    let mut parts = host.split('.');
    let mut ip = [0u8; 4];
    for byte in &mut ip {
        *byte = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(ip)
}

fn send(socket: u32, data: &[u8]) -> i32 {
    // The kernel reports an error as u32::MAX, which is -1 here.
    net::tcp_send(socket, data) as i32
}

fn receive(socket: u32, data: &mut [u8]) -> i32 {
    net::tcp_recv(socket, data) as i32
}

fn random(data: &mut [u8]) -> u32 {
    anyos_std::sys::random(data) as u32
}
