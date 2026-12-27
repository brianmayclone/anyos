//! Window that installs an APK opened in the Finder.
extern crate alloc;
use crate::apps::{self, Checked, Prepared};
use alloc::rc::Rc;
use anyos_std::i18n::{t, tf};
use anyos_std::{format, fs, process, String};
use libanyui_client as ui;
use core::cell::RefCell;
use ui::Widget;

/// The staged app. Closing the window in any way discards it.
type Staged = Rc<RefCell<Option<Prepared>>>;

const WIDTH: u32 = 460;
const HEIGHT: u32 = 330;

fn label(v: &ui::View, text: &str, x: i32, y: i32, w: u32, size: u32, color: u32) -> ui::Label {
    let l = ui::Label::new(text);
    l.set_position(x, y);
    l.set_size(w, size + 10);
    l.set_color(0);
    l.set_font_size(size);
    l.set_text_color(color);
    v.add(&l);
    l
}

/// Buttons count from the right edge.
fn button(v: &ui::View, text: &str, place: i32, primary: bool, click: impl FnMut(&ui::ClickEvent) + 'static) {
    let b = ui::Button::new(t(text));
    b.set_size(116, 34);
    b.set_position(WIDTH as i32 - 24 - 116 - place * 126, HEIGHT as i32 - 54);
    if primary {
        b.set_color(ui::theme::colors().accent);
    }
    b.on_click(click);
    v.add(&b);
}

