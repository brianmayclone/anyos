//! Window for a disk image opened in the Finder.
//!
//! One worker thread checks, waits for the decision and copies. It keeps the
//! image to itself, because an open file belongs to the thread that opened it.
//! `NEWS` belongs to the worker while `STATE` is `BUSY` and to the user
//! interface while it is `NEWS_READY`.
use crate::install::{self, Progress, Rest};
use anyos_std::{format, i18n::{self, t}, process::{self, Thread}, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use libanyui_client as ui;
use libmxecore::{signature::Signature, App};
use ui::Widget;

const WIDTH: u32 = 480;
const HEIGHT: u32 = 360;
const STACK: usize = 512 * 1024;

const BUSY: u32 = 0;
const NEWS_READY: u32 = 1;
/// The user has seen the news and decides.
const WAITING: u32 = 2;
static STATE: AtomicU32 = AtomicU32::new(BUSY);
static PROGRESS: Progress = Progress::new();
static mut PATH: String = String::new();
static mut NEWS: Option<News> = None;

enum News {
    Checked(Vec<(App, Signature)>, u64, Rest),
    /// The applications as folders.
    Installed(Vec<String>),
    Failed(String),
}

fn publish(news: News) {
    unsafe { *core::ptr::addr_of_mut!(NEWS) = Some(news) };
    STATE.store(NEWS_READY, Release);
}

fn worker() {
    let path = unsafe { &*core::ptr::addr_of!(PATH) };
    publish(work(path).map_or_else(News::Failed, News::Installed));
}

fn work(path: &str) -> Result<Vec<String>, String> {
    let found = install::load(path, &PROGRESS)?;
    if let Some(message) = install::unsuitable(&found.apps) {
        return Err(message);
    }
    publish(News::Checked(found.apps.clone(), found.size(), found.rest.clone()));
    while STATE.load(Acquire) != BUSY {
        PROGRESS.check()?;
        process::sleep(30);
    }
    install::install_all(&found, &PROGRESS)
}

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
    let b = ui::Button::new(text);
    b.set_size(116, 34);
    b.set_position(WIDTH as i32 - 24 - 116 - place * 126, HEIGHT as i32 - 54);
    if primary {
        b.set_color(ui::theme::colors().accent);
    }
    b.on_click(click);
    v.add(&b);
}

/// Picture, title and one line of explanation.
fn page(v: &ui::View, picture: Option<ui::Icon>, title: &str, detail: &str) {
    let c = ui::theme::colors();
    v.clear();
    if let Some(icon) = picture {
        let view = ui::ImageView::new(64, 64);
        view.set_position(24, 24);
        view.set_scale_mode(ui::SCALE_FIT);
        view.set_pixels(&icon.pixels, icon.width, icon.height);
        v.add(&view);
    }
    label(v, title, 108, 28, WIDTH - 132, 20, c.text).set_font(1);
    label(v, detail, 108, 60, WIDTH - 132, 13, c.text_secondary);
}

