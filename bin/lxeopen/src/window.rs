//! One worker thread checks the file, waits for the decision and installs.
//! `NEWS` belongs to the worker while `STATE` is `BUSY` and to the user
//! interface while it is `NEWS_READY`.
use crate::task::{self, Offer};
use anyos_std::{format, i18n::{self, t}, println, process::{self, Thread}, String};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use libanyui_client::{self as ui, steps::*, Widget};

const STACK: usize = 512 * 1024;
/// A program that is still there after this time has started.
const STARTED_MS: u32 = 4000;

/// Instead of a path: the user chose a file that no Linux program can see, see
/// desktop/documents.rs of liblxecore.
pub const UNSEEN: &str = "--unseen";

const BUSY: u32 = 0;
const NEWS_READY: u32 = 1;
/// The user has seen the news and decides.
const WAITING: u32 = 2;
static STATE: AtomicU32 = AtomicU32::new(BUSY);
static PERCENT: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
/// Progress bar of the page, 0 if it has none.
static BAR: AtomicU32 = AtomicU32::new(0);
static mut PATH: String = String::new();
static mut NEWS: Option<News> = None;

enum News {
    Checked(Offer),
    /// The application, if the package has one with a window
    Installed(Option<String>),
    /// The program runs, nothing is left to show.
    Running,
    Failed(String),
}

fn publish(news: News) {
    unsafe { *core::ptr::addr_of_mut!(NEWS) = Some(news) };
    STATE.store(NEWS_READY, Release);
}

fn worker() {
    let path = unsafe { &*core::ptr::addr_of!(PATH) };
    if let Err(reason) = work(path) {
        publish(News::Failed(reason));
    }
}

fn work(path: &str) -> task::Result<()> {
    if path == UNSEEN {
        return Err("Linux programs cannot see this file. Copy it to your Documents folder and open it there.".into());
    }
    let offer = task::check(path)?;
    let (package, image) = match &offer {
        Offer::Package { name, setup, .. } => (Some((name.clone(), *setup)), false),
        Offer::Program { image } => (None, *image),
    };
    publish(News::Checked(offer));
    while STATE.load(Acquire) != BUSY {
        if STOP.load(Relaxed) {
            return Ok(());
        }
        process::sleep(30);
    }
    if let Some((name, setup)) = package {
        let app = task::install(path, &name, setup, &|percent| {
            PERCENT.fetch_max(percent.min(100), Relaxed);
        })?;
        publish(News::Installed(app));
        return Ok(());
    }
    let child = task::start(path, image)?;
    let start = anyos_std::sys::uptime_ms();
    while child != 0 && anyos_std::sys::uptime_ms().wrapping_sub(start) < STARTED_MS {
        match process::try_waitpid(child) {
            process::STILL_RUNNING => process::sleep(50),
            0 => break,
            _ => return Err("The program ended with an error. It may need something that is not installed.".into()),
        }
    }
    publish(News::Running);
    // It would end together with this process.
    if child != 0 {
        process::waitpid(child);
    }
    Ok(())
}

fn picture(name: &str) -> Option<ui::Icon> {
    symbol(name, ui::theme::colors().accent)
}

fn begin(v: &ui::View, title: &str, detail: &str) {
    page(v, picture("package"), title, detail);
    let bar = ui::ProgressBar::new(0);
    bar.set_position(24, 128);
    bar.set_size(WIDTH - 48, 8);
    v.add(&bar);
    BAR.store(bar.id(), Relaxed);
    STATE.store(BUSY, Release);
}

