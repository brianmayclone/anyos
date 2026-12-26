//! Choose groups of development tools, see their size and install them.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use crate::logic::{
    assist,
    installer::{self, Outcome},
    workloads::{self, Failure, Size, Step, ALL, SCENARIOS},
};

const WIDTH: u32 = 560;
const ROW: u32 = 54;
const FOOTER: u32 = 112;
/// Room for one open group and the headers of the others.
const LIST: u32 = 346;

#[derive(PartialEq)]
enum Phase {
    Choose,
    /// The size for the choice is being looked up.
    Measure,
    Install,
}

struct Row {
    index: usize,
    check: ui::Checkbox,
    state: ui::Label,
}

struct Dialog {
    window: u32,
    intro: ui::Label,
    list: ui::ScrollView,
    groups: Vec<ui::Expander>,
    rows: Vec<Row>,
    status: ui::Label,
    progress: ui::ProgressBar,
    cancel: ui::Button,
    install: ui::Button,
}

// The job goes on when the window is closed, so it is kept separately.
struct State {
    dialog: Option<Dialog>,
    phase: Phase,
    chosen: Vec<usize>,
    changed: bool,
    size: Option<Size>,
    timer: u32,
    /// Folder of a new project that is built when its tools are there.
    new_project: Option<String>,
}

static mut STATE: State = State {
    dialog: None,
    phase: Phase::Choose,
    chosen: Vec::new(),
    changed: false,
    size: None,
    timer: 0,
    new_project: None,
};

fn state() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

/// Opens the dialog with one workload chosen.
pub fn offer(index: usize) {
    open_with(index);
    if !ALL[index].installed() && !state().chosen.contains(&index) {
        choose(index, true);
    }
}

/// The same for a project that was just made. It is built afterwards.
pub fn offer_for_new(needed: &[usize], root: &str) {
    needed.iter().for_each(|index| offer(*index));
    state().new_project = Some(String::from(root));
}

/// Opens the dialog with the tools for the open project in view.
pub fn show() {
    let project = crate::app().current_project.as_ref();
    open_with(project.and_then(crate::logic::subsystem::workload_for).unwrap_or(workloads::C_TOOLS));
}

fn open_with(index: usize) {
    let s = state();
    s.new_project = None;
    if let Some(dialog) = &s.dialog {
        ui::Control::from_id(dialog.window).focus();
        unfold(index, false);
        return;
    }
    let tc = ui::theme::colors();
    let height = 48 + LIST + FOOTER;
    let win = ui::Window::new(t("Install Tools"), -1, -1, WIDTH, height);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let intro = ui::Label::new("");
    intro.set_position(24, 20);
    intro.set_size(WIDTH - 48, 18);
    intro.set_text_color(tc.text_secondary);
    content.add(&intro);

    let list = ui::ScrollView::new();
    list.set_position(16, 48);
    list.set_size(WIDTH - 32, LIST);
    list.set_color(tc.editor_bg);
    content.add(&list);
    let mut rows: Vec<Row> = Vec::new();
    let mut groups = Vec::new();
    for scenario in SCENARIOS {
        let group = ui::Expander::new(t(scenario.title));
        group.set_dock(ui::DOCK_TOP);
        // The header, the rows and the space around them.
        group.set_size(WIDTH - 32, 32 + scenario.members.len() as u32 * ROW + 14);
        group.set_margin(0, 0, 0, 8);
        group.set_font_size(14);
        list.add(&group);
        for (line, index) in scenario.members.iter().copied().enumerate() {
            rows.push(row(&group, index, line as i32 * ROW as i32 + 6));
        }
        groups.push(group);
    }

    let foot = height as i32 - FOOTER as i32;
    let status = ui::Label::new("");
    status.set_position(24, foot + 10);
    status.set_size(WIDTH - 48, 18);
    status.set_text_color(tc.text_secondary);
    content.add(&status);
    let progress = ui::ProgressBar::new(0);
    progress.set_position(24, foot + 36);
    progress.set_size(WIDTH - 48, 6);
    progress.set_visible(false);
    content.add(&progress);

    let button = |text: &str, x: i32, color: u32| {
        let b = ui::Button::new(text);
        b.set_position(x, foot + 60);
        b.set_size(116, 32);
        b.set_color(color);
        content.add(&b);
        b
    };
    let cancel = button(t("Close"), WIDTH as i32 - 24 - 116 - 10 - 116, tc.control_bg);
    let install = button(t("Install"), WIDTH as i32 - 24 - 116, tc.accent);
    cancel.on_click(move |_| {
        if state().phase != Phase::Install {
            ui::Window::from_id(id).destroy();
            closed();
        } else if installer::can_cancel() {
            installer::cancel();
        }
    });
    install.on_click(|_| begin());
    win.on_close(|_| closed());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
            closed();
        }
    });

    s.dialog = Some(Dialog { window: id, intro, list, groups, rows, status, progress, cancel, install });
    if s.phase != Phase::Install {
        s.chosen.clear();
        s.size = None;
        s.changed = false;
    }
    unfold(index, true);
    refresh("");
    if s.phase == Phase::Install {
        tick();
    }
}

