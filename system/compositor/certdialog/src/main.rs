//! Asks whether a server may be trusted although its certificate was refused,
//! started by `libtls::ask`, or whether an authority may confirm servers,
//! started by Settings. Ends with 0 only if the user agrees.
#![no_std]
#![no_main]

anyos_std::entry!(main);

use alloc::{string::String, vec::Vec};
use core::cell::Cell;
use anyos_std::i18n::{self, t, tf};
use anyos_std::{fs, ipc, process, timezone};
use libanyui_client as ui;
use libkeyring::{Error, Keyring};
use ui::Widget;

mod request;
use request::{Problem, Request};

/// Named pipe, open while a dialog is on the screen.
const LOCK_PIPE: &str = "_certdialog_lock";
const HOUR: i64 = 3600;

const DIALOG_W: u32 = 564;
const PAD: i32 = 26;
const INNER: u32 = DIALOG_W - 2 * PAD as u32;
const SIGN: u32 = 76;
/// The text stands right of the symbol.
const TEXT_X: i32 = PAD + SIGN as i32 + 20;
const TEXT_W: u32 = DIALOG_W - TEXT_X as u32 - PAD as u32;
const ROW_H: i32 = 30;
const CAPTION_W: u32 = 126;
const BTN_H: u32 = 32;
const GAP: i32 = 10;

fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    let len = process::getargs(&mut buf);
    let args = buf.get(..len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
    let subject = match request::authority(args) {
        Some(path) => read(path).map(Subject::Authority),
        None => request::parse(args).map(Subject::Server),
    };
    let Some(subject) = subject else {
        anyos_std::println!("[certdialog] unusable arguments");
        process::exit(UNREADABLE);
    };

    // One question at a time. The one before may already have answered this one.
    let mut waited = false;
    let lock = loop {
        let other = ipc::pipe_open(LOCK_PIPE);
        if other == 0 || other == u32::MAX {
            break ipc::pipe_create(LOCK_PIPE);
        }
        waited = true;
        process::sleep(200);
    };
    if let (true, Subject::Server(request)) = (waited, &subject) {
        if trusted(request) {
            finish(lock, true);
        }
    }
    if !ui::init() {
        finish(lock, false);
    }
    i18n::init();
    show(subject, lock);
    ui::run();
    finish(lock, false);
}

/// Exit code for arguments or files that are not a question.
const UNREADABLE: u32 = 2;
/// A certificate has a few kilobytes. Larger files are something else.
const MAX_FILE: u32 = 64 * 1024;

struct Authority {
    name: String,
    sha256: String,
    from: i64,
    until: i64,
    der: Vec<u8>,
}

enum Subject {
    Server(Request),
    Authority(Authority),
}

/// The file is read once, so what the user sees is what gets stored.
fn read(path: &str) -> Option<Authority> {
    let mut stat = [0u32; 7];
    if fs::stat(path, &mut stat) != 0 || stat[1] > MAX_FILE {
        return None;
    }
    let found = libtls::authority(&fs::read_to_vec(path).ok()?)?;
    Some(Authority {
        name: request::harmless(&found.name),
        sha256: found.sha256.to_ascii_lowercase(),
        from: found.from as i64,
        until: found.to as i64,
        der: found.der,
    })
}

fn trusted(request: &Request) -> bool {
    let list = Keyring::connect().and_then(|mut keyring| keyring.trusted_certificates());
    list.is_ok_and(|list| {
        list.iter().any(|entry| {
            entry.host == request.host
                && entry.sha256.eq_ignore_ascii_case(&request.sha256)
                && (entry.until == 0 || entry.until > timezone::now_utc())
        })
    })
}

fn finish(lock: u32, trust: bool) -> ! {
    if lock != 0 && lock != u32::MAX {
        ipc::pipe_close(lock);
    }
    process::exit(!trust as u32);
}

fn day(seconds: i64) -> String {
    i18n::date(&timezone::local(seconds))
}