enum Art<'a> {
    App(&'a [u8]),
    Symbol(&'a str, u32),
}

/// Picture, title and one line of explanation. The title may be the name of an app.
fn page(v: &ui::View, art: Art, title: &str, detail: &str) {
    let c = ui::theme::colors();
    v.clear();
    let picture = ui::ImageView::new(64, 64);
    picture.set_position(24, 24);
    match art {
        Art::App(bytes) => {
            let pixels: anyos_std::Vec<u32> =
                bytes.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect();
            picture.set_scale_mode(ui::SCALE_FIT);
            picture.set_pixels(&pixels, 128, 128);
        }
        Art::Symbol(name, color) => {
            if let Some(i) = ui::steps::symbol(name, color) {
                picture.set_scale_mode(ui::SCALE_FIT);
                picture.set_pixels(&i.pixels, i.width, i.height);
            }
        }
    }
    v.add(&picture);
    label(v, title, 108, 28, WIDTH - 132, 20, c.text).set_font(1);
    label(v, t(detail), 108, 60, WIDTH - 132, 13, c.text_secondary);
}

/// Longer text below the header, translated and broken at spaces.
fn paragraph(v: &ui::View, text: &str, mut y: i32, color: u32) {
    let mut line = String::new();
    for word in t(text).split(' ').chain([""]) {
        if word.is_empty() || line.chars().count() + word.chars().count() > 58 {
            label(v, &line, 24, y, WIDTH - 48, 13, color);
            y += 22;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
}

fn failure(v: &ui::View, reason: &str) {
    anyos_std::println!("AXE_LOCAL_STOP {}", reason);
    let c = ui::theme::colors();
    page(v, Art::Symbol("alert-triangle", c.warning), t("Not installed"), "This app cannot be installed.");
    paragraph(v, reason, 124, c.text);
    button(v, "Close", 0, true, |_| ui::quit());
}

/// Say why an app did not start or has ended. A message box would need a
/// window of this program, and at this point there may be none.
pub fn stopped(id: &str, reason: &str) {
    if !ui::init() {
        return;
    }
    let title = apps::find(id).map_or_else(|| String::from(t("Android App")), |app| app.title);
    let win = ui::Window::new_with_flags(&title, -1, -1, WIDTH, HEIGHT, ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE);
    let _dock = crate::dock_icon::publish(128, 128, &crate::play::icon_pixels(true));
    let v = ui::View::new();
    v.set_dock(ui::DOCK_FILL);
    let c = ui::theme::colors();
    v.set_color(c.window_bg);
    win.add(&v);
    page(&v, Art::Symbol("alert-triangle", c.warning), &title, "This app is not running.");
    paragraph(&v, reason, 124, c.text);
    button(&v, "Close", 0, true, |_| ui::quit());
    win.on_close(|_| ui::quit());
    ui::steps::close_with_escape(&win);
    anyos_std::println!("AXE_STOPPED {}", id);
    ui::run();
}

fn megabytes(size: usize) -> String {
    let tenths = size / 104858;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

fn confirm(v: &ui::View, app: Prepared, staged: Staged) {
    let c = ui::theme::colors();
    let title = String::from(app.title());
    let update = app.previous.is_some();
    let icon = app.icon.clone();
    let picture = || match &icon {
        Some(bytes) => Art::App(bytes),
        None => Art::Symbol("package", c.accent),
    };
    page(v, picture(), &title, if update { "Update this Android app?" } else { "Install this Android app?" });
    let row = |name: &str, value: &str, y| {
        label(v, t(name), 24, y, 100, 13, c.text_secondary);
        label(v, value, 130, y, WIDTH - 154, 13, c.text);
    };
    match &app.previous {
        Some(old) if old != app.version() => row("Version", &tf("{}, installed is {}", &[&app.version(), old]), 118),
        _ => row("Version", app.version(), 118),
    }
    row("Size", &megabytes(app.size), 144);
    row("Publisher", t(if update { "Same as the installed app" } else { "Signed, not known to anyOS" }), 170);
    paragraph(
        v,
        if update { "Your data in this app is kept." } else { "Install apps only from sources you trust." },
        210,
        c.text_secondary,
    );
    anyos_std::println!("AXE_LOCAL_CONFIRM {}", app.id());
    button(v, "Cancel", 1, false, |_| {
        anyos_std::println!("AXE_LOCAL_CANCEL");
        ui::quit();
    });
    let id = String::from(app.id());
    *staged.borrow_mut() = Some(app);
    let view = v.id();
    button(v, if update { "Update" } else { "Install" }, 0, true, move |_| {
        let Some(app) = staged.borrow_mut().take() else { return };
        let v = ui::View::from_id(view);
        if let Err(reason) = apps::finish(app) {
            return failure(&v, &reason);
        }
        anyos_std::println!("AXE_LOCAL_SAVED {}", id);
        let art = icon.as_deref().map_or(Art::Symbol("circle-check", ui::theme::colors().success), Art::App);
        page(&v, art, &title, "Installed. You find it in Applications.");
        button(&v, "Done", 1, false, |_| ui::quit());
        let command = format!("axe open {id}");
        button(&v, "Open", 0, true, move |_| {
            let tid = process::spawn("/System/bin/axe", &command);
            if tid == 0 || tid == u32::MAX {
                return failure(&ui::View::from_id(view), "The app is installed, but it could not be opened.");
            }
            process::detach(tid);
            ui::quit();
        });
    });
}

fn check(path: &str) -> Result<Prepared, String> {
    let mut info = [0; 7];
    if fs::stat(path, &mut info) != 0 || info[0] != 0 {
        return Err("The file could not be read.".into());
    }
    if info[1] as usize > apps::LIMIT {
        return Err("This file is too large.".into());
    }
    let bytes = fs::read_to_vec(path).map_err(|_| "The file could not be read.")?;
    apps::prepare(Checked::from_bytes(bytes)?)
}

pub fn show(path: &str) {
    if !ui::init() {
        return;
    }
    let win = ui::Window::new_with_flags(t("Install Android App"), -1, -1, WIDTH, HEIGHT, ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE);
    let _dock = ui::Icon::load_scaled("/System/media/icons/apps/anypkg.ico", 128).and_then(|icon| {
        let bytes: anyos_std::Vec<u8> = icon.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        crate::dock_icon::publish(icon.width, icon.height, &bytes)
    });
    let v = ui::View::new();
    v.set_dock(ui::DOCK_FILL);
    v.set_color(ui::theme::colors().window_bg);
    win.add(&v);
    page(&v, Art::Symbol("shield-check", ui::theme::colors().accent), t("Checking the app"), "This takes a moment.");
    let staged = Staged::default();
    let keep = staged.clone();
    let mut input = Some(String::from(path));
    // Draw the window before the check takes its time.
    let timer = ui::set_timer(100, move || {
        if let Some(path) = input.take() {
            match check(&path) {
                Ok(app) => confirm(&v, app, keep.clone()),
                Err(message) => failure(&v, &message),
            }
        }
    });
    win.on_close(|_| ui::quit());
    ui::steps::close_with_escape(&win);
    ui::run();
    ui::kill_timer(timer);
    staged.borrow_mut().take();
}
