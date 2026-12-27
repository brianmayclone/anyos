//! Window for an MSIX package opened in the Finder.
//!
//! A Windows program checks and installs the package, see
//! `win32/appxdeploy.c`. This window asks before it starts, and follows its
//! output.
use anyos_std::{format, i18n::{self, t}, icons, ipc, process, String};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use libanyui_client as ui;
use ui::Widget;

const WIDTH: u32 = 480;
const HEIGHT: u32 = 300;

/// The running `wxe package` command and what it has written so far.
struct Job {
    tid: u32,
    pipe: u32,
    input: u32,
    output: String,
    install: bool,
}

struct State {
    path: String,
    name: String,
    job: Option<Job>,
}

static mut STATE: Option<State> = None;
/// Progress bar of the page, 0 if it has none.
static BAR: AtomicU32 = AtomicU32::new(0);

/// Only the thread of the user interface calls this.
fn state() -> &'static mut State {
    unsafe { (*core::ptr::addr_of_mut!(STATE)).as_mut().unwrap() }
}

pub fn accepts(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        ["msix", "appx"].iter().any(|known| ext.eq_ignore_ascii_case(known))
    })
}

impl Job {
    fn start(path: &str, install: bool) -> Option<Job> {
        let action = if install { "add" } else { "info" };
        let owner = format!("wxe-package:{}:{action}", process::getpid());
        let pipe = ipc::pipe_create(&format!("{owner}:out"));
        // The command reads nothing, but its input must not be a terminal.
        let input = ipc::pipe_create(&format!("{owner}:in"));
        let args = format!("wxe package {action} \"{path}\"");
        let tid = process::spawn_streams("/System/bin/wxe", &args, pipe, input);
        let job = Job { tid, pipe, input, output: String::new(), install };
        (tid != 0 && tid != u32::MAX).then_some(job)
    }

    fn read(&mut self) {
        let mut buf = [0u8; 1024];
        loop {
            match ipc::pipe_read(self.pipe, &mut buf) {
                0 | u32::MAX => return,
                n => self.output.push_str(&String::from_utf8_lossy(&buf[..(n as usize).min(buf.len())])),
            }
        }
    }

    /// The exit code once the command has ended.
    fn poll(&mut self) -> Option<u32> {
        let code = process::try_waitpid(self.tid);
        self.read();
        (code != process::STILL_RUNNING).then_some(code)
    }

    fn lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.output.split(['\r', '\n']).map(str::trim)
    }

    fn value(&self, key: &str) -> &str {
        self.lines().find_map(|line| line.strip_prefix(key)).unwrap_or("").trim()
    }

    fn percent(&self) -> u32 {
        self.lines().rev().find_map(|line| line.strip_suffix(" %")?.parse().ok()).unwrap_or(0)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        ipc::pipe_close(self.input);
        ipc::pipe_close(self.pipe);
    }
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
fn page(v: &ui::View, symbol: &str, color: u32, title: &str, detail: &str) {
    let c = ui::theme::colors();
    BAR.store(0, Relaxed);
    v.clear();
    if let Some(icon) = ui::steps::symbol(symbol, color) {
        let view = ui::ImageView::new(64, 64);
        view.set_position(24, 24);
        view.set_scale_mode(ui::SCALE_FIT);
        view.set_pixels(&icon.pixels, icon.width, icon.height);
        v.add(&view);
    }
    label(v, title, 108, 28, WIDTH - 132, 20, c.text).set_font(1);
    label(v, detail, 108, 60, WIDTH - 132, 13, c.text_secondary);
}

/// Text broken at spaces.
fn paragraph(v: &ui::View, text: &str, mut y: i32, color: u32) {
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
}

