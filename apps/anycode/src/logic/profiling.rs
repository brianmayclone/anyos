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
use super::driver_project::{self, TESTER};
use super::linux_tool::LinuxTool;
use super::lsp::Position;
use super::profile::{self, Function, Place, Places, Profile};
use super::project::Project;
use super::tasks::TaskCategory;
use super::workspace;
use crate::app;
use crate::util::path;

const PROFILER: &str = "/System/bin/profiler";
/// Finds function and line of an address. Every compiler brings it along.
const FINDER: &str = "/usr/bin/addr2line";
const TICK: u32 = 50;

/// Addresses of one file that wait for their names.
struct Search {
    file: String,
    /// For drivers, whose sections all begin at zero.
    section: Option<String>,
    /// The address in the file and in memory.
    addresses: Vec<(u64, u64)>,
}

pub struct Profiling {
    recording: String,
    program: String,
    kind: Kind,
    pub profile: Option<Profile>,
    places: Places,
    searches: Vec<Search>,
    tool: Option<LinuxTool>,
    answer: Vec<u8>,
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

fn status(text: &str) {
    app().status.set_analysis_status(text);
}

/// The list of addresses, in the home folder that only this user may enter.
fn list() -> String {
    format!("/home/lxe-{}/.anycode-{}.addresses", process::getuid(), process::getpid())
}

pub fn run(program: &str, arguments: &str) {
    let s = app();
    if s.build_process.is_some() || s.debug.active() {
        return;
    }
    let Some(project) = s.current_project.as_ref() else { return };
    if !path::exists(&format!("{}{FINDER}", workspace::LINUX)) {
        return crate::ui::workloads_dialog::offer(super::workloads::C_TOOLS);
    }
    let recording = format!("{}/anycode-{}.profile", s.config.temp_dir.trim_end_matches('/'), process::getpid());
    let kind = match (&project.driver, &project.app) {
        (Some(_), _) => Kind::Driver,
        (_, Some(_)) => Kind::Native,
        _ if project.kernel => Kind::Kernel,
        _ => Kind::Linux,
    };
    let command = if kind == Kind::Driver {
        Some(format!("driver {program} - {recording}"))
    } else if kind == Kind::Kernel {
        Some(format!("kernel {} - {recording}", super::kernel_project::disk(&project.root)))
    } else if kind == Kind::Native {
        Some(format!("{recording} {program}"))
    } else {
        let inside = |file: &str| workspace::relative(file, workspace::LINUX).map(String::from);
        inside(program).zip(inside(&project.root)).map(|(program, folder)| {
            let name = path::basename(&program);
            format!("{recording} --linux {name} /System/bin/lxe run --user /usr/bin/env -C {folder} {program}")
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
    s.build_output_buffer.clear();
    s.build_process = BuildProcess::spawn(if matches!(kind, Kind::Driver | Kind::Kernel) { TESTER } else { PROFILER }, &command);
    if s.build_process.is_none() {
        return status(t("The program cannot be started. The path or the arguments may be too long."));
    }
    s.active_task_category = Some(TaskCategory::Run);
    s.profiling = Some(Profiling {
        recording,
        program: String::from(program),
        kind,
        profile: None,
        places: Places::new(),
        searches: Vec::new(),
        tool: None,
        answer: Vec::new(),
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
    let data = super::file_manager::read_file(&profiling.recording);
    fs::unlink(&profiling.recording);
    let profile = data.and_then(|data| Profile::parse(&data)).filter(|p| !p.samples.is_empty() || !p.calls.is_empty() || !p.events.is_empty());
    s.output.show_performance();
    let Some(mut profile) = profile else {
        s.profiling = None;
        s.performance_panel.wait(t("The recording is empty. The program ended too early or did not start."));
        status(t("Nothing was recorded"));
        return true;
    };
    profiling.searches = if profiling.kind == Kind::Driver {
        driver_searches(&mut profile, &profiling.program, &mut profiling.places)
    } else {
        if profiling.kind == Kind::Kernel {
            profile.mark_driver(|_| false);
        }
        searches(&profile, &profiling.program, profiling.kind != Kind::Linux, &mut profiling.places)
    };
    s.performance_panel.offer_driver(profile.driver_ticks((0, u64::MAX)) > 0);
    profiling.profile = Some(profile);
    profiling.timer = ui::set_timer(TICK, find_names);
    s.performance_panel.unmark();
    s.performance_panel.wait(t("Looking up the names of the functions..."));
    status("");
    true
}

/// The project closes, or a new recording begins.
pub fn forget() {
    let s = app();
    if let Some(profiling) = s.profiling.take() {
        if profiling.timer != 0 {
            ui::kill_timer(profiling.timer);
        }
        if let Some(tool) = &profiling.tool {
            tool.kill();
        }
        fs::unlink(&profiling.recording);
        s.performance_panel.wait("");
    }
}

/// Sorts the addresses by the files they belong to. What belongs to no file
/// gets a name at once.
fn searches(profile: &Profile, program: &str, native: bool, places: &mut Places) -> Vec<Search> {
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
            places.insert(address, unknown(t("Code of the system"), ""));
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
    let sections = super::file_manager::read_file(module).and_then(|f| profile::sections(&f)).unwrap_or_default();
    // Loaded again, a driver is somewhere else.
    let mut parts = Vec::new();
    for driver in profile.drivers.iter().filter(|d| path::basename(module).strip_suffix(".mod") == Some(d.name.as_str())) {
        for ((name, size), start) in sections.iter().zip(&driver.sections) {
            if name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
                parts.push((name.clone(), *start, *size));
            }
        }
    }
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
    if let Some(tool) = &profiling.tool {
        let ended = tool.ended();
        let mut data = tool.read();
        while ended && !data.is_empty() {
            profiling.answer.append(&mut data);
            data = tool.read();
        }
        profiling.answer.append(&mut data);
        if !ended {
            return;
        }
        profiling.tool = None;
        let found = profile::places(&String::from_utf8_lossy(&core::mem::take(&mut profiling.answer)));
        if let Some(search) = profiling.searches.pop() {
            for (inside, address) in search.addresses {
                if let Some(place) = found.get(&inside) {
                    profiling.places.insert(address, place.clone());
                }
            }
        }
    }
    while let Some(search) = profiling.searches.last() {
        let section = search.section.as_ref().map_or(String::new(), |s| format!("-j {s} "));
        let file = if profiling.kind != Kind::Linux {
            workspace::relative(&search.file, workspace::LINUX).map(String::from)
        } else {
            Some(search.file.clone())
        };
        let text: Vec<String> = search.addresses.iter().map(|a| format!("{:x}", a.0)).collect();
        let written = super::file_manager::write_file(&format!("{}{}", workspace::LINUX, list()), text.join("\n").as_bytes());
        profiling.tool = file.filter(|_| written).and_then(|file| {
            LinuxTool::start("names", &format!("run --user {FINDER} -a -i -f -C {section}-e {file} @{}", list()))
        });
        if profiling.tool.is_some() {
            return;
        }
        profiling.searches.pop();
    }
    fs::unlink(&format!("{}{}", workspace::LINUX, list()));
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
    s.performance_panel.show(profile, &profiling.functions, tree, &profiling.places, part);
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
