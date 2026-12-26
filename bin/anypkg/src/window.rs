//! Window for a package opened in the Finder.
//!
//! One worker thread checks, waits for the decision and installs. It keeps the
//! package to itself, because an open file belongs to the thread that opened
//! it. `NEWS` belongs to the worker while `STATE` is `BUSY` and to the user
//! interface while it is `NEWS_READY`.
use anyos_std::{format, i18n::{self, t}, println, process::{self, Thread}, String, Vec};
use core::cmp::Ordering as Order;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use libanypkg::Manifest;
use libanyui_client::{self as ui, steps::*, Widget};

const STACK: usize = 512 * 1024;

const BUSY: u32 = 0;
const NEWS_READY: u32 = 1;
/// The user has seen the news and decides.
const WAITING: u32 = 2;
static STATE: AtomicU32 = AtomicU32::new(BUSY);
static DONE: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(1);
static STOP: AtomicBool = AtomicBool::new(false);
/// Progress bar of the page, 0 if it has none.
static BAR: AtomicU32 = AtomicU32::new(0);
static mut PATH: String = String::new();
static mut NEWS: Option<News> = None;

struct Offer {
    manifest: Manifest,
    icon: Option<Vec<u8>>,
    installed: Option<String>,
    change: Option<Order>,
}
enum News {
    Checked(Offer),
    /// The folder of the application
    Installed(String),
    Failed(&'static str),
}

fn publish(news: News) {
    unsafe { *core::ptr::addr_of_mut!(NEWS) = Some(news) };
    STATE.store(NEWS_READY, Release);
}
fn step(done: u64) -> bool {
    DONE.store(done, Relaxed);
    !STOP.load(Relaxed)
}
fn worker() {
    let path = unsafe { &*core::ptr::addr_of!(PATH) };
    publish(work(path).map_or_else(News::Failed, News::Installed));
}
fn work(path: &str) -> libanypkg::Result<String> {
    let mut ready = crate::check(path, &mut step)?;
    TOTAL.store(ready.package.manifest.bytes().max(1), Relaxed);
    publish(News::Checked(Offer {
        manifest: ready.package.manifest.clone(),
        icon: ready.icon.take(),
        installed: ready.installed.clone(),
        change: ready.change(),
    }));
    while STATE.load(Acquire) != BUSY {
        if STOP.load(Relaxed) {
            return Err("The installation was cancelled.");
        }
        process::sleep(30);
    }
    crate::put(&ready, &mut step)
}

fn confirm(v: &ui::View, offer: Offer) {
    let Offer { manifest: m, icon, installed, change } = offer;
    let picture = move || icon.as_ref().and_then(|i| ui::Icon::from_ico_bytes(i, 128)).or_else(|| symbol("package", ui::theme::colors().accent));
    let (question, action) = match change {
        None => ("Install this app?", "Install"),
        Some(Order::Equal) => ("This version is already installed.", "Reinstall"),
        Some(_) => ("Update the installed app?", "Update"),
    };
    page(v, picture(), &m.name, t(question));
    let version = match installed.filter(|_| change != Some(Order::Equal)) {
        Some(old) => format!("{} \u{2192} {}", old, m.version),
        None => m.version.clone(),
    };
    row(v, t("Publisher"), &m.publisher, 112);
    row(v, t("Version"), &version, 138);
    row(v, t("Size"), &crate::megabytes(m.bytes()), 164);
    paragraph(v, t("The package is signed and was not changed. The app asks for its permissions when you open it."), 204, ui::theme::colors().text_secondary);
    println!("ANYPKG_CONFIRM {}", m.id);
    button(v, t("Cancel"), 1, false, |_| ui::quit());
    let view = v.id();
    button(v, t(action), 0, true, move |_| {
        let v = ui::View::from_id(view);
        page(&v, picture(), &m.name, t("Copying to Applications"));
        let bar = ui::ProgressBar::new(0);
        bar.set_position(24, 128);
        bar.set_size(WIDTH - 48, 8);
        v.add(&bar);
        DONE.store(0, Relaxed);
        BAR.store(bar.id(), Relaxed);
        button(&v, t("Cancel"), 0, false, |_| STOP.store(true, Relaxed));
        STATE.store(BUSY, Release);
    });
}

fn installed(v: &ui::View, app: String) {
    println!("ANYPKG_INSTALLED {}", app);
    page(v, symbol("circle-check", ui::theme::colors().text), t("Installed"), t("You find the app in Applications."));
    button(v, t("Done"), 1, false, |_| ui::quit());
    button(v, t("Open"), 0, true, move |_| {
        // The usual way, with its question for permissions
        match process::launch_app_async(&app, "") {
            Some(launch) => {
                ui::set_timer(100, move || {
                    if launch.poll().is_some() {
                        ui::quit();
                    }
                });
            }
            None => ui::quit(),
        }
    });
}

fn failure(v: &ui::View, reason: &str) {
    println!("ANYPKG_STOP {}", reason);
    page(v, symbol("alert-triangle", ui::theme::colors().text), t("Not installed"), t("Nothing was changed."));
    paragraph(v, t(reason), 124, ui::theme::colors().text);
    button(v, t("Close"), 0, true, |_| ui::quit());
}

pub fn show(path: &str) {
    if !ui::init() {
        return;
    }
    i18n::init();
    let (win, v) = open(t("Install App"));
    page(&v, symbol("shield-check", ui::theme::colors().accent), t("Checking the package"), t("This can take a moment."));
    unsafe { *core::ptr::addr_of_mut!(PATH) = path.into() };
    let mut thread = Thread::spawn_with_stack(worker, STACK, "anypkg").ok();
    if thread.is_none() {
        failure(&v, "There is not enough free memory.");
    }
    let view = v.id();
    let timer = ui::set_timer(100, move || {
        match STATE.load(Acquire) {
            NEWS_READY => {}
            BUSY => {
                let bar = BAR.load(Relaxed);
                if bar != 0 {
                    let percent = DONE.load(Relaxed).saturating_mul(100) / TOTAL.load(Relaxed);
                    ui::Control::from_id(bar).set_state(percent.min(100) as u32);
                }
                return;
            }
            _ => return,
        }
        let news = unsafe { (*core::ptr::addr_of_mut!(NEWS)).take() };
        STATE.store(WAITING, Release);
        BAR.store(0, Relaxed);
        let v = ui::View::from_id(view);
        match news {
            Some(News::Checked(offer)) => confirm(&v, offer),
            Some(News::Installed(app)) => installed(&v, app),
            Some(News::Failed(reason)) => failure(&v, reason),
            None => {}
        }
    });
    win.on_close(|_| ui::quit());
    // Escape does what the button to leave does on every page.
    win.on_key_down(|key| {
        if key.keycode != ui::KEY_ESCAPE {
            return;
        }
        if STATE.load(Acquire) == BUSY && BAR.load(Relaxed) != 0 {
            STOP.store(true, Relaxed);
        } else {
            ui::quit();
        }
    });
    ui::run();
    ui::kill_timer(timer);
    // Closing the window stops the work. The worker removes what it wrote.
    STOP.store(true, Relaxed);
    while thread.as_mut().is_some_and(|t| t.try_join().is_none()) {
        process::sleep(20);
    }
}
