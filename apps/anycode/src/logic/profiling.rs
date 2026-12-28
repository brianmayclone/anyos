//! Records what a program of the project spends its time on, and shows it.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{
    fs,
    i18n::{t, tf},
    process,
};
use libanyui_client as ui;

use super::assist;
use super::build::BuildProcess;
use super::commands;
use super::debugging::{self, Begin};
use super::driver_project::{self, TESTER};
use super::lsp::Position;
use super::memory_tool;
use super::names::{self, Finder, Search, FINDER};
use super::profile::{self, Function, Place, Places, Profile};
use super::project::Project;
use super::tasks::TaskCategory;
use super::workspace;
use crate::app;
use crate::util::path;

const PROFILER: &str = "/System/bin/profiler";
const TICK: u32 = 50;
/// Extension of saved recordings.
const KIND: &str = "profile";

pub struct Profiling {
    recording: String,
    /// Counts the memory, and has its numbers next to it.
    library: Option<String>,
    /// Its contents once it has ended.
    data: Vec<u8>,
    program: String,
    kind: Kind,
    pub profile: Option<Profile>,
    places: Places,
    finder: Option<Finder>,
    timer: u32,
    pub functions: Vec<Function>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Linux,
    Native,
    /// These run in the test machine, which records them.
    Driver,
    Kernel,
}

pub fn supports(project: &Project) -> bool {
    match project.driver {
        Some(_) => driver_project::can_test(),
        None if project.kernel => path::exists(TESTER),
        None => path::exists(PROFILER),
    }
}

/// Programs of anyOS itself, drivers and the kernel have their own memory.
pub fn counts_memory(project: &Project) -> bool {
    project.driver.is_none() && project.app.is_none() && !project.kernel
}

/// Records the same once more.
pub fn again() {
    let memory = app().profiling.as_ref().and_then(|p| p.profile.as_ref()).is_some_and(|p| p.uses.is_some());
    debugging::start(if memory { Begin::RecordMemory } else { Begin::Record });
}

fn status(text: &str) {
    app().status.set_analysis_status(text);
}

/// `memory` also counts who asks for how much.
pub fn run(program: &str, arguments: &str, memory: bool) {
    let s = app();
    if s.build_process.is_some() || s.debug.active() {
        return;
    }
    let Some(project) = s.current_project.as_ref() else { return };
    if !path::exists(&format!("{}{FINDER}", workspace::LINUX)) {
        return crate::ui::workloads_dialog::offer(super::workloads::C_TOOLS);
    }
    let library = if memory {
        let Some(library) = memory_tool::ready(program, arguments) else { return };
        Some(library)
    } else {
        None
    };
    let Some(folder) = super::temp_folder::ask() else { return };
    let recording = format!("{folder}/anycode-{}.profile", process::getpid());
    let kind = match (&project.driver, &project.app) {
        (Some(_), _) => Kind::Driver,
        (_, Some(_)) => Kind::Native,
        _ if project.kernel => Kind::Kernel,
        _ => Kind::Linux,
    };
    let command = if kind == Kind::Driver {
        let option = if s.task_mgr.driver_program_chosen() { " --test" } else { "" };
        Some(format!("driver {program} - {recording}{option}"))
    } else if kind == Kind::Kernel {
        Some(format!("kernel {} - {recording}{}", super::kernel_project::disk(&project.root), s.task_mgr.kernel_option()))
    } else if kind == Kind::Native {
        Some(format!("{recording} {program}"))
    } else {
        let inside = |file: &str| workspace::relative(file, workspace::LINUX).map(String::from);
        inside(program).zip(inside(&project.root)).map(|(program, folder)| {
            let name = path::basename(&program);
            let first = library.as_ref().map_or(String::new(), |l| format!("LD_PRELOAD={l} "));
            format!("{recording} --linux {name} {} /usr/bin/env -C {folder} {first}{program}", workspace::launcher(project.graphical))
        })
    };
    let Some(mut command) = command.filter(|_| !program.contains(' ')) else {
        return status(t("The program cannot be started. The path or the arguments may be too long."));
    };
    if !arguments.trim().is_empty() {
        command.push(' ');
        command.push_str(arguments.trim());
    }
    if command.len() > 240 {
        return status(t("The program cannot be started. The path or the arguments may be too long."));
    }
    forget();
    s.output.clear();
    commands::forget_problems();
    s.build_output_buffer.clear();
    s.build_process = BuildProcess::spawn(if matches!(kind, Kind::Driver | Kind::Kernel) { TESTER } else { PROFILER }, &command);
    if s.build_process.is_none() {
        return status(t("The program cannot be started. The path or the arguments may be too long."));
    }
    s.active_task_category = Some(TaskCategory::Run);
    s.profiling = Some(Profiling {
        recording,
        library,
        data: Vec::new(),
        program: String::from(program),
        kind,
        profile: None,
        places: Places::new(),
        finder: None,
        timer: 0,
        functions: Vec::new(),
    });
    crate::start_build_timer();
    s.performance_panel.wait(&tf("Recording {}. The result appears when the program ends or you stop it.", &[&path::basename(program)]));
    s.output.show_output();
    status(t("Recording performance"));
    commands::update_action_state();
}

