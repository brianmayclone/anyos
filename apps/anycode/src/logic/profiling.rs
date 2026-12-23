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
    /// The address in the file and in memory.
    addresses: Vec<(u64, u64)>,
}

pub struct Profiling {
    recording: String,
    program: String,
    native: bool,
    pub profile: Option<Profile>,
    places: Places,
    searches: Vec<Search>,
    tool: Option<LinuxTool>,
    answer: Vec<u8>,
    timer: u32,
    pub functions: Vec<Function>,
}

pub fn supports(project: &Project) -> bool {
    project.driver.is_none() && !project.kernel && path::exists(PROFILER)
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
    let native = project.app.is_some();
    let command = if native {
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
    s.build_process = BuildProcess::spawn(PROFILER, &command);
    if s.build_process.is_none() {
        return status(t("The program cannot be started. The path or the arguments may be too long."));
    }
    s.active_task_category = Some(TaskCategory::Run);
    s.profiling = Some(Profiling {
        recording,
        program: String::from(program),
        native,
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
    let profile = data.and_then(|data| Profile::parse(&data)).filter(|p| !p.samples.is_empty() || !p.calls.is_empty());
    s.output.show_performance();
    let Some(profile) = profile else {
        s.profiling = None;
        s.performance_panel.wait(t("The recording is empty. The program ended too early or did not start."));
        status(t("Nothing was recorded"));
        return true;
    };
    profiling.searches = searches(&profile, &profiling.program, profiling.native, &mut profiling.places);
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
        files.push((Search { file, addresses: Vec::new() }, segments));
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
        let file = if profiling.native {
            workspace::relative(&search.file, workspace::LINUX).map(String::from)
        } else {
            Some(search.file.clone())
        };
        let text: Vec<String> = search.addresses.iter().map(|a| format!("{:x}", a.0)).collect();
        let written = super::file_manager::write_file(&format!("{}{}", workspace::LINUX, list()), text.join("\n").as_bytes());
        profiling.tool = file.filter(|_| written).and_then(|file| {
            LinuxTool::start("names", &format!("run --user {FINDER} -a -i -f -C -e {file} @{}", list()))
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
    profiling.functions = profile.functions(part, &profiling.places);
    s.performance_panel.show(profile, &profiling.functions, part);
}

/// Goes to the most expensive line of a function.
pub fn open(index: usize) {
    let Some(function) = app().profiling.as_ref().and_then(|p| p.functions.get(index)) else { return };
    let inside = format!("{}{}", workspace::LINUX, function.file);
    let file = if path::exists(&inside) { inside } else { function.file.clone() };
    if function.file.is_empty() || function.line == 0 || !path::exists(&file) {
        return status(t("There is no source text for this function"));
    }
    assist::open_at(&file, Position { line: function.line - 1, column: 0 });
}
