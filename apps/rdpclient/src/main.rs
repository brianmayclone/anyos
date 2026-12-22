#![no_std]
#![no_main]

use alloc::{string::String, vec, vec::Vec};
use anyos_std::process::Thread;
use core::sync::atomic::Ordering;
use libanyui_client as ui;
use session::{shared, STOP};
use ui::Widget;
mod credssp;
mod session;
mod wire;
anyos_std::entry!(main);

struct App {
    fields: [ui::TextField; 4],
    pages: [ui::View; 3],
    digest: [ui::Label; 2],
    warning: ui::Label,
    pending: Option<[u8; 32]>,
    heading: ui::Label,
    subtitle: ui::Label,
    back: ui::Button,
    login: bool,
    status: ui::Label,
    button: ui::Button,
    task: Option<Thread>,
    viewer: Option<ui::Window>,
    screen: Option<ui::Canvas>,
    size: (u32, u32),
    bounds: (u32, u32),
    held: Vec<u8>,
    mouse: Option<[u16; 4]>,
}
anyos_std::global_app_state!(App);

fn text(field: &ui::TextField) -> String {
    let mut buf = [0; 1024];
    let len = field.get_text(&mut buf) as usize;
    let s = buf
        .get(..len)
        .and_then(|b| core::str::from_utf8(b).ok())
        .unwrap_or("")
        .into();
    wire::wipe(&mut buf);
    s
}
fn page(login: bool) {
    let a = app();
    if a.task.is_some() {
        return;
    }
    a.pages[2].set_visible(false);
    a.login = login;
    a.pages[0].set_visible(!login);
    a.pages[1].set_visible(login);
    a.heading.set_text(if login {
        anyos_std::i18n::t("Sign In")
    } else {
        anyos_std::i18n::t("Choose a Computer")
    });
    a.back.set_visible(login);
    a.status.set_text("");
    if login {
        a.subtitle.set_text(&text(&a.fields[0]));
        a.button.set_text(anyos_std::i18n::t("Connect"));
        a.fields[2].focus();
    } else {
        a.fields[3].set_text("");

        a.subtitle
            .set_text(anyos_std::i18n::t("Connect to a remote computer"));
        a.button.set_text(anyos_std::i18n::t("Continue"));
        a.fields[0].focus();
    }
}