fn reason(request: &Request) -> String {
    match request.problem {
        Problem::Expired => tf("The certificate of this server expired on {}.", &[&day(request.until)]),
        Problem::NotYetValid => tf(
            "The certificate of this server is not valid until {}. Check whether the date of this computer is right.",
            &[&day(request.from)],
        ),
        Problem::WrongName => t("The certificate of this server belongs to a different server name.").into(),
        Problem::UnknownIssuer => t("anyOS does not know who issued the certificate of this server.").into(),
        Problem::SelfSigned => {
            t("This server issued its certificate itself. Nobody else has confirmed it.").into()
        }
    }
}

/// Breaks a text at its spaces, like the label itself does.
fn lines(text: &str, font: u16, size: u16) -> u32 {
    let mut count = 1;
    let mut line = String::new();
    for word in text.split(' ') {
        let longer = if line.is_empty() { String::from(word) } else { alloc::format!("{line} {word}") };
        if line.is_empty() || ui::measure_text(&longer, font, size).0 <= TEXT_W {
            line = longer;
        } else {
            count += 1;
            line = word.into();
        }
    }
    count
}

impl Subject {
    /// Question, reason and advice.
    fn texts(&self) -> [String; 3] {
        match self {
            Subject::Server(request) => {
                let host = request::end_of_name(&request.host, |name| ui::measure_text(name, 1, 16).0 + 24 <= TEXT_W);
                [
                    tf("anyOS cannot verify that this is really “{}”.", &[&host]),
                    reason(request),
                    t("Someone could pretend to be this server and read what you send. Trust it only if you know it, for example a device in your own network.").into(),
                ]
            }
            Subject::Authority(authority) => [
                tf("Trust “{}”?", &[&named(&authority.name)]),
                t("This authority could then confirm any server to you.").into(),
                t("Add it only if you know where the file comes from, for example from your company.").into(),
            ],
        }
    }

    fn save(&self, always: bool) -> Result<(), Error> {
        let mut keyring = Keyring::connect()?;
        match self {
            Subject::Server(request) => {
                let until = if always { 0 } else { timezone::now_utc() + HOUR };
                keyring.trust_certificate(&request.host, &request.sha256, until)
            }
            Subject::Authority(authority) => keyring.add_authority(&authority.der),
        }
    }
}