/// The recording is over. True if there was one.
pub fn ended() -> bool {
    let s = app();
    let Some(profiling) = s.profiling.as_mut().filter(|p| p.profile.is_none()) else { return false };
    profiling.data = super::file_manager::read_file(&profiling.recording).unwrap_or_default();
    fs::unlink(&profiling.recording);
    let library = profiling.library.take();
    let uses = library.as_ref().and_then(|l| memory_tool::result(l));
    if let Some(uses) = &uses {
        profiling.data = profile::with_uses(&profiling.data, uses);
    }
    let profile = Profile::parse(&profiling.data).filter(has_something);
    s.output.show_performance();
    let Some(mut profile) = profile else {
        s.profiling = None;
        s.performance_panel.wait(t("The recording is empty. The program ended too early or did not start."));
        status(t("Nothing was recorded"));
        return true;
    };
    if library.is_some() && uses.is_none() {
        // Such programs cannot be asked, Go makes them for example.
        s.profiling = None;
        s.performance_panel.wait(t("Nothing was counted. The program must use the memory functions of the C library."));
        status(t("Nothing was recorded"));
        return true;
    }
    let searches = if profiling.kind == Kind::Driver {
        driver_searches(&mut profile, &profiling.program, &mut profiling.places)
    } else {
        if profiling.kind == Kind::Kernel {
            profile.mark_driver(|_| false);
        }
        searches(&profile, &profiling.program, profiling.kind, &mut profiling.places)
    };
    let places = core::mem::take(&mut profiling.places);
    profiling.finder = Some(Finder::new("profile", searches, places, profiling.kind == Kind::Linux));
    s.performance_panel.offer_driver(profile.driver_ticks((0, u64::MAX)) > 0);
    profiling.profile = Some(profile);
    profiling.timer = ui::set_timer(TICK, find_names);
    s.performance_panel.unmark();
    s.performance_panel.wait(t("Looking up the names of the functions..."));
    status("");
    true
}

fn has_something(profile: &Profile) -> bool {
    !profile.samples.is_empty() || profile.uses.is_some() || !profile.calls.is_empty() || !profile.events.is_empty()
}

/// Keeps the recording with the names of its functions.
pub fn save() {
    let s = app();
    let Some(profiling) = s.profiling.as_ref().filter(|p| p.timer == 0) else { return };
    let Some(profile) = &profiling.profile else { return };
    let machine = matches!(profiling.kind, Kind::Driver | Kind::Kernel);
    let data = profile.to_save(&profiling.data, machine, &profiling.program, &profiling.places);
    let name = path::basename(&profiling.program);
    let name = format!("{}.{KIND}", name.rsplit_once('.').map_or(name, |n| n.0));
    let panel = ui::FilePanel { save: true, files: true, folder: &folder(), name: &name, title: t("Save Recording"), kinds: KIND, ..Default::default() };
    let Some(file) = panel.run().pop() else { return };
    if super::file_manager::write_file(&file, &data) {
        commands::refresh_explorer();
        status(&tf("Saved {}", &[&path::basename(&file)]));
    } else {
        status(t("Could not save the file"));
    }
}