fn confirm(v: &ui::View, offer: Offer) {
    let c = ui::theme::colors();
    let view = v.id();
    match offer {
        Offer::Package { name, version, installed, bytes, setup } => {
            let (question, action) = match &installed {
                None => ("Install this Linux program?", "Install"),
                Some(old) if *old == version => ("This version is already installed.", "Reinstall"),
                Some(_) => ("Replace the installed version?", "Install"),
            };
            page(v, picture("package"), &name, t(question));
            let shown = match installed.filter(|old| *old != version) {
                Some(old) => format!("{old} \u{2192} {version}"),
                None => version,
            };
            row(v, t("Version"), &shown, 112);
            row(v, t("Size"), &megabytes(bytes), 138);
            let y = paragraph(v, t("Only install it if you trust where it comes from. What else it needs is loaded from Debian."), 172, c.text_secondary);
            if setup {
                paragraph(v, t("The Linux environment is set up first. This takes a few minutes."), y, c.text_secondary);
            }
            println!("LXEOPEN_CONFIRM {}", name);
            button(v, t("Cancel"), 1, false, |_| ui::quit());
            main_button(v, t(action), move |_| {
                begin(&ui::View::from_id(view), &name, t("Installing. You can keep working."));
            });
        }
        Offer::Program { .. } => {
            let path = unsafe { &*core::ptr::addr_of!(PATH) };
            page(v, picture("app-window"), path.rsplit('/').next().unwrap_or(path), t("Start this Linux program?"));
            paragraph(v, t("Only start it if you trust where it comes from."), 124, c.text_secondary);
            println!("LXEOPEN_CONFIRM start");
            button(v, t("Cancel"), 1, false, |_| ui::quit());
            main_button(v, t("Start"), move |_| {
                page(&ui::View::from_id(view), picture("app-window"), t("Starting the program"), t("This can take a moment."));
                STATE.store(BUSY, Release);
            });
        }
    }
}

fn megabytes(bytes: u64) -> String {
    let tenths = bytes.div_ceil(100_000);
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

fn installed(v: &ui::View, app: Option<String>) {
    println!("LXEOPEN_INSTALLED {}", app.as_deref().unwrap_or("-"));
    let detail = match app {
        Some(_) => "You find the app in Applications.",
        None => "The program has no window. You can use it in the Linux Terminal.",
    };
    page(v, symbol("circle-check", ui::theme::colors().text), t("Installed"), t(detail));
    let Some(app) = app else {
        return main_button(v, t("Done"), |_| ui::quit());
    };
    button(v, t("Done"), 1, false, |_| ui::quit());
    main_button(v, t("Open"), move |_| {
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

fn failure(v: &ui::View, title: &str, reason: &str) {
    println!("LXEOPEN_STOP {}", reason);
    page(v, symbol("alert-triangle", ui::theme::colors().text), t(title), "");
    paragraph(v, t(reason), 112, ui::theme::colors().text);
    main_button(v, t("Close"), |_| ui::quit());
}

pub fn show(path: &str) {
    if !ui::init() {
        return;
    }
    i18n::init();
    let (win, v) = open(t("Linux Programs"));
    page(&v, picture("package"), t("Checking the file"), t("This can take a moment."));
    unsafe { *core::ptr::addr_of_mut!(PATH) = path.into() };
    let mut thread = Thread::spawn_with_stack(worker, STACK, "lxeopen").ok();
    if thread.is_none() {
        failure(&v, "Not opened", "There is not enough free memory.");
    }
    let view = v.id();
    let timer = ui::set_timer(100, move || {
        match STATE.load(Acquire) {
            NEWS_READY => {}
            BUSY => {
                let bar = BAR.load(Relaxed);
                if bar != 0 {
                    ui::Control::from_id(bar).set_state(PERCENT.load(Relaxed));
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
            Some(News::Running) => ui::quit(),
            Some(News::Failed(reason)) => failure(&v, "Not opened", &reason),
            None => {}
        }
    });
    // An installation goes on until it is complete. Its window stays.
    win.on_close(|_| {
        if BAR.load(Relaxed) == 0 {
            ui::quit();
        }
    });
    win.on_key_down(|key| {
        if key.keycode == ui::KEY_ESCAPE && BAR.load(Relaxed) == 0 {
            ui::quit();
        }
    });
    ui::run();
    ui::kill_timer(timer);
    win.destroy();
    STOP.store(true, Relaxed);
    while thread.as_mut().is_some_and(|t| t.try_join().is_none()) {
        process::sleep(50);
    }
}