fn endpoint(a: &App) -> String {
    alloc::format!(
        "{}:{}",
        text(&a.fields[0]).trim().to_ascii_lowercase(),
        text(&a.fields[1]).parse::<u16>().unwrap_or(3389)
    )
}
fn restore_login(a: &mut App) {
    a.pending = None;
    a.pages[2].set_visible(false);
    a.pages[1].set_visible(true);
    a.heading.set_text(anyos_std::i18n::t("Sign In"));
    a.subtitle.set_text(&endpoint(a));
    a.back.set_text(anyos_std::i18n::t("Back"));
    a.back.set_enabled(false);
    a.button.set_text(anyos_std::i18n::t("Cancel"));
}
// keyringd scopes records to the calling application and user. Run requests
// from the application thread, not from an anonymous worker thread.
fn trust_id(a: &App) -> String {
    use sha2::{Digest, Sha256};
    let mut name = String::from("rdp/");
    for b in Sha256::digest(endpoint(a).as_bytes()) {
        use core::fmt::Write;
        let _ = write!(name, "{b:02x}");
    }
    name
}
fn certificate(pin: [u8; 32]) {
    let saved = libkeyring::Keyring::connect().and_then(|mut k| k.load(&trust_id(app())));
    let changed = match saved {
        Ok(v) if v == pin => {
            shared(|m| m.approved = true);
            return;
        }
        Ok(_) => true,
        Err(libkeyring::Error::NotFound) => false,
        Err(_) => {
            shared(|m| m.error = Some(anyos_std::i18n::t("Keyring not available.")));
            STOP.store(true, Ordering::Release);
            return;
        }
    };
    let a = app();
    let host = endpoint(a);
    a.pending = Some(pin);
    a.heading.set_text(if changed {
        anyos_std::i18n::t("Certificate Changed")
    } else {
        anyos_std::i18n::t("Trust This Computer?")
    });
    a.subtitle.set_text(&host);
    a.warning.set_text(if changed {
        anyos_std::i18n::t("Warning! The fingerprint has changed.")
    } else {
        anyos_std::i18n::t("The identity is not confirmed yet.")
    });
    a.pages[1].set_visible(false);
    a.pages[2].set_visible(true);
    for (line, bytes) in a.digest.iter().zip(pin.chunks_exact(16)) {
        let mut value = String::new();
        for group in bytes.chunks_exact(2) {
            use core::fmt::Write;
            let _ = write!(value, "{:02X}{:02X}  ", group[0], group[1]);
        }
        line.set_text(&value);
    }
    a.status
        .set_text(anyos_std::i18n::t("Only confirm if the fingerprint is correct."));
    a.back.set_enabled(true);
    a.back.set_text(anyos_std::i18n::t("Cancel"));
    a.button.set_text(anyos_std::i18n::t("Trust"));
    a.back.focus();
}
fn start() {
    let a = app();
    if let Some(pin) = a.pending.take() {
        let id = trust_id(a);
        let saved = libkeyring::Keyring::connect().and_then(|mut k| {
            k.store(&id, &pin)?;
            k.load(&id)
        });
        if saved.as_deref() != Ok(&pin[..]) {
            shared(|m| m.error = Some(anyos_std::i18n::t("The certificate could not be saved.")));
            STOP.store(true, Ordering::Release);
            return;
        }
        restore_login(a);
        a.status.set_text(anyos_std::i18n::t("Connecting…"));
        shared(|m| m.approved = true);
        return;
    }
    if a.task.is_some() {
        STOP.store(true, Ordering::Release);
        a.status.set_text(anyos_std::i18n::t("Disconnecting…"));
        return;
    }
    let [host, port, user, password] = &a.fields;
    let Some(port) = text(port).parse::<u16>().ok().filter(|n| *n > 0) else {
        a.status.set_text(anyos_std::i18n::t("Enter a port from 1 to 65535."));
        return;
    };
    let host = String::from(text(host).trim());
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        a.status.set_text(anyos_std::i18n::t("Check the computer name or IPv4 address."));
        return;
    }
    if !a.login {
        page(true);
        return;
    }
    let (sw, sh) = ui::screen_size();
    a.bounds = (
        (sw.saturating_sub(64) & !3).clamp(320, 1920),
        (sh.saturating_sub(160) & !3).clamp(200, 1080),
    );
    let job = session::Job {
        bounds: a.bounds,
        host,
        port,
        user: text(user),
        password: text(password),
    };
    if job.user.is_empty() || job.password.is_empty() {
        a.status.set_text(anyos_std::i18n::t("Enter account and password."));
        return;
    }
    STOP.store(false, Ordering::Release);
    shared(|m| {
        *m = session::Mailbox {
            job: Some(job),
            ..Default::default()
        }
    });
    match Thread::spawn_with_stack(session::worker, 512 * 1024, "Remote Desktop") {
        Ok(t) => {
            a.task = Some(t);
            a.back.set_enabled(false);
            password.set_text("");
            for f in &a.fields {
                f.set_enabled(false);
            }
            a.button.set_text(anyos_std::i18n::t("Cancel"));
            a.status.set_text(anyos_std::i18n::t("Connecting…"));
        }
        Err(_) => {
            shared(|m| m.job = None);
            a.status
                .set_text(anyos_std::i18n::t("The connection could not be started."));
        }
    }
}

fn send(event: [u16; 4]) {
    shared(|m| {
        if event[0] == 0x8001
            && event[1] == 0x800
            && m.input.last().is_some_and(|p| p[..2] == event[..2])
        {
            *m.input.last_mut().unwrap() = event;
        } else if m.input.len() < 1024 {
            m.input.push(event);
        } else {
            STOP.store(true, Ordering::Release);
        }
    });
}
// Do not distort the remote desktop or upscale small remote displays.
fn viewport(w: u32, h: u32, (mw, mh): (u32, u32)) -> (u32, u32) {
    if w <= mw && h <= mh {
        (w, h)
    } else if w * mh >= h * mw {
        (mw, (h * mw / w).max(1))
    } else {
        ((w * mh / h).max(1), mh)
    }
}