/// Shows a recording that was saved, also without its project.
pub fn load() {
    let panel = ui::FilePanel { files: true, folder: &folder(), title: t("Open Recording"), kinds: KIND, ..Default::default() };
    let Some(file) = panel.run().pop() else { return };
    if !open_file(&file) {
        status(t("This file is not a recording"));
    }
}

/// False if the file is something else.
pub fn open_file(file: &str) -> bool {
    if !file.ends_with(&format!(".{KIND}")) {
        return false;
    }
    let data = super::file_manager::read_file(file).unwrap_or_default();
    let Some(mut profile) = Profile::parse(&data).filter(has_something) else { return false };
    if app().build_process.is_some() {
        status(t("Something else is still running"));
        return true;
    }
    let saved = profile.saved.take().unwrap_or_default();
    forget();
    let s = app();
    s.performance_panel.offer_driver(profile.driver_ticks((0, u64::MAX)) > 0);
    s.performance_panel.unmark();
    s.profiling = Some(Profiling {
        recording: String::new(),
        library: None,
        data,
        program: saved.program,
        kind: if saved.machine { Kind::Driver } else { Kind::Linux },
        profile: Some(profile),
        places: saved.places,
        finder: None,
        timer: 0,
        functions: Vec::new(),
    });
    show();
    s.output.show_performance();
    status(path::basename(file));
    true
}

/// Where recordings are kept: next to the project.
fn folder() -> String {
    match &app().current_project {
        Some(project) => project.root.clone(),
        None => crate::ui::new_project_dialog::projects_folder(),
    }
}

/// The project closes, or a new recording begins.
pub fn forget() {
    let s = app();
    memory_tool::cancel();
    if let Some(profiling) = s.profiling.take() {
        if profiling.timer != 0 {
            ui::kill_timer(profiling.timer);
        }
        if !profiling.recording.is_empty() {
            fs::unlink(&profiling.recording);
        }
        s.performance_panel.wait("");
    }
}

/// Sorts the addresses by the files they belong to. What belongs to no file
/// gets a name at once.
fn searches(profile: &Profile, program: &str, kind: Kind, places: &mut Places) -> Vec<Search> {
    let native = kind != Kind::Linux;
    let mut files: Vec<(Search, Vec<(u64, u64, u64)>)> = Vec::new();
    let mut add = |file: String| {
        let host = if native { file.clone() } else { format!("{}{file}", workspace::LINUX) };
        let segments = profile::segments(&head(&host));
        files.push((Search { file, section: None, addresses: Vec::new() }, segments));
    };
    if native {
        add(String::from(program));
    } else {
        profile.modules.iter().for_each(|m| add(m.file.clone()));
    }
    for address in profile.addresses() {
        let mut found = false;
        for (i, (search, segments)) in files.iter_mut().enumerate() {
            let inside = if native {
                profile::fixed_address(address, segments).then_some(address)
            } else {
                profile::file_address(address, &profile.modules[i], segments)
            };
            if let Some(inside) = inside {
                search.addresses.push((inside, address));
                places.insert(address, unknown(t("Unknown code in {}"), &search.file));
                found = true;
                break;
            }
        }
        if !found {
            // The libraries of anyOS have no names inside.
            let library = profile.modules.iter().find(|m| native && m.holds(address));
            let text = match library {
                Some(_) => t("Code of {}"),
                // The start before the kernel, and what runs on it.
                None if kind == Kind::Kernel => t("Firmware and programs"),
                None => t("Code of the system"),
            };
            places.insert(address, unknown(text, library.map_or("", |m| &m.file)));
        }
    }
    files.into_iter().map(|f| f.0).filter(|s| !s.addresses.is_empty() && !s.file.contains(' ')).collect()
}

