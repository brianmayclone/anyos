//! The drivers that were built here and start with this computer. The system
//! tool does the work and asks for the password of an administrator.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::notice::{fitted, wrap};
use anyos_std::{ipc, process};

use crate::{
    logic::{commands, driver_project},
    util::path,
};

const TOOL: &str = "/System/bin/driverctl";
const WIDTH: u32 = 560;
const HEIGHT: u32 = 440;
const EDGE: i32 = 24;
const INNER: u32 = WIDTH - 2 * EDGE as u32;
const LIST: i32 = 96;
const LIST_HEIGHT: u32 = 224;

#[derive(Clone, Copy, PartialEq)]
enum Job {
    List,
    Install,
    Remove,
    Output,
}

/// The running tool and the pipe with its output.
struct Tool {
    job: Job,
    tid: u32,
    pipe: u32,
}

struct Dialog {
    window: u32,
    list: ui::ScrollView,
    status: ui::Label,
    install: ui::Button,
    /// Name and file of the open driver project.
    driver: Option<(String, String)>,
    /// The driver is being built, and then installed.
    building: bool,
    tool: Option<Tool>,
    output: String,
    timer: u32,
}

static mut DIALOG: Option<Dialog> = None;
fn dialog() -> Option<&'static mut Dialog> {
    unsafe { (*core::ptr::addr_of_mut!(DIALOG)).as_mut() }
}

pub fn available() -> bool {
    path::exists(TOOL)
}

pub fn show() {
    if let Some(d) = dialog() {
        ui::Control::from_id(d.window).focus();
        return;
    }
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Drivers on This Computer"), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let about = t(
        "A driver that you install starts with this computer and has full access to it, so test it first. \
If the computer crashes with a new driver, the next start leaves it out. Text mode in the start menu never loads it.",
    );
    for (i, line) in wrap(about, INNER, 13, 4).iter().enumerate() {
        let label = ui::Label::new(line);
        label.set_position(EDGE, 18 + i as i32 * 18);
        label.set_size(INNER, 18);
        label.set_font_size(13);
        label.set_text_color(tc.text_secondary);
        content.add(&label);
    }
    let list = ui::ScrollView::new();
    list.set_position(EDGE, LIST);
    list.set_size(INNER, LIST_HEIGHT);
    list.set_color(tc.editor_bg);
    content.add(&list);
    let status = ui::Label::new("");
    status.set_position(EDGE, LIST + LIST_HEIGHT as i32 + 10);
    status.set_size(INNER, 36);
    status.set_font_size(13);
    status.set_text_color(ui::theme::colors().text_secondary);
    content.add(&status);

    let project = crate::app().current_project.as_ref();
    let driver = project.and_then(|p| p.driver.as_ref().map(|name| (name.clone(), driver_project::module(&p.root, name))));
    let label = match &driver {
        Some((name, _)) => tf("Install {}", &[&fitted(name, 160, 13)]),
        None => String::from(t("Install")),
    };
    let foot = HEIGHT as i32 - 52;
    let width = (ui::measure_text(&label, 0, 13).0 + 36).max(116);
    let install = ui::Button::new(&label);
    install.set_position(WIDTH as i32 - EDGE - width as i32, foot);
    install.set_size(width, 32);
    install.set_color(tc.accent);
    content.add(&install);
    let close = ui::Button::new(t("Close"));
    close.set_position(WIDTH as i32 - EDGE - width as i32 - 10 - 116, foot);
    close.set_size(116, 32);
    close.set_color(tc.control_bg);
    content.add(&close);

    install.on_click(move |_| {
        // An old build does not fit after a change or an update of anyOS.
        if commands::offer_missing_tools() {
            // The output or the tools say what is missing.
            ui::Window::from_id(id).destroy();
            return closed();
        }
        let Some(d) = dialog() else { return };
        d.building = commands::build_step();
        if d.building {
            say(t("Building"), false);
            enable();
        } else {
            build_finished(false);
        }
    });
    close.on_click(move |_| {
        ui::Window::from_id(id).destroy();
        closed();
    });
    win.on_close(|_| closed());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
            closed();
        }
    });
    let timer = ui::set_timer(100, poll);
    unsafe { DIALOG = Some(Dialog { window: id, list, status, install, driver, building: false, tool: None, output: String::new(), timer }) };
    begin(Job::List, "");
    let d = dialog().unwrap();
    if d.driver.is_none() {
        say(t("Open a driver project to install its driver."), false);
    }
}