fn mouse(x: i32, y: i32, flags: u16) {
    let a = app();
    let (w, h) = a.size;
    if w == 0 || h == 0 {
        return;
    }
    let (vw, vh) = viewport(w, h, a.bounds);
    let mut event = [
        0x8001,
        flags,
        ((x.max(0) as u32 * w / vw).min(w - 1)) as u16,
        ((y.max(0) as u32 * h / vh).min(h - 1)) as u16,
    ];
    if flags & 0x8000 != 0 {
        event[1] &= !0x8000;
        a.mouse = Some(event);
        event[1] = flags;
    } else if flags != 0x800 {
        a.mouse = None;
    }
    send(event);
}
fn scan(code: u32) -> Option<u8> {
    Some(match code {
        ui::KEY_ENTER => 0x1c,
        ui::KEY_BACKSPACE => 0x0e,
        ui::KEY_TAB => 0x0f,
        ui::KEY_ESCAPE => 0x01,
        ui::KEY_SPACE => 0x39,
        ui::KEY_UP => 0xc8,
        ui::KEY_DOWN => 0xd0,
        ui::KEY_LEFT => 0xcb,
        ui::KEY_RIGHT => 0xcd,
        ui::KEY_DELETE => 0xd3,
        ui::KEY_HOME => 0xc7,
        ui::KEY_END => 0xcf,
        ui::KEY_PAGE_UP => 0xc9,
        ui::KEY_PAGE_DOWN => 0xd1,
        ui::KEY_F1..=ui::KEY_F10 => (code - ui::KEY_F1 + 0x3b) as u8,
        ui::KEY_F11 => 0x57,
        ui::KEY_F12 => 0x58,
        1..=0x7f => code as u8,
        _ => return None,
    })
}
fn key(code: u8, down: bool) {
    let ext = if code & 128 != 0 { 256 } else { 0 };
    send([
        4,
        ext | if down { 0 } else { 0x8000 },
        (code & 127) as u16,
        0,
    ]);
}
fn display(frame: session::Frame) {
    let a = app();
    let (vw, vh) = viewport(frame.w as u32, frame.h as u32, a.bounds);
    if a.viewer.is_none() {
        let win = ui::Window::new_with_flags(
            anyos_std::i18n::t("Remote Desktop"),
            -1,
            -1,
            vw,
            vh,
            ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
        );
        let screen = ui::Canvas::new(vw, vh);
        win.add(&screen);
        screen.set_console_input();
        screen.on_mouse_move(|x, y| mouse(x, y, 0x800));
        screen.on_mouse_down(|x, y, b| mouse(x, y, if b == 3 { 0xa000 } else { 0x9000 }));
        screen.on_mouse_up(|x, y, b| mouse(x, y, if b == 3 { 0x2000 } else { 0x1000 }));
        screen.on_mouse_leave(|_| {
            if let Some(e) = app().mouse.take() {
                send(e);
            }
        });
        // Send physical keys. Windows consoles can ignore Unicode VK_PACKET input.
        win.on_key_down(|e| {
            if let Some(s) = scan(e.keycode) {
                if !app().held.contains(&s) {
                    app().held.push(s);
                }
                key(s, true);
            }
        });
        win.on_key_up(|e| {
            if let Some(s) = scan(e.keycode) {
                app().held.retain(|c| *c != s);
                key(s, false);
            }
        });
        win.on_blur(|_| {
            for s in app().held.drain(..) {
                key(s, false);
            }
            if let Some(e) = app().mouse.take() {
                send(e);
            }
        });
        win.on_close(|_| {
            STOP.store(true, Ordering::Release);
            app().viewer = None;
            app().screen = None;
        });
        screen.focus();
        a.status.set_text(if frame.kerberos {
            anyos_std::i18n::t("Connected · Kerberos · TLS")
        } else {
            anyos_std::i18n::t("Connected · TLS")
        });
        a.button.set_text(anyos_std::i18n::t("Disconnect"));
        a.viewer = Some(win);
        a.screen = Some(screen);
    }
    a.size = (frame.w as u32, frame.h as u32);
    let screen = a.screen.as_ref().unwrap();
    let (vw, vh) = (vw as usize, vh as usize);
    if (vw, vh) == (frame.w, frame.h) {
        screen.copy_pixels_from(&frame.pixels);
        return;
    }
    let mut scaled = vec![0; vw * vh];
    for y in 0..vh {
        let start = (y * frame.h / vh) * frame.w;
        for x in 0..vw {
            scaled[y * vw + x] = frame.pixels[start + x * frame.w / vw];
        }
    }
    screen.copy_pixels_from(&scaled);
}
fn poll() {
    let Some(task) = app().task.as_mut() else {
        return;
    };
    if task.try_join().is_some() {
        let a = app();
        a.task = None;
        restore_login(a);
        a.back.set_enabled(true);
        let error = shared(|m| core::mem::take(m).error).map(anyos_std::i18n::t);
        if let Some(w) = a.viewer.take() {
            w.destroy();
        }
        a.screen = None;
        a.held.clear();
        a.mouse = None;
        for f in &a.fields {
            f.set_enabled(true);
        }
        a.status.set_text(if STOP.load(Ordering::Acquire) {
            error.unwrap_or(anyos_std::i18n::t("Disconnected"))
        } else {
            error.unwrap_or(anyos_std::i18n::t("Connection closed"))
        });
        a.button.set_text(anyos_std::i18n::t("Connect"));
    } else if !STOP.load(Ordering::Acquire) {
        if let Some(pin) = shared(|m| m.certificate.take()) {
            certificate(pin);
        }
        if let Some(frame) = shared(|m| m.latest.take()) {
            display(frame);
        }
    }
}
fn label(
    parent: &ui::Container,
    s: &str,
    x: i32,
    y: i32,
    w: u32,
    size: u32,
    color: u32,
    bold: bool,
) -> ui::Label {
    let l = ui::Label::new(s);
    l.set_position(x, y);
    l.set_size(w, size + 10);
    l.set_font_size(size);
    l.set_text_color(color);
    if bold {
        l.set_font(1);
    }
    parent.add(&l);
    l
}
fn field(parent: &ui::View, name: &str, hint: &str, x: i32, y: i32, w: u32) -> ui::TextField {
    label(parent, name, x, y, w, 13, ui::theme::colors().text, true);
    let f = ui::TextField::new();
    f.set_position(x, y + 24);
    f.set_size(w, 34);
    f.set_placeholder(hint);
    parent.add(&f);
    f
}