fn show(subject: Subject, lock: u32) {
    // An authority has no address to compare, so its details are always there.
    let server = matches!(subject, Subject::Server(_));
    let tc = ui::theme::colors();
    let win = ui::Window::new_with_flags(
        t("Certificate"),
        -1,
        -1,
        DIALOG_W,
        300,
        ui::WIN_FLAG_BORDERLESS
            | ui::WIN_FLAG_NOT_RESIZABLE
            | ui::WIN_FLAG_ALWAYS_ON_TOP
            | ui::WIN_FLAG_SKIP_TASKBAR
            | ui::WIN_FLAG_SHADOW,
    );
    if win.id() == u32::MAX {
        finish(lock, false);
    }
    win.set_color(tc.window_bg);

    let sign = ui::ImageView::new(SIGN, SIGN);
    sign.set_position(PAD, 24);
    let pixels = ui::dpi::scale_size(SIGN, ui::theme::get_scale_factor());
    if let Some(image) = ui::Icon::load_scaled("/System/media/icons/system/certificate.ico", pixels) {
        sign.set_pixels(&image.pixels, image.width, image.height);
    }
    win.add(&sign);

    let [question, reason, advice] = subject.texts();
    let mut y = 28;
    for (text, size, font, color, space) in [
        (question, 16, 1, tc.text, 10),
        (reason, 13, 0, tc.text, 8),
        (advice, 13, 0, tc.text_secondary, 16),
    ] {
        let h = lines(&text, font, size) * (size as u32 * 4 / 3) + 6;
        let label = ui::Label::new(&text);
        label.set_position(TEXT_X, y);
        label.set_size(TEXT_W, h);
        label.set_font_size(size as u32);
        label.set_font(font as u32);
        label.set_text_color(color);
        win.add(&label);
        y += h as i32 + space;
    }
    let always = ui::Checkbox::new(t("Always trust this server"));
    always.set_position(TEXT_X, y);
    always.set_size(TEXT_W, 24);
    always.set_visible(server);
    win.add(&always);
    let below = if server { y + 24 + 22 } else { y + 6 };

    let (card, card_h) = details(&subject);
    card.set_position(PAD, below);
    card.set_visible(!server);
    win.add(&card);
    let short = if server { below } else { below + card_h as i32 + 18 };

    let buttons = ui::View::new();
    buttons.set_position(0, short);
    buttons.set_size(DIALOG_W, BTN_H + 24);
    buttons.set_color(tc.window_bg);
    win.add(&buttons);
    let button = |text, x: i32, w: i32| {
        let button = ui::Button::new(t(text));
        button.set_position(x, 0);
        button.set_size(w as u32, BTN_H);
        buttons.add(&button);
        button
    };
    let right = DIALOG_W as i32 - PAD;
    let more = button("Show certificate", PAD, 164);
    more.set_visible(server);
    let label = if server { "Trust for 1 hour" } else { "Trust" };
    let trust = button(label, right - 112 - GAP - 150, 150);
    let cancel = button("Cancel", right - 112, 112);
    ui::form::primary(&cancel);
    let low = short as u32 + BTN_H + 24;
    win.resize(DIALOG_W, low);

    let open = Cell::new(false);
    more.on_click(move |_| {
        let show = !open.get();
        open.set(show);
        let extra = if show { card_h + 18 } else { 0 };
        more.set_text(t(if show { "Hide certificate" } else { "Show certificate" }));
        card.set_visible(show);
        buttons.set_position(0, short + extra as i32);
        win.resize(DIALOG_W, low + extra);
    });
    always.on_checked_changed(move |e| {
        trust.set_text(t(if e.checked { "Always trust" } else { "Trust for 1 hour" }));
    });

    trust.on_click(move |_| {
        match subject.save(always.get_state() != 0) {
            Ok(()) => finish(lock, true),
            Err(error) => {
                anyos_std::println!("[certdialog] cannot save: {:?}", error);
                let text = t(if server {
                    "Your decision could not be saved. The server stays blocked."
                } else {
                    "Your decision could not be saved. Nothing was changed."
                });
                ui::MessageBox::show(ui::MessageBoxType::Warning, text, None);
            }
        }
    });
    cancel.on_click(move |_| finish(lock, false));
    win.on_key_down(move |key| {
        if key.keycode == ui::KEY_ESCAPE {
            finish(lock, false);
        }
    });
    win.on_close(move |_| finish(lock, false));
    // Enter must never trust by accident.
    cancel.focus();
}

fn row_height(lines: i32) -> i32 {
    ROW_H + (lines - 1) * 18
}

fn named(text: &str) -> String {
    if text.is_empty() { t("Not stated").into() } else { text.into() }
}

/// What the certificate says about itself.
fn details(subject: &Subject) -> (ui::Card, u32) {
    let tc = ui::theme::colors();
    let valid = |from, until| ("Valid", tf("{} to {}", &[&day(from), &day(until)]), 1);
    let print = |sha256: &str| ("Fingerprint", request::fingerprint(sha256), 2);
    let rows = match subject {
        Subject::Server(request) => alloc::vec![
            ("Issued to", named(&request.owner), 1),
            ("Issued by", named(&request.issuer), 1),
            valid(request.from, request.until),
            print(&request.sha256),
        ],
        Subject::Authority(authority) => {
            alloc::vec![valid(authority.from, authority.until), print(&authority.sha256)]
        }
    };
    let card = ui::Card::new();
    let height = rows.iter().map(|row| row.2).map(row_height).sum::<i32>() + 10;
    card.set_size(INNER, height as u32);
    let mut y = 4;
    for (caption, value, count) in &rows {
        let value_font = if *count > 1 { 4 } else { 0 };
        for (text, x, w, h, font, color) in [
            (t(caption), 16, CAPTION_W, 16, 0, tc.text_secondary),
            (value.as_str(), 16 + CAPTION_W as i32, INNER - CAPTION_W - 32, *count as u32 * 18, value_font, tc.text),
        ] {
            let label = ui::Label::new(text);
            label.set_position(x, y + 7);
            label.set_size(w, h);
            label.set_font_size(12);
            label.set_font(font);
            label.set_text_color(color);
            card.add(&label);
        }
        y += row_height(*count);
    }
    (card, height as u32)
}