/// Shows the group of a workload, and only that one if `alone` is set.
fn unfold(index: usize, alone: bool) {
    let Some(d) = &state().dialog else { return };
    for (scenario, group) in SCENARIOS.iter().zip(&d.groups) {
        let wanted = scenario.members.contains(&index);
        if wanted || alone {
            group.set_expanded(wanted);
        }
    }
    // The one that is meant may lie below the edge.
    let place = SCENARIOS.iter().enumerate().find_map(|(g, s)| Some((g, s.members.iter().position(|m| *m == index)?)));
    if let Some((group, line)) = place.filter(|_| alone) {
        let end = group as i32 * 40 + 32 + 6 + (line as i32 + 1) * ROW as i32 + 14;
        d.list.set_scroll_offsets(0, (end - LIST as i32).max(0));
    }
}

/// "Go" as a word means something else in other languages.
fn title_of(workload: &workloads::Workload) -> &'static str {
    if workload.title == "Go" { workload.title } else { t(workload.title) }
}

/// One workload in its group.
fn row(group: &ui::Expander, index: usize, y: i32) -> Row {
    let tc = ui::theme::colors();
    let workload = &ALL[index];
    let check = ui::Checkbox::new("");
    check.set_position(6, y + 11);
    check.set_size(24, 24);
    check.set_tooltip(title_of(workload));
    group.add(&check);
    if let Some(icon) = ui::Icon::system(workload.icon, ui::IconType::Outline, tc.accent, 26) {
        let image = icon.into_image_view(26, 26);
        image.set_position(42, y + 10);
        group.add(&image);
    }
    let title = ui::Label::new(title_of(workload));
    title.set_position(84, y + 3);
    title.set_size(300, 20);
    title.set_font_size(15);
    title.set_text_color(tc.text);
    group.add(&title);
    let detail = ui::Label::new(t(workload.detail));
    detail.set_position(84, y + 24);
    detail.set_size(330, 18);
    detail.set_font_size(12);
    detail.set_text_color(tc.text_secondary);
    group.add(&detail);
    let state = ui::Label::new("");
    state.set_position(WIDTH as i32 - 32 - 20 - 110 - 6, y + 14);
    state.set_size(110, 18);
    state.set_font_size(12);
    state.set_text_align(ui::TEXT_ALIGN_RIGHT);
    state.set_text_color(tc.text_secondary);
    group.add(&state);
    check.on_checked_changed(move |e| choose(index, e.checked));
    Row { index, check, state }
}

fn closed() {
    state().dialog = None;
}

fn choose(index: usize, checked: bool) {
    let s = state();
    if s.phase == Phase::Install {
        return;
    }
    s.chosen.retain(|&i| i != index);
    if checked {
        s.chosen.push(index);
        s.chosen.sort_unstable();
    }
    s.changed = true;
    s.size = None;
    watch();
    tick();
}

fn watch() {
    let s = state();
    if s.timer == 0 {
        s.timer = ui::set_timer(120, tick);
    }
}

fn begin() {
    install(false);
}

/// Installs what is chosen. `agreed` tells that the user has just accepted the
/// license of the tools that have one.
fn install(agreed: bool) {
    let s = state();
    let mut needs = workloads::needs(&s.chosen);
    needs.agreed = agreed;
    if s.phase != Phase::Choose || needs.is_empty() {
        return;
    }
    if needs.asks_for_license() {
        return super::license_dialog::ask(|| install(true));
    }
    // Language servers are Linux programs and would block the installation.
    assist::stop();
    if installer::start(&needs, true) {
        s.phase = Phase::Install;
        s.changed = false;
        watch();
        refresh("");
        tick();
    } else {
        assist::restart();
        refresh(t("The installation could not be started."));
    }
}

fn tick() {
    let s = state();
    if let Some(outcome) = installer::outcome() {
        s.phase = Phase::Choose;
        match outcome {
            Outcome::Planned(size) => {
                if !s.changed {
                    s.size = size;
                    refresh(&size_text(size));
                }
            }
            Outcome::Installed => finished(t("The tools are ready."), true),
            Outcome::Failed(reason, detail) => finished(&failure_text(reason, &detail), false),
        }
    }
    if s.phase == Phase::Choose && s.changed {
        s.changed = false;
        let needs = workloads::needs(&s.chosen);
        if needs.is_empty() {
            refresh("");
        } else if installer::start(&needs, false) {
            s.phase = Phase::Measure;
            refresh(t("Looking up the size..."));
        } else {
            refresh(&size_text(None));
        }
    }
    if s.phase == Phase::Install {
        show_progress();
    } else if s.phase == Phase::Choose && !installer::busy() && s.timer != 0 {
        ui::kill_timer(s.timer);
        s.timer = 0;
    }
}