fn main() {
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();
    let win = ui::Window::new_with_flags(
        anyos_std::i18n::t("Remote Desktop"),
        -1,
        -1,
        504,
        350,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let tc = ui::theme::colors();
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    panel.set_color(tc.window_bg);
    win.add(&panel);
    let icon = ui::ImageView::new(60, 60);
    icon.load_ico("/Applications/Remote Desktop.app/Icon.ico", 64);
    icon.set_position(26, 22);
    panel.add(&icon);
    let heading = label(&panel, "", 102, 24, 370, 22, tc.text, true);
    let subtitle = label(&panel, "", 102, 55, 370, 14, tc.text_secondary, false);

    let pages = [ui::View::new(), ui::View::new(), ui::View::new()];
    for view in &pages {
        view.set_position(30, 104);
        view.set_size(444, 164);
        view.set_color(tc.window_bg);
        panel.add(view);
    }
    let host = field(&pages[0], "Computer", anyos_std::i18n::t("Name or IPv4 address"), 0, 6, 444);
    host.set_max_length(253);
    let advanced = ui::View::new();
    advanced.set_position(0, 82);
    advanced.set_size(444, 70);
    advanced.set_color(tc.window_bg);
    advanced.set_visible(false);
    pages[0].add(&advanced);
    let port = field(&advanced, "Port", "3389", 344, 0, 100);
    port.set_text("3389");
    port.set_max_length(5);
    let hint = ui::Card::new();
    hint.set_position(0, 82);
    hint.set_size(444, 68);
    if let Some(i) = ui::Icon::system("settings", ui::IconType::Outline, tc.accent, 21) {
        let symbol = ui::ImageView::new(21, 21);
        symbol.set_position(14, 22);
        symbol.set_pixels(&i.pixels, 21, 21);
        hint.add(&symbol);
    }
    label(&hint, anyos_std::i18n::t("On the target device"), 48, 9, 355, 13, tc.text, true);
    label(
        &hint,
        anyos_std::i18n::t("Turn on Remote Desktop in Settings."),
        48,
        33,
        388,
        13,
        tc.text_secondary,
        false,
    );
    pages[0].add(&hint);
    let options = label(&pages[0], anyos_std::i18n::t("Change port"), 344, 3, 100, 13, tc.accent, false);
    options.set_text_align(ui::TEXT_ALIGN_RIGHT);
    label(&advanced, anyos_std::i18n::t("Connection port"), 0, 10, 295, 14, tc.text, true);
    label(
        &advanced,
        anyos_std::i18n::t("The default port is 3389."),
        0,
        34,
        295,
        13,
        tc.text_secondary,
        false,
    );
    let p = port.clone();
    let opt = options.clone();
    let mut expanded = false;
    options.on_click(move |_| {
        expanded = !expanded;
        hint.set_visible(!expanded);
        advanced.set_visible(expanded);
        let caption = if expanded {
            String::from(anyos_std::i18n::t("Done"))
        } else {
            alloc::format!("Port {}", text(&p))
        };
        opt.set_text(&caption);
        if expanded {
            p.focus();
            p.select_all();
        }
    });
    let user = field(&pages[1], anyos_std::i18n::t("Account"), anyos_std::i18n::t("User name or user@domain"), 0, 0, 444);
    let pass = field(&pages[1], anyos_std::i18n::t("Password"), anyos_std::i18n::t("Password"), 0, 78, 444);
    pass.set_password_mode(true);
    let warning = label(&pages[2], "", 0, 0, 444, 15, tc.text, true);
    label(
        &pages[2],
        anyos_std::i18n::t("Server certificate fingerprint (SHA-256)"),
        0,
        38,
        444,
        13,
        tc.text_secondary,
        false,
    );
    let digest = [76, 104].map(|y| label(&pages[2], "", 0, y, 444, 14, tc.text, true));
    let status = label(&panel, "", 30, 266, 444, 13, tc.text_secondary, false);
    let back = ui::Button::new(anyos_std::i18n::t("Back"));
    back.set_position(30, 294);
    back.set_size(105, 34);
    panel.add(&back);
    let button = ui::Button::new(anyos_std::i18n::t("Continue"));
    button.set_color(tc.accent);
    button.set_position(332, 294);
    button.set_size(142, 34);
    panel.add(&button);
    back.on_click(|_| {
        if app().pending.is_some() {
            STOP.store(true, Ordering::Release);
            restore_login(app());
            app().status.set_text(anyos_std::i18n::t("Disconnecting…"));
        } else {
            page(false);
        }
    });
    button.on_click(|_| start());
    host.on_submit(|_| start());
    port.on_submit(|_| start());
    user.on_submit(|_| app().fields[3].focus());
    pass.on_submit(|_| {
        if app().task.is_none() {
            start()
        }
    });
    unsafe {
        APP = Some(App {
            fields: [host, port, user, pass],
            digest,
            warning,
            pending: None,
            heading,
            subtitle,
            pages,
            back,
            login: false,
            status,
            button,
            task: None,
            viewer: None,
            screen: None,
            size: (0, 0),
            bounds: (0, 0),
            held: Vec::new(),
            mouse: None,
        });
    }
    page(false);
    win.on_close(|_| {
        STOP.store(true, Ordering::Release);
        ui::quit();
    });
    ui::set_timer(33, poll);
    ui::run();
}