fn reason(output: &str) -> &'static str {
    let code = output.split("Failed: 0x").nth(1).and_then(|rest| {
        u32::from_str_radix(rest.split(|c: char| !c.is_ascii_hexdigit()).next()?, 16).ok()
    });
    match code {
        Some(0x8009_6010 | 0x8008_0205 | 0x8008_0207) => "The package was changed after it was signed.",
        Some(0x8009_200d | 0x800b_0100 | 0x800b_0109 | 0x800b_010a | 0x8007_000b) => {
            "The package has no signature that anyOS trusts."
        }
        Some(0x8009_2012 | 0x8009_2013) => "The signature could not be checked. Check the network connection and try again.",
        Some(0x8007_3d06) => "A newer version is already installed.",
        Some(0x8007_3d02) => "The program is running. Close it and try again.",
        Some(0x8007_3d10) => "This package is made for another type of processor.",
        Some(0x8007_0070) => "There is not enough free space.",
        Some(0x8007_0002 | 0x8007_0003 | 0x8007_0005) => "The package could not be read.",
        _ => "The package is damaged or of an unknown kind.",
    }
}

fn failure(v: &ui::View, text: &str) {
    let c = ui::theme::colors();
    page(v, "alert-triangle", c.warning, t("Not installed"), t("Nothing was changed."));
    paragraph(v, t(text), 124, c.text);
    button(v, t("Close"), 0, true, |_| ui::quit());
}

fn confirm(v: &ui::View, job: &Job) {
    let c = ui::theme::colors();
    let again = job.value("Installed:") == "yes";
    let question = if again { "Install this Windows app again?" } else { "Install this Windows app?" };
    page(v, "package", c.accent, job.value("Name:"), t(question));
    for (name, value, y) in [("Version", job.value("Version:"), 112), ("Publisher", job.value("Publisher:"), 138)] {
        label(v, t(name), 24, y, 100, 13, c.text_secondary);
        label(v, value, 130, y, WIDTH - 154, 13, c.text);
    }
    paragraph(v, t("Install apps only from sources you trust."), 178, c.text_secondary);
    button(v, t("Cancel"), 1, false, |_| ui::quit());
    let view = v.id();
    button(v, t("Install"), 0, true, move |_| {
        let v = ui::View::from_id(view);
        let s = state();
        page(&v, "package", ui::theme::colors().accent, &s.name, t("Installing…"));
        let bar = ui::ProgressBar::new(0);
        bar.set_position(24, 128);
        bar.set_size(WIDTH - 48, 8);
        v.add(&bar);
        BAR.store(bar.id(), Relaxed);
        s.job = Job::start(&s.path, true);
        if s.job.is_none() {
            failure(&v, "The installation could not be started.");
        }
    });
}

fn finished(v: &ui::View, name: &str) {
    page(v, "circle-check", ui::theme::colors().success, t("Installed"), t("You find the app in Applications."));
    let app = icons::find_app_bundle_by_name(name);
    button(v, t("Done"), app.is_some() as i32, app.is_none(), |_| ui::quit());
    if let Some(app) = app {
        button(v, t("Open"), 0, true, move |_| {
            process::launch_app(&app, "");
            ui::quit();
        });
    }
}

fn step(v: &ui::View) {
    let s = state();
    let Some(job) = &mut s.job else { return };
    let code = job.poll();
    let bar = BAR.load(Relaxed);
    if bar != 0 {
        ui::Control::from_id(bar).set_state(job.percent());
    }
    let Some(code) = code else { return };
    let Some(job) = s.job.take() else { return };
    if code != 0 {
        failure(v, reason(&job.output));
    } else if job.install {
        finished(v, &s.name);
    } else {
        s.name = job.value("Name:").into();
        confirm(v, &job);
    }
}

pub fn show(path: &str) {
    if !ui::init() {
        return;
    }
    i18n::init();
    let win = ui::Window::new_with_flags(t("Install Windows App"), -1, -1, WIDTH, HEIGHT, ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE);
    let v = ui::View::new();
    v.set_dock(ui::DOCK_FILL);
    v.set_color(ui::theme::colors().window_bg);
    win.add(&v);
    page(&v, "shield-check", ui::theme::colors().accent, t("Checking the package"), t("This can take a moment."));
    unsafe { *core::ptr::addr_of_mut!(STATE) = Some(State { path: path.into(), name: String::new(), job: Job::start(path, false) }) };
    if state().job.is_none() {
        failure(&v, "The installation could not be started.");
    }
    let view = v.id();
    let timer = ui::set_timer(100, move || step(&ui::View::from_id(view)));
    win.on_close(|_| ui::quit());
    ui::steps::close_with_escape(&win);
    ui::run();
    ui::kill_timer(timer);
    // The installation itself completes without the window.
}