/// Goes on after the build that the button began.
pub fn build_finished(good: bool) {
    let Some(d) = dialog() else { return };
    let wanted = core::mem::take(&mut d.building);
    let file = d.driver.as_ref().map(|d| d.1.clone()).filter(|_| wanted && good);
    match file {
        Some(file) => begin(Job::Install, &file),
        None => {
            say(t("The build failed, so nothing was installed. Close this window to see why."), true);
            enable();
        }
    }
}

/// Whether a build belongs to this window.
pub fn waits_for_build() -> bool {
    dialog().is_some_and(|d| d.building)
}

fn closed() {
    // A running request goes on without the window.
    if let Some(d) = unsafe { (*core::ptr::addr_of_mut!(DIALOG)).take() } {
        ui::kill_timer(d.timer);
    }
}

fn say(text: &str, failed: bool) {
    let Some(d) = dialog() else { return };
    let mark = if failed { ui::Mark::Error } else { ui::Mark::None };
    d.status.set_mark(mark);
    d.status.set_text(&wrap(text, INNER - mark.width(13), 13, 2).join("\n"));
}

fn begin(job: Job, argument: &str) {
    let Some(d) = dialog() else { return };
    if d.tool.is_some() {
        return;
    }
    let arguments = match job {
        Job::List => String::from("states"),
        Job::Install => format!("install {argument}"),
        Job::Remove => format!("remove {argument}"),
        Job::Output => format!("log {argument}"),
    };
    d.output.clear();
    let pipe = ipc::pipe_create("anycode:drivers");
    if pipe != 0 {
        match process::spawn_piped(TOOL, &format!("driverctl {arguments}"), pipe) {
            u32::MAX => drop(ipc::pipe_close(pipe)),
            tid => d.tool = Some(Tool { job, tid, pipe }),
        }
    }
    if d.tool.is_none() {
        say(t("The drivers of this computer cannot be changed."), true);
    } else if matches!(job, Job::Install | Job::Remove) {
        say(t("Waiting for permission..."), false);
    }
    enable();
}

fn enable() {
    let Some(d) = dialog() else { return };
    let ready = d.tool.is_none() && !d.building && d.driver.is_some();
    d.install.set_enabled(ready);
}

fn poll() {
    let Some(d) = dialog() else { return };
    let Some(&Tool { job, tid, pipe }) = d.tool.as_ref() else { return };
    // What it writes last is there once it has ended.
    let code = process::try_waitpid(tid);
    let mut bytes = [0u8; 2048];
    loop {
        match ipc::pipe_read(pipe, &mut bytes) {
            0 | u32::MAX => break,
            n => d.output.push_str(&String::from_utf8_lossy(&bytes[..n as usize])),
        }
    }
    if code == process::STILL_RUNNING {
        return;
    }
    ipc::pipe_close(pipe);
    d.tool = None;
    let output = core::mem::take(&mut d.output);
    if job == Job::List {
        fill(&output);
        return enable();
    }
    if job == Job::Output {
        if output.trim().is_empty() {
            say(t("This driver has not printed anything since the computer started."), false);
            return enable();
        }
        ui::Window::from_id(d.window).destroy();
        closed();
        let panel = &mut crate::app().output;
        panel.show_output();
        for line in output.lines() {
            panel.append_line(line);
        }
        return;
    }
    let error = output.lines().find_map(|l| l.strip_prefix("error: "));
    let sleep = output.contains("cannot sleep");
    match (code, job) {
        (0, Job::Install) if sleep => say(
            t("Installed. It starts with the next start. This computer cannot sleep while it runs, because it has no support for that."),
            false,
        ),
        (0, Job::Install) => say(t("Installed. It starts with the next start of this computer."), false),
        (0, _) => say(t("Removed. If it runs, it ends with the next start of this computer."), false),
        _ => {
            say(&sentences(error.unwrap_or("Nothing was changed.")), true);
        }
    }
    begin(Job::List, "");
}