fn introduce(d: &Dialog, linux: bool) {
    d.intro.set_text(t(if linux {
        "The tools are installed in the Linux environment of anyOS."
    } else {
        "The Linux environment of anyOS is still missing. It is installed first."
    }));
}

fn show_progress() {
    let (step, percent) = installer::state();
    let text = match step {
        _ if installer::blocked() => t("Please close other Linux programs to continue."),
        _ if installer::setting_up() => t("Setting up the Linux environment..."),
        Step::Prepare => t("Preparing..."),
        Step::Download => t("Downloading..."),
        Step::Install => t("Installing..."),
        Step::Build => t("Building the code assistance. This takes a few minutes."),
    };
    crate::app().status.set_analysis_status(&format!("{text} {percent} %"));
    if let Some(d) = &state().dialog {
        introduce(d, !installer::setting_up());
        d.status.set_text(text);
        d.progress.set_state(percent);
        d.cancel.set_enabled(installer::can_cancel());
    }
}

fn finished(message: &str, installed: bool) {
    let s = state();
    s.size = None;
    if installed {
        s.chosen.clear();
        super::toolchain::refresh();
    }
    if installed {
        // The open project may be ready to build now.
        crate::logic::commands::refresh_project_metadata();
        crate::logic::commands::update_status();
        match crate::app().current_project.as_ref().map(|p| p.root.clone()) {
            Some(root) => crate::logic::commands::find_repository(&root),
            None => crate::app().git_panel.show_no_repo(),
        }
    }
    assist::restart();
    if crate::app().sidebar_view == 6 {
        crate::logic::extensions::show();
    }
    crate::app().status.set_analysis_status(message);
    refresh(message);
    if installed {
        let new = s.new_project.take();
        let project = crate::app().current_project.as_ref();
        let ready = project.is_some_and(|p| new.as_ref() == Some(&p.root) && crate::logic::subsystem::missing_for(p).is_none());
        if ready {
            // The output of the build is behind the dialog.
            if let Some(dialog) = &s.dialog {
                ui::Window::from_id(dialog.window).destroy();
            }
            closed();
            crate::logic::commands::build();
        }
    }
}

fn size_text(size: Option<Size>) -> String {
    match size {
        Some(size) => tf(
            "Download {}, {} on disk",
            &[&workloads::readable(size.download), &workloads::readable(size.disk)],
        ),
        None => String::from(t("The size is not known without a package list.")),
    }
}

fn failure_text(reason: Failure, detail: &str) -> String {
    let text = match reason {
        Failure::Cancelled => t("Cancelled. Nothing was changed."),
        Failure::NotApproved => t("The installation was not approved."),
        Failure::NoSpace => t("There is not enough space on the disk."),
        Failure::InUse => t("Other Linux programs are still running. Please close them and try again."),
        Failure::Names => t("These tools need a system disk that distinguishes upper and lower case."),
        Failure::Network => t("The download failed. Please check the network connection."),
        Failure::Failed => t("The installation failed."),
    };
    // Known reasons have their own text, others are named by lxe.
    if reason == Failure::Failed && !detail.is_empty() {
        let detail = detail.split_once(": ").map_or(detail, |d| d.1);
        return format!("{text} {detail}.");
    }
    String::from(text)
}

/// Brings all controls in line with the state.
fn refresh(message: &str) {
    let s = state();
    let Some(d) = &s.dialog else {
        return;
    };
    let installing = s.phase == Phase::Install;
    for (scenario, group) in SCENARIOS.iter().zip(&d.groups) {
        let count = |test: &dyn Fn(usize) -> bool| scenario.members.iter().filter(|i| test(**i)).count();
        let ready = count(&|i| ALL[i].installed());
        // A closed group still tells what is chosen in it.
        let state = match count(&|i| s.chosen.contains(&i)) {
            0 if ready == scenario.members.len() => String::from(t("Installed")),
            0 if ready == 0 => String::new(),
            0 => tf("{} of {} installed", &[&ready, &scenario.members.len()]),
            chosen => tf("{} chosen", &[&chosen]),
        };
        let title = t(scenario.title);
        group.set_text(&if state.is_empty() { String::from(title) } else { format!("{title}   ·   {state}") });
    }
    for row in &d.rows {
        let index = row.index;
        let installed = ALL[index].installed();
        row.state.set_text(if installed { t("Installed") } else { "" });
        row.check.set_state((installed || s.chosen.contains(&index)) as u32);
        row.check.set_enabled(!installed && !installing);
    }
    if !installing {
        introduce(d, crate::logic::linux_base::ready());
    }
    d.status.set_text(message);
    d.progress.set_visible(installing);
    d.cancel.set_text(t(if installing { "Cancel" } else { "Close" }));
    d.cancel.set_enabled(true);
    d.install.set_enabled(s.phase == Phase::Choose && !s.chosen.is_empty());
}