/// The driver under test has its names in its file, and the test machine has put
/// those of the kernel next to it.
fn driver_searches(profile: &mut Profile, module: &str, places: &mut Places) -> Vec<Search> {
    let symbols = format!("{}/kernel.sym", path::parent(module));
    let mut out = alloc::vec![Search { file: symbols.clone(), section: None, addresses: Vec::new() }];
    let kernel = profile::segments(&head(&symbols));
    // Loaded again, a driver is somewhere else.
    let name = path::basename(module).strip_suffix(".mod");
    let loads: Vec<_> = profile.drivers.iter().filter(|d| name == Some(d.name.as_str())).map(|d| d.sections.clone()).collect();
    let parts = names::parts(module, &loads);
    let part = |address: u64| parts.iter().find(|p| address.checked_sub(p.1).is_some_and(|at| at < p.2));
    profile.mark_driver(|address| part(address).is_some());
    for address in profile.addresses() {
        let (text, search) = if let Some((name, start, _)) = part(address) {
            let known = out.iter().position(|s| s.section.as_ref() == Some(name));
            let index = known.unwrap_or_else(|| {
                out.push(Search { file: String::from(module), section: Some(name.clone()), addresses: Vec::new() });
                out.len() - 1
            });
            (unknown(t("Unknown code in {}"), module), Some((index, address - start)))
        } else if profile::fixed_address(address, &kernel) {
            (unknown(t("Code of the system"), ""), Some((0, address)))
        } else {
            (unknown(t("Code of the system"), ""), None)
        };
        places.insert(address, text);
        if let Some((index, inside)) = search {
            out[index].addresses.push((inside, address));
        }
    }
    out.retain(|s| !s.addresses.is_empty() && !s.file.contains(' '));
    out
}

/// Shown until, or unless, a better name is found.
fn unknown(text: &str, file: &str) -> Vec<Place> {
    alloc::vec![Place { function: text.replace("{}", path::basename(file)), ..Default::default() }]
}

fn head(file: &str) -> Vec<u8> {
    let mut data = alloc::vec![0; 4096];
    let fd = fs::open(file, 0);
    if fd == u32::MAX {
        return Vec::new();
    }
    let n = fs::read(fd, &mut data);
    fs::close(fd);
    data.truncate(if n == u32::MAX { 0 } else { n as usize });
    data
}

/// Asks for the names of one file after the other.
fn find_names() {
    let s = app();
    let Some(profiling) = &mut s.profiling else { return };
    if !profiling.finder.as_mut().is_none_or(Finder::poll) {
        return;
    }
    if let Some(mut finder) = profiling.finder.take() {
        profiling.places = core::mem::take(&mut finder.places);
    }
    ui::kill_timer(profiling.timer);
    profiling.timer = 0;
    show();
}

/// Shows the chosen part of the recording.
pub fn show() {
    let s = app();
    let Some(profiling) = s.profiling.as_mut().filter(|p| p.timer == 0) else { return };
    let Some(profile) = &profiling.profile else { return };
    let part = s.performance_panel.part(profile.length());
    let only_driver = s.performance_panel.only_driver();
    profiling.functions = profile.functions(part, &profiling.places, only_driver);
    let tree = profile.tree(part, &profiling.places, only_driver);
    let machine = matches!(profiling.kind, Kind::Driver | Kind::Kernel);
    s.performance_panel.show(profile, &profiling.functions, tree, &profiling.places, part, machine);
}

/// Goes to the most expensive line of a function.
pub fn open(index: usize) {
    if let Some(function) = app().profiling.as_ref().and_then(|p| p.functions.get(index)) {
        go_to(&function.file, function.line);
    }
}

/// Goes to a source line, which the compiler may name as Linux sees it.
pub fn go_to(file: &str, line: u32) {
    let inside = format!("{}{file}", workspace::LINUX);
    // A driver is compiled in its folder and names its files from there.
    let below = app().current_project.as_ref().map(|p| format!("{}/{file}", p.root));
    let found = [Some(inside), below, Some(String::from(file))].into_iter().flatten().find(|f| path::exists(f));
    match found.filter(|_| !file.is_empty() && line > 0) {
        Some(file) => assist::open_at(&file, Position { line: line - 1, column: 0 }),
        None => status(t("There is no source text for this function")),
    }
}
