//! Copies a repository from a server and opens it.
use alloc::{format, string::String};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::{new_project_dialog::projects_folder, sign_in_dialog, workloads_dialog};
use crate::app;
use crate::logic::{
    clone_address::{self, percent, problem, reason},
    commands,
    git::GitProcess,
    git_server,
    git_sign_in::{self, Login},
    workloads, workspace,
};
use crate::util::path;

const WIDTH: u32 = 520;
const HEIGHT: u32 = 292;
const EDGE: i32 = 24;
const TICK: u32 = 150;

#[derive(Clone, Copy)]
struct Dialog {
    window: u32,
    address: u32,
    place: u32,
    choose: u32,
    status: ui::Label,
    progress: u32,
    start: u32,
}

/// A copy that is being made.
struct Job {
    process: GitProcess,
    address: String,
    folder: String,
    login: Option<Login>,
    keep: bool,
    /// The user has stopped it. What is there of the folder gets removed.
    stopped: bool,
}

struct State {
    dialog: Option<Dialog>,
    job: Option<Job>,
    timer: u32,
    /// The place that was suggested, to notice when somebody changes it.
    suggested: String,
}

static mut STATE: State = State { dialog: None, job: None, timer: 0, suggested: String::new() };

fn state() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

pub fn show() {
    if let Some(dialog) = &state().dialog {
        return ui::Control::from_id(dialog.window).focus();
    }
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Clone Repository"), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&app().main_window());
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);
    let wide = WIDTH - 2 * EDGE as u32;
    let label = |text: &str, y: i32, height: u32| {
        let label = ui::Label::new(text);
        label.set_position(EDGE, y);
        label.set_size(wide, height);
        label.set_font_size(13);
        label.set_text_color(tc.text);
        content.add(&label);
        label
    };
    let field = |y: i32, width: u32| {
        let field = ui::TextField::new();
        field.set_position(EDGE, y);
        field.set_size(width, 32);
        content.add(&field);
        field
    };
    label(t("Address of the repository"), 20, 18);
    let address = field(42, wide);
    address.set_placeholder("https://example.org/team/project.git");
    label(t("Folder"), 88, 18);
    let place = field(110, wide - 40);
    let choose = ui::PlainButton::new("");
    choose.set_position(WIDTH as i32 - EDGE - 32, 110);
    choose.set_size(32, 32);
    choose.set_system_icon("folder-open", ui::IconType::Outline, tc.text, 18);
    choose.set_tooltip(t("Choose Folder"));
    content.add(&choose);

    let status = label("", 158, 36);
    status.set_text_color(tc.text_secondary);
    let progress = ui::ProgressBar::new(0);
    progress.set_position(EDGE, 204);
    progress.set_size(wide, 6);
    progress.set_visible(false);
    content.add(&progress);

    let button = |text: &str, x: i32, color: u32| {
        let button = ui::Button::new(text);
        button.set_position(x, HEIGHT as i32 - 52);
        button.set_size(104, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(t("Cancel"), WIDTH as i32 - EDGE - 218, tc.control_bg);
    let start = button(t("Clone"), WIDTH as i32 - EDGE - 104, tc.accent);

    let s = state();
    s.dialog = Some(Dialog {
        window: win.id(),
        address: address.id(),
        place: place.id(),
        choose: choose.id(),
        status,
        progress: progress.id(),
        start: start.id(),
    });
    s.suggested = format!("{}/", projects_folder());
    place.set_text(&s.suggested);

    address.on_text_changed(|_| suggest());
    address.on_submit(|_| begin_new());
    place.on_submit(|_| begin_new());
    start.on_click(|_| begin_new());
    choose.on_click(|_| choose_folder());
    cancel.on_click(|_| close());
    win.on_close(|_| close());
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    address.focus();
}

fn text(id: u32) -> String {
    let mut buf = [0u8; 512];
    let n = ui::Control::from_id(id).get_text(&mut buf) as usize;
    core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or("").trim().into()
}

fn say(text: &str, mark: ui::Mark) {
    if let Some(dialog) = &state().dialog {
        dialog.status.set_mark(mark);
        dialog.status.set_text(text);
    }
}

/// The part before the name, which may still be empty.
fn above(place: &str) -> &str {
    place.rsplit_once('/').map_or("", |p| p.0)
}

/// The folder gets the name of the repository until something else is entered.
fn suggest() {
    let s = state();
    let Some(dialog) = &s.dialog else { return };
    if s.job.is_none() {
        say("", ui::Mark::None);
    }
    if text(dialog.place) == s.suggested {
        let folder = String::from(above(&s.suggested));
        suggest_in(&folder);
    }
}

fn suggest_in(folder: &str) {
    let s = state();
    let Some(dialog) = &s.dialog else { return };
    let entered = text(dialog.address);
    let name = clone_address::address(&entered).and_then(clone_address::name).unwrap_or("");
    s.suggested = format!("{}/{name}", folder.trim_end_matches('/'));
    ui::Control::from_id(dialog.place).set_text(&s.suggested);
}

fn choose_folder() {
    let Some(dialog) = state().dialog else { return };
    let place = text(dialog.place);
    let before = above(&place);
    let panel = ui::FilePanel { files: false, folders: true, folder: before, title: t("Choose Folder"), ..Default::default() };
    if let Some(folder) = panel.run().pop() {
        suggest_in(&folder);
    }
}

fn close() {
    let s = state();
    if let Some(dialog) = s.dialog.take() {
        ui::Window::from_id(dialog.window).destroy();
    }
    if let Some(job) = s.job.as_mut().filter(|job| !job.stopped) {
        job.stopped = true;
        job.process.kill();
    }
}

fn begin_new() {
    let Some(dialog) = state().dialog else { return };
    let refuse = |field: u32, text: &str| {
        say(t(text), ui::Mark::Error);
        ui::Control::from_id(field).focus();
    };
    if state().job.is_some() {
        return say(t("The last copy is still being removed."), ui::Mark::Info);
    }
    let (address, mut folder) = (text(dialog.address), text(dialog.place));
    let Some(address) = clone_address::address(&address) else {
        return refuse(dialog.address, "Enter the address of a repository.");
    };
    if !workloads::ALL[workloads::GIT].installed() {
        say(t("Install Git first."), ui::Mark::Info);
        return workloads_dialog::offer(workloads::GIT);
    }
    // The own folder may only exist since Git was installed.
    if folder == state().suggested && !path::is_directory(path::parent(&folder)) {
        suggest_in(&projects_folder());
        folder = text(dialog.place);
    }
    let parent = path::parent(&folder);
    if workspace::relative(&folder, workspace::LINUX).is_none() || folder.contains(' ') {
        return refuse(dialog.place, "Choose a folder without spaces in the Linux environment.");
    }
    if !clone_address::valid_name(path::basename(&folder)) {
        return refuse(dialog.place, "Enter a name for the folder.");
    }
    if !path::is_directory(parent) {
        return refuse(dialog.place, "The folder above does not exist.");
    }
    if path::exists(&folder) {
        return refuse(dialog.place, "This folder already exists.");
    }
    begin(address, &folder, None, false);
}

fn begin(address: &str, folder: &str, login: Option<Login>, keep: bool) {
    let (parent, name) = (path::parent(folder), path::basename(folder));
    let command = format!("clone --progress --recurse-submodules -- {address} {name}");
    let process = match &login {
        Some(login) => login.run(parent, &command),
        None => GitProcess::run("", parent, &command),
    };
    let Some(process) = process else {
        return say(t("The address or the folder is too long."), ui::Mark::Error);
    };
    let s = state();
    s.job = Some(Job { process, address: address.into(), folder: folder.into(), login, keep, stopped: false });
    if s.timer == 0 {
        s.timer = ui::set_timer(TICK, poll);
    }
    working(true);
    say(t("Cloning the repository..."), ui::Mark::None);
}

/// Nothing can be entered meanwhile.
fn working(on: bool) {
    let Some(dialog) = &state().dialog else { return };
    for id in [dialog.address, dialog.place, dialog.choose, dialog.start] {
        ui::Control::from_id(id).set_enabled(!on);
    }
    let progress = ui::Control::from_id(dialog.progress);
    progress.set_state(0);
    progress.set_visible(on);
}

fn poll() {
    let s = state();
    let Some(job) = &mut s.job else {
        ui::kill_timer(core::mem::take(&mut s.timer));
        return;
    };
    job.process.poll();
    let Some(code) = job.process.check_finished() else {
        if let Some(dialog) = s.dialog.as_ref().filter(|_| !job.stopped) {
            ui::Control::from_id(dialog.progress).set_state(percent(&String::from_utf8_lossy(&job.process.output)));
        }
        return;
    };
    let Some(job) = s.job.take() else { return };
    if job.stopped {
        remove(&job.folder);
        return;
    }
    let output = String::from_utf8_lossy(&job.process.output).into_owned();
    working(false);
    if code != 0 {
        return failed(job, &output);
    }
    if let Some(login) = job.login {
        git_sign_in::accepted(&job.folder, login, job.keep);
    }
    close();
    commands::open_workspace(&job.folder, true);
}

/// Git was ended and could not tidy up itself. The folder was not there before.
fn remove(folder: &str) {
    let args = format!("rm -rf -- {}", path::basename(folder));
    let command = workspace::linux_command(path::parent(folder), "env", &args);
    if let Some(command) = command.filter(|_| path::exists(folder)) {
        anyos_std::process::spawn("/System/bin/lxe", &format!("lxe {command}"));
    }
}

fn failed(job: Job, output: &str) {
    let Some(refusal) = git_server::refused(output) else {
        let text = match problem(output) {
            Some(text) => String::from(t(text)),
            None => tf("Git says: {}", &[&reason(output)]),
        };
        return say(&text, ui::Mark::Error);
    };
    let tried = job.login.as_ref().filter(|login| login.server == refusal.server);
    let again = tried.is_some();
    let name = match git_sign_in::next(&refusal, tried) {
        Ok(login) => return begin(&job.address, &job.folder, Some(login), false),
        Err(name) => name,
    };
    let server = refusal.server;
    let status = if again { "{} did not accept the sign-in" } else { "{} wants a sign-in" };
    say(&tf(status, &[&git_server::host(&server)]), ui::Mark::Info);
    let Some(dialog) = state().dialog else { return };
    let (host, open) = (String::from(git_server::host(&server)), git_server::is_open(&server));
    let above = ui::Window::from_id(dialog.window);
    sign_in_dialog::show(&above, &host, open, &name, again, move |name, password, keep| {
        // The dialog below may be gone.
        if state().dialog.is_some() && state().job.is_none() {
            let login = Login { server: server.clone(), name: name.into(), password: password.into() };
            begin(&job.address, &job.folder, Some(login), keep);
        }
    });
}