/// Translates what the system says, sentence by sentence.
fn sentences(text: &str) -> String {
    let parts: Vec<String> = text
        .split_inclusive(". ")
        .map(str::trim)
        .map(|s| match (t(s), s.strip_suffix('.')) {
            (same, Some(plain)) if same == s => format!("{}.", t(plain)),
            (known, _) => String::from(known),
        })
        .collect();
    parts.join(" ")
}

fn describe(state: &str, why: &str) -> (String, bool) {
    let known = |text: &str| String::from(t(text));
    match state {
        "running" => (known("Running"), false),
        "starting" => (known("Starting"), false),
        "waiting" => (known("Starts with the next start of this computer"), false),
        "skipped" => (sentences(why), true),
        _ => match why.strip_prefix("anyos_module_init returned ") {
            Some(code) => (tf("Not started any more: it reported error {}", &[&code]), true),
            None => (tf("Not started any more: {}", &[&sentences(why)]), true),
        },
    }
}

fn fill(output: &str) {
    let Some(d) = dialog() else { return };
    let tc = ui::theme::colors();
    d.list.clear();
    let rows: Vec<&str> = output.lines().filter(|l| l.contains('\t')).collect();
    if rows.is_empty() {
        let empty = ui::Label::new(t("No own drivers are installed."));
        empty.set_position(0, LIST_HEIGHT as i32 / 2 - 14);
        empty.set_size(INNER, 20);
        empty.set_text_align(ui::TEXT_ALIGN_CENTER);
        empty.set_text_color(tc.text_secondary);
        d.list.add(&empty);
        return;
    }
    for line in rows {
        let mut parts = line.split('\t');
        let (name, state, why) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let (mut text, wrong) = describe(state, why);
        if !wrong && parts.next() == Some("awake") {
            text = format!("{text} · {}", t("prevents sleep"));
        }
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        let room = INNER - 46 - 84;
        let lines = wrap(&text, room, 12, 2);
        row.set_size(INNER, 38 + lines.len() as u32 * 17);
        row.set_color(tc.editor_bg);
        d.list.add(&row);
        let (icon, tint) = if wrong { ("alert-triangle", tc.warning) } else { ("cpu", tc.accent) };
        if let Some(icon) = ui::Icon::system(icon, ui::IconType::Outline, tint, 26) {
            let image = icon.into_image_view(26, 26);
            image.set_position(4, 14);
            row.add(&image);
        }
        let label = |text: &str, y: i32, size: u16, color| {
            let label = ui::Label::new(text);
            label.set_position(46, y);
            label.set_size(room, 18);
            label.set_font_size(size as u32);
            label.set_text_color(color);
            row.add(&label);
        };
        label(&fitted(name, room, 14), 8, 14, tc.text);
        for (i, line) in lines.iter().enumerate() {
            label(line, 29 + i as i32 * 17, 12, tc.text_secondary);
        }
        let button = |right: i32, icon: &str, tip: &str, job: Job| {
            let button = ui::PlainButton::new("");
            button.set_position(INNER as i32 - right, 13);
            button.set_size(30, 30);
            button.set_system_icon(icon, ui::IconType::Outline, tc.text, 18);
            button.set_tooltip(tip);
            let name = String::from(name);
            button.on_click(move |_| begin(job, &name));
            row.add(&button);
        };
        button(80, "file-text", t("Show Output"), Job::Output);
        button(44, "trash", &tf("Remove {}", &[&name]), Job::Remove);
    }
}