/// Text broken at spaces. Returns the position below it.
fn paragraph(v: &ui::View, text: &str, mut y: i32, color: u32) -> i32 {
    let mut line = String::new();
    for word in text.split(' ').chain([""]) {
        if word.is_empty() || line.chars().count() + word.chars().count() > 60 {
            label(v, &line, 24, y, WIDTH - 48, 13, color);
            y += 22;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    y
}

fn symbol(name: &str, color: u32) -> Option<ui::Icon> {
    ui::steps::symbol(name, color)
}

fn picture(app: &App) -> Option<ui::Icon> {
    app.icon.as_ref().and_then(|data| ui::Icon::from_ico_bytes(data, 128))
        .or_else(|| symbol("package", ui::theme::colors().accent))
}

fn sentence(reason: &str) -> String {
    // What is behind the colon are technical words.
    let mut text = match reason.split_once(": ") {
        Some((what, why)) => anyos_std::format!("{}: {}", t(what), why),
        None => String::from(t(reason)),
    };
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    if !text.ends_with(['.', '!', '?', '…']) {
        text.push('.');
    }
    text
}

fn failure(v: &ui::View, reason: &str) {
    anyos_std::println!("MXE_IMAGE_STOP {}", reason);
    let c = ui::theme::colors();
    page(v, symbol("alert-triangle", c.warning), t("Not installed"), t("Nothing was changed."));
    paragraph(v, &sentence(reason), 124, c.text);
    button(v, t("Close"), 0, true, |_| ui::quit());
}

fn title(apps: &[(App, Signature)]) -> String {
    match apps {
        [(app, _)] => app.name.clone(),
        [(app, _), rest @ ..] => t("{} and {} more").replacen("{}", &app.name, 1).replacen("{}", &format!("{}", rest.len()), 1),
        [] => String::new(),
    }
}

fn confirm(v: &ui::View, apps: Vec<(App, Signature)>, bytes: u64, rest: Rest) {
    let c = ui::theme::colors();
    let (app, signature) = &apps[0];
    let update = install::installed(app);
    page(v, picture(app), &title(&apps), t(if update { "Replace the installed macOS app?" } else { "Install this macOS app?" }));
    let row = |name: &str, value: &str, y| {
        label(v, t(name), 24, y, 100, 13, c.text_secondary);
        label(v, value, 130, y, WIDTH - 154, 13, c.text);
    };
    let size = bytes / 100_000;
    row("Version", &app.version, 112);
    row("Size", &format!("{}.{} MB", size / 10, size % 10), 138);
    row("Made for", t(install::made_for(app)), 164);
    row("Signed by", t(&install::signer(signature)), 190);
    let y = paragraph(v, t("Install apps only from sources you trust."), 226, c.text_secondary);
    let more = match (rest.scripts, rest.files != 0) {
        (true, true) => "Scripts of the package are not run and files outside of the app are left out. Some functions may be missing.",
        (true, false) => "Scripts of the package are not run. Some functions may be missing.",
        (false, true) => "Files outside of the app are left out. Some functions may be missing.",
        (false, false) => "Not every macOS app works in anyOS yet.",
    };
    SCRIPTS.store(rest.scripts, Relaxed);
    paragraph(v, t(more), y, c.text_secondary);
    anyos_std::println!("MXE_IMAGE_CONFIRM {}", app.id);
    button(v, t("Cancel"), 1, false, |_| {
        anyos_std::println!("MXE_IMAGE_CANCEL");
        ui::quit();
    });
    let view = v.id();
    button(v, t(if update { "Replace" } else { "Install" }), 0, true, move |_| {
        let v = ui::View::from_id(view);
        page(&v, picture(&apps[0].0), &title(&apps), t("Copying to Applications"));
        PROGRESS.begin(bytes);
        let bar = ui::ProgressBar::new(0);
        bar.set_position(24, 128);
        bar.set_size(WIDTH - 48, 8);
        v.add(&bar);
        BAR.store(bar.id(), Relaxed);
        button(&v, t("Cancel"), 0, false, |_| PROGRESS.cancel());
        STATE.store(BUSY, Release);
    });
}

/// Asks for the start and leaves as soon as the program runs or is refused.
fn start(view: u32, app: &str) {
    let v = ui::View::from_id(view);
    let icon = ui::Icon::load(&format!("{}/Icon.ico", app), 128);
    let name = app.rsplit('/').next().unwrap_or(app).trim_end_matches(".app");
    page(&v, icon, name, t("Opening"));
    match process::launch_app_async(app, "") {
        Some(launch) => {
            ui::set_timer(100, move || {
                if launch.poll().is_some() {
                    ui::quit();
                }
            });
        }
        None => ui::quit(),
    }
}

/// Tells that an application started from the desktop has stopped.
pub fn stopped(bundle: &str, name: &str) {
    tell(bundle, name, "The app has stopped with an error.", "Not every macOS app works in anyOS yet.");
}

/// Tells why an application was not started at all.
pub fn refused(bundle: &str, name: &str, reason: &str) {
    tell(bundle, name, "The app was not started.", reason);
}

fn tell(bundle: &str, name: &str, what: &str, reason: &str) {
    if !ui::init() {
        return;
    }
    i18n::init();
    let c = ui::theme::colors();
    let (win, v) = open(name);
    let icon = ui::Icon::load(&format!("{}/Icon.ico", bundle), 128).or_else(|| symbol("alert-triangle", c.warning));
    page(&v, icon, name, t(what));
    let text = if reason.ends_with('.') { String::from(t(reason)) } else { sentence(reason) };
    paragraph(&v, &text, 124, c.text);
    button(&v, t("Close"), 0, true, |_| ui::quit());
    win.on_close(|_| ui::quit());
    ui::steps::close_with_escape(&win);
    ui::run();
}

fn open(title: &str) -> (ui::Window, ui::View) {
    let win = ui::Window::new_with_flags(title, -1, -1, WIDTH, HEIGHT, ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE);
    let v = ui::View::new();
    v.set_dock(ui::DOCK_FILL);
    v.set_color(ui::theme::colors().window_bg);
    win.add(&v);
    (win, v)
}

/// Progress bar of the page, 0 if it has none.
static BAR: AtomicU32 = AtomicU32::new(0);

/// Whether the package has scripts, which never run.
static SCRIPTS: AtomicBool = AtomicBool::new(false);

pub fn show(path: &str) {
    if !ui::init() {
        return;
    }
    i18n::init();
    let (win, v) = open(t("Install macOS App"));
    page(&v, symbol("shield-check", ui::theme::colors().accent), t(match () {
        _ if path.to_ascii_lowercase().ends_with(".pkg") => "Checking the package",
        _ if crate::unpacked::is(path) => "Checking the app",
        _ => "Checking the disk image",
    }), t("This can take a moment."));
    unsafe { *core::ptr::addr_of_mut!(PATH) = path.into() };
    let mut thread = Thread::spawn_with_stack(worker, STACK, "mxe-install").ok();
    if thread.is_none() {
        failure(&v, "not enough memory");
    }
    let view = v.id();
    let timer = ui::set_timer(100, move || {
        let v = ui::View::from_id(view);
        match STATE.load(Acquire) {
            NEWS_READY => {}
            BUSY => {
                let bar = BAR.load(Relaxed);
                if bar != 0 {
                    ui::Control::from_id(bar).set_state(PROGRESS.percent());
                }
                return;
            }
            _ => return,
        }
        let news = unsafe { (*core::ptr::addr_of_mut!(NEWS)).take() };
        STATE.store(WAITING, Release);
        BAR.store(0, Relaxed);
        match news {
            Some(News::Checked(apps, bytes, rest)) => confirm(&v, apps, bytes, rest),
            Some(News::Installed(apps)) => {
                anyos_std::println!("MXE_IMAGE_SAVED");
                page(&v, symbol("circle-check", ui::theme::colors().success), t("Installed"), t("You find the app in Applications."));
                if SCRIPTS.load(Relaxed) {
                    let text = "This package contains scripts. anyOS did not run them, so some functions may be missing.";
                    paragraph(&v, t(text), 124, ui::theme::colors().text);
                }
                // One app can be opened from here, the usual way with its question for permission.
                let single = apps.len() == 1;
                button(&v, t("Done"), single as i32, !single, |_| ui::quit());
                if let [app] = &apps[..] {
                    let app = app.clone();
                    button(&v, t("Open"), 0, true, move |_| start(view, &app));
                }
            }
            Some(News::Failed(reason)) => failure(&v, &reason),
            None => {}
        }
    });
    win.on_close(|_| ui::quit());
    ui::steps::close_with_escape(&win);
    ui::run();
    ui::kill_timer(timer);
    // Closing the window stops copying. The worker removes what it wrote.
    PROGRESS.cancel();
    while thread.as_mut().is_some_and(|t| t.try_join().is_none()) {
        process::sleep(20);
    }
}
