//! What the debug commands do, and how the session shows in the window.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;

use super::debugger::{self, Debugger, Target};
use super::debug_engine::Engine;
use super::gdb::{Breakpoint, Event, Outcome, State};
use super::{assist, build, commands, lsp, program_end, side_editor, tasks::TaskCategory, workloads};
use crate::app;
use crate::ui::{breakpoint_dialog, choice_dialog, debug_target_dialog, input_dialog, workloads_dialog};
use crate::util::path;

/// Extension of the state that `avm` keeps.
const CRASH: &str = ".crash";
const TICK: u32 = 40;
/// Data of one stop is shown together, unless an answer takes this many ticks.
const PATIENCE: u32 = 12;

/// How many entries of each kind are kept for the next start of anyOS Studio.
const REMEMBERED: usize = 60;

#[derive(Default)]
pub struct Debugging {
    pub breakpoints: Vec<Breakpoint>,
    pub watches: Vec<String>,
    pub session: Option<Debugger>,
    /// Why the program stands still.
    pub reason: String,
    /// Programs and the arguments they get, the last one at the end.
    arguments: Vec<(String, String)>,
    /// Counts the starts of debuggers that extensions bring.
    runs: u32,
    /// The profile of the last start, in projects without programs of their own.
    profile: String,
    /// A start that waits for the language server of Java.
    pub java: Option<super::java_debug::Waiting>,
    /// Start when the build is done. True stops at the first line.
    after_build: Option<Begin>,
    timer: u32,
    /// How the program ended. Its server only says that something went wrong.
    pub(super) ended: Option<u32>,
    /// The window does not show the newest data, since this many ticks.
    stale: Option<u32>,
    /// The place of the stop was not shown yet.
    arrived: bool,
    /// Lines of the open files, to move breakpoints along with the text.
    lines: Vec<(String, u32)>,
    /// File, line in the saved text and line now, of breakpoints in unsaved text.
    moved: Vec<(String, u32, u32)>,
}

impl Debugging {
    pub fn active(&self) -> bool {
        self.session.is_some()
    }

    pub fn state(&self) -> Option<State> {
        self.session.as_ref().map(|s| s.engine.view().state)
    }

    pub fn stopped(&self) -> bool {
        self.state() == Some(State::Stopped)
    }

    pub fn outcome(&self, breakpoint: &Breakpoint) -> Outcome {
        match &self.session {
            Some(session) if session.engine.view().state != State::Starting => session.engine.outcome(breakpoint),
            // Nothing is wrong with it before the program runs.
            _ => Outcome::Set(breakpoint.line),
        }
    }

    pub fn arguments(&self, program: &str) -> &str {
        self.arguments.iter().find(|a| a.0 == program).map_or("", |a| a.1.as_str())
    }
}

fn status(text: &str) {
    app().status.set_analysis_status(text);
}

fn note(text: &str) {
    app().output.append_debug_line(text);
}

// ── Next start of anyOS Studio ──────────────────────────────────────

/// Loads what belongs to the open project.
pub fn restore() {
    let s = app();
    s.debug.breakpoints = s.config.breakpoints.iter().filter(|text| in_project(text)).filter_map(|text| {
        let mut parts = text.splitn(7, '\t');
        Some(Breakpoint {
            file_path: String::from(parts.next()?),
            line: parts.next()?.parse().ok()?,
            enabled: parts.next()? == "1",
            hits: parts.next()?.parse().ok()?,
            message: String::from(parts.next()?),
            condition: String::from(parts.next()?),
            function: parts.next().unwrap_or_default().into(),
        })
    }).collect();
    s.debug.arguments = s.config.run_arguments.iter()
        .filter_map(|text| text.split_once('\t'))
        .map(|(program, arguments)| (String::from(program), String::from(arguments)))
        .collect();
    super::bookmarks::restore();
    refresh();
}

pub fn in_project(file: &str) -> bool {
    app().current_project.as_ref().is_none_or(|p| {
        file.strip_prefix(p.root.as_str()).is_some_and(|rest| rest.starts_with('/'))
    })
}

fn remember() {
    let s = app();
    let own = s.debug.breakpoints.iter().map(|b| {
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}", b.file_path, b.line, u32::from(b.enabled), b.hits, b.message, b.condition, b.function)
    });
    // The oldest ones of other projects go first.
    let mut all: Vec<String> = s.config.breakpoints.iter().filter(|b| !in_project(b)).cloned().chain(own).collect();
    all.drain(..all.len().saturating_sub(REMEMBERED));
    s.config.breakpoints = all;
    let programs = &s.debug.arguments;
    s.config.run_arguments = programs[programs.len().saturating_sub(REMEMBERED)..]
        .iter()
        .map(|a| format!("{}\t{}", a.0, a.1))
        .collect();
    s.config.save_workspace();
}

// ── Start and end ──────────────────────────────────────────────

/// What the user wants to do with the program.
#[derive(Clone, Copy, PartialEq)]
pub enum Begin {
    Debug,
    StopAtMain,
    Record,
    /// The same with every request for memory, which is slower.
    RecordMemory,
    /// Only run it, with the debugger of an extension.
    Plain,
}

impl Begin {
    pub fn records(self) -> bool {
        matches!(self, Begin::Record | Begin::RecordMemory)
    }
}

pub fn start(begin: Begin) {
    let s = app();
    if s.debug.active() {
        if !begin.records() {
            resume();
        }
        return;
    }
    if s.build_process.is_some() {
        return;
    }
    let Some(project) = s.current_project.as_ref() else {
        status(t("Open a project before debugging"));
        return;
    };
    let known = debugger::supports(project) || debugger::hosted(project);
    if !known && !begin.records() && !s.extensions.debuggers.is_empty() {
        choose_profile(begin, false);
        return;
    }
    if !known {
        status(t("Debugging is not available for this project yet"));
        return;
    }
    if commands::offer_missing_tools() {
        return;
    }
    if begin == Begin::RecordMemory && !super::profiling::counts_memory(project) {
        status(t("The use of memory can be recorded for Linux programs"));
        return;
    }
    if begin.records() && !super::profiling::supports(project) {
        status(t("Performance can be recorded for Linux programs, anyOS apps, drivers and the kernel"));
        return;
    }
    if !ready() || commands::packages_first(move || start(begin)) {
        return;
    }
    let python = debugger::runs_python(project);
    if let Some(task) = s.task_mgr.selected_build().filter(|_| !python).cloned() {
        commands::execute_task_direct(&task);
        if s.build_process.is_some() {
            s.debug.after_build = Some(begin);
        }
    } else {
        launch(begin);
    }
}

/// Whether the debugger for this project is there. Offers it if not.
pub fn ready() -> bool {
    let Some(project) = app().current_project.as_ref() else { return false };
    if !debugger::available(project) {
        status(t("Install the debugger first"));
        workloads_dialog::offer(if debugger::runs_dotnet(project) {
            workloads::DOTNET
        } else if debugger::runs_python(project) {
            workloads::PYTHON
        } else if debugger::runs_java(project) {
            super::java::tools(&project.root)
        } else if project.driver.is_some() {
            workloads::DRIVERS
        } else if project.app.is_some() {
            workloads::APPS
        } else if project.kernel {
            workloads::KERNEL
        } else if project.project_type == super::project::ProjectType::Cargo {
            workloads::RUST_TOOLS
        } else if debugger::runs_node(project) {
            workloads::NODE_TOOLS
        } else if project.project_type == super::project::ProjectType::Go {
            workloads::GO
        } else {
            workloads::C_TOOLS
        });
        return false;
    }
    true
}

/// Debugs a program that runs tests.
pub fn launch_test(program: &str, arguments: &str, folder: &str) {
    begin_session(Target::Launch { program, arguments, folder, stop_at_main: false });
}

/// Debugs a driver while its test program runs these tests.
pub fn launch_driver_test(module: &str, tests: &str) {
    begin_session(Target::Driver { module, stop_at_init: false, tests: Some(tests) });
}

/// Goes on after the build that `start` began.
pub fn build_finished(good: bool) {
    if let Some(begin) = app().debug.after_build.take() {
        if good {
            launch(begin);
        } else {
            status(t("The build failed, so nothing was started"));
        }
    }
}

fn launch(begin: Begin) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    if debugger::runs_node(project) {
        return launch_node(begin);
    }
    let dotnet = debugger::runs_dotnet(project);
    let programs = debugger::programs(project);
    if programs.is_empty() && debugger::runs_python(project) {
        return match debugger::open_script(project) {
            Some(script) => launch_python(&format!("{}{script}", super::workspace::LINUX), begin),
            None => status(t("Choose what to run first")),
        };
    }
    let selected = s.task_mgr.selected_run().and_then(|task| task.program.clone());
    match (selected.filter(|p| programs.contains(p)), programs.len()) {
        (Some(program), _) => run(&program, begin),
        (None, 0) => {
            status(t("No program found to debug"));
            s.output.show_debug_console();
            note(t(if dotnet { "The build made no program that can be started." } else { "The build made no Linux program in this project." }));
        }
        (None, 1) => run(&programs[0], begin),
        _ => choose_target(Some(begin)),
    }
}

/// Debugs what the selected run task starts, with all programs that follow.
/// Without one the open file is meant.
fn launch_node(begin: Begin) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    let (words, what) = match (s.task_mgr.selected_run(), debugger::open_script(project)) {
        (Some(task), _) => (super::subsystem::node_arguments(task), task.name.clone()),
        (None, Some(script)) => (alloc::vec![script.clone()], String::from(path::basename(&script))),
        _ => return status(t("Choose what to run first")),
    };
    let Some(folder) = super::workspace::relative(&project.root, super::workspace::LINUX) else { return };
    let words = words.iter().map(|w| w.as_str().into()).collect();
    let name = format!("{} ({what})", project.name);
    let configuration = lsp::object(&[
        ("type", "anycode-node".into()),
        ("request", "launch".into()),
        ("name", name.as_str().into()),
        ("cwd", folder.into()),
        ("runtimeExecutable", debugger::NODE.into()),
        ("runtimeArgs", anyos_std::json::Value::Array(words)),
    ]);
    launch_hosted(&name, configuration, begin);
}

/// Debugs a built C# program.
fn launch_dotnet(program: &str, begin: Begin) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    let linux = |path| super::workspace::relative(path, super::workspace::LINUX);
    let (Some(folder), Some(file)) = (linux(&project.root), linux(program)) else { return };
    let mut words = alloc::vec![file.into()];
    words.extend(super::dotnet::words(s.debug.arguments(program)).iter().map(|w| w.as_str().into()));
    let name = format!("{} ({})", project.name, path::basename(program));
    let configuration = lsp::object(&[
        ("type", "anycode-dotnet".into()),
        ("request", "launch".into()),
        ("name", name.as_str().into()),
        ("cwd", folder.into()),
        ("program", super::dotnet::HOST.into()),
        ("args", anyos_std::json::Value::Array(words)),
        ("justMyCode", anyos_std::json::Value::Bool(true)),
    ]);
    launch_hosted(&name, configuration, begin);
}

/// Debugs a Python program.
fn launch_python(program: &str, begin: Begin) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    let Some(file) = super::workspace::relative(program, super::workspace::LINUX) else { return };
    let words = super::dotnet::words(s.debug.arguments(program)).iter().map(|w| w.as_str().into()).collect();
    let name = format!("{} ({})", project.name, path::basename(program));
    // The host knows the environment of the project.
    let configuration = lsp::object(&[
        ("type", "anycode-python".into()),
        ("request", "launch".into()),
        ("name", name.as_str().into()),
        ("program", file.into()),
        ("args", anyos_std::json::Value::Array(words)),
    ]);
    launch_hosted(&name, configuration, begin);
}

/// Starts a debugger of our own in the host of the extensions.
fn launch_hosted(name: &str, configuration: anyos_std::json::Value, begin: Begin) {
    // The program reads the files from the disk.
    commands::save_all();
    if !super::extensions::prepare_debugger() {
        return status(t("The debugger cannot start"));
    }
    let run = begin_remote(name, false);
    let s = app();
    super::extensions::debug(run, name, configuration, begin, &s.debug.breakpoints, &s.debug.watches);
}

// ── Debuggers of extensions ────────────────────────────────────

/// Whether something in this window can be debugged.
pub fn possible() -> bool {
    let s = app();
    // Pages without a program run in the browser.
    if s.task_mgr.tasks.iter().any(|task| task.name == super::tasks::OPEN_PAGE) {
        return false;
    }
    s.current_project.as_ref().is_some_and(|p| debugger::hosted(p) || configurable())
}

/// Whether the user can choose what is debugged. Node.js projects have scripts
/// for that.
pub fn configurable() -> bool {
    let s = app();
    s.current_project.as_ref().is_some_and(|p| {
        debugger::supports(p) || debugger::runs_dotnet(p) || debugger::runs_python(p) || debugger::runs_java(p) || !debugger::hosted(p) && !s.extensions.debuggers.is_empty()
    })
}

/// Starts a profile of an extension. Asks if there are several, and if `ask`
/// is set even when one was used before.
pub fn choose_profile(begin: Begin, ask: bool) {
    let s = app();
    if s.debug.active() || s.build_process.is_some() {
        status(t("Something else is still running"));
        return;
    }
    let all = s.extensions.debuggers.clone();
    let last = all.iter().find(|p| p.name == s.debug.profile);
    match (&all[..], last) {
        ([], _) => status(t("No extension can debug the open file")),
        ([only], _) => run_profile(&only.name, begin),
        (_, Some(last)) if !ask => run_profile(&last.name, begin),
        _ => {
            let names: Vec<String> = all.iter().map(|p| match p.detail.as_str() {
                "" => p.name.clone(),
                detail => format!("{}  ({detail})", p.name),
            }).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            choice_dialog::show(t("Debug with Extension"), t("Profile"), &names, t("Debug"), move |index| {
                if let Some(profile) = all.get(index).filter(|_| !app().debug.active()) {
                    run_profile(&profile.name, begin);
                }
            });
        }
    }
}

fn run_profile(name: &str, begin: Begin) {
    // The debugger reads the files from the disk.
    commands::save_all();
    let s = app();
    s.debug.profile = String::from(name);
    let run = begin_remote(name, matches!(begin, Begin::Plain));
    super::extensions::debug(run, name, anyos_std::json::Value::Null, begin, &s.debug.breakpoints, &s.debug.watches);
}

/// Opens a session whose state the extension host will send.
pub fn begin_remote(name: &str, plain: bool) -> u32 {
    let s = app();
    s.debug.runs += 1;
    s.output.clear_debug_console();
    s.debug.session = Some(Debugger::of_extension(s.debug.runs, name, plain));
    s.debug.timer = ui::set_timer(TICK, poll);
    s.output.show_debug_console();
    // See the start of the extension host.
    note(t("Servers of this program can only be reached from this computer."));
    commands::switch_sidebar_view(3);
    status(t("Starting the program"));
    refresh();
    s.debug.runs
}

/// A message of the extension host about a session.
pub fn told(method: &str, params: &anyos_std::json::Value) {
    let Some(session) = &mut app().debug.session else { return };
    let Some(remote) = session.engine.remote().filter(|r| params["run"].as_i64() == Some(r.run.into())) else {
        return;
    };
    if method == "anycode/debugBegan" {
        session.name = String::from(params["name"].as_str().unwrap_or(""));
        session.attached = params["attached"].as_bool() == Some(true);
        let text = if session.plain { "Running {}" } else { "Debugging {}" };
        note(&tf(text, &[&session.name]));
    } else {
        remote.told(method, params);
    }
}

/// The extension host is gone, and its debugger with it.
pub fn host_ended() {
    if app().debug.session.as_ref().is_some_and(|s| !s.has_server()) {
        end();
        status(t("The debugger ended unexpectedly"));
    }
}

/// Asks for program and arguments. Starts it when `start` is given.
pub fn choose_target(start: Option<Begin>) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        status(t("Open a project before debugging"));
        return;
    };
    if !debugger::supports(project) && !debugger::hosted(project) && !s.extensions.debuggers.is_empty() {
        choose_profile(start.unwrap_or(Begin::Debug), true);
        return;
    }
    let mut programs = debugger::programs(project);
    if start.is_none() {
        // Arguments can be given before the first build.
        let known = s.task_mgr.tasks.iter().filter(|t| t.category == TaskCategory::Run).filter_map(|t| t.program.clone());
        for program in known {
            if !programs.contains(&program) {
                programs.push(program);
            }
        }
    }
    if programs.is_empty() {
        status(t("Build the project first"));
        return;
    }
    let old = s.task_mgr.selected_run().and_then(|task| task.program.clone());
    debug_target_dialog::show(&project.root, programs, old, start, move |program, arguments| {
        let s = app();
        let task = s.task_mgr.tasks.iter().position(|t| t.program.as_ref() == Some(&program));
        if let Some(task) = task {
            s.task_mgr.selected_run_task = task;
            commands::refresh_run_config_selector();
        }
        s.debug.arguments.retain(|a| a.0 != program);
        if !arguments.trim().is_empty() {
            s.debug.arguments.push((program.clone(), arguments));
        }
        remember();
        if let Some(begin) = start {
            run(&program, begin);
        }
    });
}

fn run(program: &str, begin: Begin) {
    let s = app();
    if s.build_process.is_some() || s.debug.active() {
        return;
    }
    let Some(project) = s.current_project.as_ref() else { return };
    if begin.records() {
        return super::profiling::run(program, s.debug.arguments(program), begin == Begin::RecordMemory);
    }
    if debugger::runs_dotnet(project) {
        return launch_dotnet(program, begin);
    }
    if debugger::runs_python(project) {
        return launch_python(program, begin);
    }
    if debugger::runs_java(project) {
        return super::java_debug::launch(program, begin);
    }
    let stop_at_main = begin == Begin::StopAtMain;
    let disk = super::kernel_project::disk(&project.root);
    let target = if project.kernel {
        Target::Kernel { program, disk: &disk, option: s.task_mgr.kernel_option(), stop_at_main }
    } else if project.driver.is_some() {
        Target::Driver {
            module: program,
            stop_at_init: stop_at_main,
            tests: s.task_mgr.driver_program_chosen().then_some(""),
        }
    } else if project.app.is_some() {
        Target::Native { program, arguments: s.debug.arguments(program), stop_at_main }
    } else {
        Target::Launch {
            program,
            arguments: s.debug.arguments(program),
            folder: &project.root,
            stop_at_main,
        }
    };
    begin_session(target);
}

/// Debugs a program of the project that runs already.
pub fn attach() {
    let s = app();
    if s.build_process.is_some() || s.debug.active() {
        status(t("Something else is still running"));
        return;
    }
    let Some(project) = s.current_project.as_ref().filter(|p| debugger::supports(p)) else {
        status(t("Debugging is not available for this project yet"));
        return;
    };
    if !debugger::available(project) {
        start(Begin::Debug);
        return;
    }
    let mut running = debugger::running(project);
    match running.len() {
        0 => status(t("No program of this project is running")),
        1 => {
            let (id, program) = running.remove(0);
            begin_session(Target::Attach { id, program: &program });
        }
        _ => {
            let names: Vec<String> = running.iter().map(|(id, p)| format!("{}  ({id})", path::basename(p))).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            choice_dialog::show(t("Attach to Program"), t("Program"), &names, t("Attach"), move |index| {
                let s = app();
                let free = s.build_process.is_none() && !s.debug.active();
                if let Some((id, program)) = running.get(index).filter(|_| free) {
                    begin_session(Target::Attach { id: *id, program });
                }
            });
        }
    }
}

/// The state that a crash of the project's driver or kernel left behind.
fn last_crash(project: &super::project::Project) -> Option<String> {
    let log = match &project.driver {
        Some(name) => String::from(super::driver_project::module(&project.root, name).trim_end_matches(".mod")),
        None if project.kernel => String::from(super::kernel_project::disk(&project.root).trim_end_matches(".img")),
        None => return None,
    };
    Some(alloc::format!("{log}{CRASH}"))
}

/// Shows variables and callers as they were at the last crash.
pub fn examine_last_crash() {
    let file = app().current_project.as_ref().and_then(last_crash).filter(|f| path::exists(f));
    if !file.is_some_and(|file| open_crash(&file)) {
        status(t("There is no crash to examine. A driver or kernel leaves one behind when it crashes in the test machine."));
    }
}

/// False if the file is something else.
pub fn open_crash(file: &str) -> bool {
    let s = app();
    let Some(project) = s.current_project.as_ref().filter(|p| file.ends_with(CRASH) && (p.driver.is_some() || p.kernel)) else {
        return false;
    };
    if s.build_process.is_some() || s.debug.active() {
        status(t("Something else is still running"));
        return true;
    }
    if !ready() {
        return true;
    }
    let program = match &project.driver {
        Some(name) => super::driver_project::module(&project.root, name),
        None => {
            let release = project.active_configuration == super::project::BuildConfiguration::Release;
            super::kernel_project::program(&project.root, release)
        }
    };
    let changed = |file: &str| {
        let mut info = [0; 7];
        (anyos_std::fs::stat(file, &mut info) == 0).then_some(info[6])
    };
    let rebuilt = changed(&program) > changed(file);
    begin_session(Target::Crash { program: &program, file, kernel: project.kernel });
    if rebuilt {
        note(t("It was built again after this crash. Lines and variables may not match."));
    }
    true
}

fn begin_session(target: Target) {
    let s = app();
    let attaching = matches!(target, Target::Attach { .. });
    let server = target.server();
    let crash = matches!(target, Target::Crash { .. });
    let machine = matches!(target, Target::Driver { .. } | Target::Kernel { .. });
    let Some((session, arguments)) = Debugger::start(target, &s.debug.breakpoints) else {
        status(t("The debugger cannot start. The path or the arguments may be too long."));
        return;
    };
    s.output.clear();
    super::commands::forget_problems();
    s.output.clear_debug_console();
    s.web.forget();
    s.build_output_buffer.clear();
    s.debug.ended = None;
    s.build_process = build::BuildProcess::spawn(server, &arguments);
    if s.build_process.is_none() {
        session.close();
        status(t("The debugger cannot start"));
        return;
    }
    s.active_task_category = Some(TaskCategory::Run);
    note(&tf("Debugging {}", &[&session.name]));
    s.debug.session = Some(session);
    if let Some(session) = &mut s.debug.session {
        if let Some(gdb) = session.engine.machine_mut() {
            gdb.low_level = s.output.shows_machine();
        }
        for watch in &s.debug.watches {
            session.engine.watch(watch);
        }
        session.engine.set_every_exception(s.config.every_exception);
    }
    s.debug.timer = ui::set_timer(TICK, poll);
    crate::start_build_timer();
    s.output.show_output();
    commands::switch_sidebar_view(3);
    status(match (attaching, machine) {
        _ if crash => t("Opening the crash"),
        (true, _) => t("Attaching to the program"),
        (_, true) => t("Starting the test machine"),
        _ => t("Starting the program"),
    });
    refresh();
}

/// Also forgets a start that waits for the build.
pub fn cancel() {
    app().debug.after_build = None;
    end();
}

/// Ends the session. The caller ends the server and with it the program.
pub fn end() {
    let s = app();
    let Some(session) = s.debug.session.take() else { return };
    session.close();
    ui::kill_timer(s.debug.timer);
    s.debug.stale = None;
    s.debug.reason.clear();
    refresh();
}

/// The exit code of the program. `code` is what its server ended with.
pub fn exit_code(code: u32) -> u32 {
    let debug = &mut app().debug;
    if let Some(session) = debug.session.as_mut().filter(|s| code != 0 && s.has_server()) {
        // The server may be gone a moment before GDB has said why.
        for _ in 0..20 {
            let (events, gone) = session.poll();
            let end = events.iter().find_map(|event| match event {
                Event::Ended(code) => Some(*code),
                _ => None,
            });
            if let Some(code) = end {
                debug.ended = code;
            }
            if end.is_some() || gone {
                break;
            }
            anyos_std::process::sleep(20);
        }
    }
    debug.ended.take().filter(|_| code != 0).unwrap_or(code)
}

/// The program and its server are gone, maybe before GDB has said so.
pub fn exited(code: u32) {
    if app().debug.session.as_ref().is_some_and(|s| s.has_server()) {
        end();
        let text = program_end::text(code);
        note(&text);
        status(&text);
    }
}

pub fn restart() {
    if app().debug.active() {
        commands::stop();
        start(Begin::Debug);
    }
}

// ── Running ────────────────────────────────────────────────────

fn with(action: impl FnOnce(&mut dyn Engine) -> bool) -> bool {
    app().debug.session.as_mut().is_some_and(|s| action(&mut *s.engine))
}

/// Asks for the value under the pointer. `assist::show_value` gets it.
pub fn peek(line: &str, column: u32) -> bool {
    let Some(expression) = super::gdb::expression_at(line, column as usize) else { return false };
    with(|gdb| gdb.peek(expression))
}

pub fn resume() {
    with(|e| e.resume());
}

pub fn pause() {
    with(|e| e.pause());
}

pub fn step_over() {
    if app().debug.active() {
        with(|e| e.step_over());
    } else {
        start(Begin::StopAtMain);
    }
}

pub fn step_into() {
    if app().debug.active() {
        with(|e| e.step_into());
    } else {
        start(Begin::StopAtMain);
    }
}

pub fn step_out() {
    if app().debug.stopped() && !with(|e| e.step_out()) {
        status(t("This is the outermost function"));
    }
}

pub fn run_to_cursor() {
    side_editor::lead();
    let s = app();
    let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) else { return };
    let (line, _) = s.editor_view.get_cursor(s.file_mgr.active);
    if !with(|gdb| gdb.run_to(&file, line)) {
        status(t("Pause the program first"));
    }
}

/// The program goes on at the line of the caret later. What is between does not
/// run, or runs once more.
pub fn jump_to_cursor() {
    side_editor::lead();
    let s = app();
    let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) else { return };
    let (line, _) = s.editor_view.get_cursor(s.file_mgr.active);
    if !with(|gdb| gdb.jump_to(&file, line)) {
        status(t("Pause the program first"));
    }
}

/// Asks for a function where the program shall stop.
pub fn add_function() {
    let text = input_dialog::Text {
        title: t("Break at Function"),
        label: t("Name of the function"),
        value: "",
        accept: t("Add"),
    };
    input_dialog::show(text, |name| {
        let function = name.trim().trim_end_matches("()").replace('\t', " ");
        let list = &mut app().debug.breakpoints;
        if function.is_empty() || list.iter().any(|b| b.function == function) {
            return;
        }
        let root = app().current_project.as_ref().map_or(String::new(), |p| format!("{}/", p.root));
        list.push(Breakpoint { file_path: root, enabled: true, function, ..Default::default() });
        breakpoints_changed();
    });
}

/// What happened to a variable that is watched.
fn changed(touched: &super::debug_engine::Touched) -> String {
    match &touched.values {
        Some((old, new)) => tf("{} changed from {} to {}", &[&touched.name, old, new]),
        None if touched.gone => tf("{} no longer exists", &[&touched.name]),
        // Java tells it before it writes the new value.
        None => tf("{} is about to change", &[&touched.name]),
    }
}

fn poll() {
    let s = app();
    let Some(session) = &mut s.debug.session else { return };
    let (events, gone) = session.poll();
    let mut show = false;
    let mut over = None;
    for event in events {
        match event {
            Event::Stopped(reason) => {
                assist::forget_value();
                s.debug.reason = match &session.engine.view().touched {
                    Some(touched) => changed(touched),
                    None => String::from(t(&reason)),
                };
                s.debug.arrived = true;
                status(&s.debug.reason);
                // The program's window may cover the code.
                libanyui_client::focus_by_tid(anyos_std::process::getpid());
                show = true;
            }
            Event::Running => {
                assist::forget_value();
                s.debug.reason.clear();
                status(t("The program runs"));
                show = true;
            }
            Event::Changed => show = true,
            Event::Message(text) => s.output.append(&text),
            Event::Refused => status(t("The debugger cannot watch this value")),
            Event::CannotJump => status(t("The program can only go on within the function where it stands")),
            Event::Console(text) => {
                super::commands::program_wrote(&text);
                s.output.append_debug(&text)
            }
            Event::Value(name, value) => assist::show_value(&name, value),
            Event::Ended(code) => {
                s.debug.ended = code;
                over = Some(match code {
                    Some(code) => program_end::text(code),
                    None => String::from(t("The program was ended")),
                })
            }
            Event::Failed(text) => {
                s.output.show_debug_console();
                over = Some(tf("Debugging failed: {}", &[&text]));
            }
        }
    }
    if over.is_none() && gone {
        s.output.show_debug_console();
        over = Some(String::from(t("The debugger ended unexpectedly")));
    }
    if let Some(text) = over {
        note(&text);
        status(&text);
        // The server ends by itself after the program. Its last output is
        // still to come, only a failed session has to be ended here.
        let running = session.has_server() && (session.engine.view().state != State::Ended || gone);
        end();
        if running {
            commands::stop();
        }
        return;
    }
    if show && s.debug.stale.is_none() {
        s.debug.stale = Some(0);
    }
    let busy = s.debug.stopped() && s.debug.session.as_ref().is_some_and(|d| d.engine.busy());
    match &mut s.debug.stale {
        Some(ticks) if busy && *ticks < PATIENCE => *ticks += 1,
        Some(_) => {
            s.debug.stale = None;
            if core::mem::take(&mut s.debug.arrived) && s.debug.stopped() {
                arrive();
            }
            refresh();
        }
        None => {}
    }
}

// ── Showing ────────────────────────────────────────────────────

/// Shows where the program stopped. In a library without source text the
/// first caller with source is more useful. After a panic, it is the first
/// one that does not belong to handling it. After any failure, the project's
/// own code is more useful than a library.
fn arrive() {
    let s = app();
    let Some(session) = &mut s.debug.session else { return };
    let known = |f: &&super::gdb::Frame| !f.file_path.is_empty() && path::exists(&f.file_path);
    let view = session.engine.view();
    let root = s.current_project.as_ref().map_or("", |p| p.root.as_str());
    let own = |f: &&super::gdb::Frame| f.file_path.strip_prefix(root).is_some_and(|rest| !root.is_empty() && rest.starts_with('/'));
    let failed = view.failed || view.aborted;
    let ours = view.frames.iter().filter(|f| failed && own(f) && !(view.aborted && f.handles_failure())).find(known);
    let cause = view.frames.iter().filter(|f| view.aborted && !f.handles_failure()).find(known);
    let here = || view.current_frame().filter(known);
    if let Some(frame) = ours.or(cause).or_else(here).or_else(|| view.frames.iter().find(known)).cloned() {
        if frame.level != view.frame {
            session.engine.select_frame(frame.level);
        }
        // Who types there would go on writing in the source text.
        let typing = [&s.output.debug_input, &s.run_panel.watch_input].into_iter().find(|field| field.has_focus());
        open(&frame.file_path, frame.line);
        if let Some(field) = typing {
            field.focus();
        }
    }
}

fn open(file: &str, line: u32) {
    assist::open_at(file, lsp::Position { line, column: 0 });
}

pub fn show_frame(level: u32) {
    let s = app();
    let Some(session) = &mut s.debug.session else { return };
    session.engine.select_frame(level);
    if let Some(frame) = session.engine.view().current_frame().cloned() {
        if path::exists(&frame.file_path) {
            open(&frame.file_path, frame.line);
        } else {
            status(t("There is no source text for this function"));
        }
    }
    refresh_marks();
}

pub fn show_thread(id: u32) {
    let s = app();
    if let Some(session) = &mut s.debug.session {
        session.engine.select_thread(id);
        s.debug.arrived = true;
        s.debug.stale = Some(0);
    }
}

pub fn show_breakpoint(index: usize) {
    if let Some(b) = app().debug.breakpoints.get(index).filter(|b| b.function.is_empty()).cloned() {
        open(&b.file_path, b.line);
    }
}

pub fn refresh() {
    let s = app();
    s.run_panel.update_debug(&s.debug);
    s.machine_panel.update(s.debug.session.as_ref().and_then(|d| d.engine.machine()));
    refresh_marks();
    commands::update_action_state();
}

pub fn refresh_marks() {
    let s = app();
    for (files, view) in [(&s.file_mgr, &s.editor_view), (&s.side_file_mgr, &s.side_editor_view)] {
        for (index, file) in files.files.iter().enumerate() {
            if let Some(editor) = view.editor_widget(index) {
                editor.set_marks(&marks(&s.debug, &file.path));
                let values = values(&s.debug, &file.path, editor);
                let stopped = !values.is_empty();
                // While a text is edited its old notes move along.
                let notes = if stopped { Some(values) } else { super::assist::uses_of(&file.path, file.version) };
                if let Some(notes) = notes {
                    editor.set_notes(&notes);
                    editor.set_notes_clickable(!stopped);
                }
            }
        }
    }
}

/// The values of variables behind the lines of the shown function.
fn values(debug: &Debugging, file: &str, editor: &ui::TextEditor) -> Vec<(u32, String)> {
    let view = debug.session.as_ref().map(|s| s.engine.view()).filter(|v| v.is_stopped());
    let Some(view) = view else { return Vec::new() };
    let Some(frame) = view.current_frame().filter(|f| f.file_path == file) else { return Vec::new() };
    let known = view.locals.iter().filter(|v| !v.missing);
    let list: Vec<(&str, &str)> = known.map(|v| (v.name.as_str(), v.value.as_str())).collect();
    let text = editor.text_bytes().and_then(|t| String::from_utf8(t).ok()).unwrap_or_default();
    let comment = super::language::language_for_filename(crate::util::path::basename(file)).id.line_comment();
    super::inline_values::notes(&text, frame.line as usize, &list, comment)
}

fn marks(debug: &Debugging, file: &str) -> Vec<(u32, u32)> {
    let noted = app().bookmarks.iter().filter(|b| b.file == file);
    let mut marks: Vec<(u32, u32)> = noted.map(|b| (b.line, ui::MARK_NOTED)).collect();
    for b in debug.breakpoints.iter().filter(|b| b.file_path == file) {
        let outcome = debug.outcome(b);
        let mut kind = ui::MARK_SET;
        if !b.enabled || !matches!(outcome, Outcome::Set(_)) {
            kind |= ui::MARK_IDLE;
        }
        if b.special() {
            kind |= ui::MARK_CONDITION;
        }
        marks.push((b.line, kind));
    }
    if let Some(view) = debug.session.as_ref().map(|s| s.engine.view()).filter(|v| v.is_stopped()) {
        if let Some(frame) = view.current_frame().filter(|f| f.file_path == file) {
            let kind = if frame.level == 0 { ui::MARK_HERE } else { ui::MARK_CALLER };
            marks.push((frame.line, kind));
        }
    }
    marks
}

// ── Breakpoints ────────────────────────────────────────────────

fn breakpoints_changed() {
    let s = app();
    if let Some(session) = &mut s.debug.session {
        session.engine.set_breakpoints(&s.debug.breakpoints);
    }
    remember();
    refresh();
}

pub fn toggle_breakpoint(file: &str, line: u32) {
    let list = &mut app().debug.breakpoints;
    match list.iter().position(|b| b.file_path == file && b.line == line) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(Breakpoint {
            file_path: String::from(file),
            line,
            enabled: true,
            ..Default::default()
        }),
    }
    breakpoints_changed();
}

fn caret() -> Option<(String, u32)> {
    let file = side_editor::active_file().filter(|f| !f.is_untitled)?;
    Some((file.path.clone(), side_editor::active_text()?.cursor().0))
}

pub fn toggle_breakpoint_at_cursor() {
    match caret() {
        Some((file, line)) => toggle_breakpoint(&file, line),
        None => status(t("Save the file before setting a breakpoint")),
    }
}

pub fn edit_breakpoint_at_cursor() {
    let Some((file, line)) = caret() else {
        status(t("Save the file before setting a breakpoint"));
        return;
    };
    let find = |b: &Breakpoint| b.file_path == file && b.line == line;
    if !app().debug.breakpoints.iter().any(find) {
        toggle_breakpoint(&file, line);
    }
    if let Some(index) = app().debug.breakpoints.iter().position(find) {
        edit_breakpoint(index);
    }
}

pub fn edit_breakpoint(index: usize) {
    let Some(b) = app().debug.breakpoints.get(index).cloned() else { return };
    breakpoint_dialog::show(&b.clone(), move |new| {
        if let Some(found) = app().debug.breakpoints.iter_mut().find(|x| **x == b) {
            *found = new;
            breakpoints_changed();
        }
    });
}

pub fn enable_breakpoint(index: usize) {
    if let Some(b) = app().debug.breakpoints.get_mut(index) {
        b.enabled = !b.enabled;
        breakpoints_changed();
    }
}

pub fn remove_breakpoint(index: usize) {
    let list = &mut app().debug.breakpoints;
    if index < list.len() {
        list.remove(index);
        breakpoints_changed();
    }
}

/// Rust and Go always stop at a panic, a kernel has no exceptions of that kind.
pub fn knows_exceptions() -> bool {
    app().current_project.as_ref().is_some_and(|p| {
        !p.kernel && p.driver.is_none() && !matches!(p.project_type, super::project::ProjectType::Cargo | super::project::ProjectType::RustFolder | super::project::ProjectType::Go)
    })
}

/// Stop at every exception, or only at those that nothing handles.
pub fn toggle_exceptions() {
    let s = app();
    s.config.every_exception = !s.config.every_exception;
    let on = s.config.every_exception;
    s.config.save();
    if let Some(session) = &mut s.debug.session {
        session.engine.set_every_exception(on);
    }
    status(t(if on { "The program stops at every exception" } else { "The program stops only at exceptions that nothing handles" }));
    refresh();
}

/// Stops the program as soon as this variable gets another value.
pub fn stop_on_change(path: &str) {
    if !with(|e| e.stop_on_change(path)) {
        status(t("The debugger cannot watch this value"));
    }
}

pub fn forget_change(id: u32) {
    with(|e| {
        e.forget_change(id);
        true
    });
    refresh();
}

pub fn remove_all_breakpoints() {
    app().debug.breakpoints.clear();
    breakpoints_changed();
}

/// Keeps breakpoints at their text when lines come or go above them.
pub fn text_changed(index: usize) {
    let s = app();
    let Some(file) = s.file_mgr.files.get(index).map(|f| f.path.clone()) else { return };
    let Some(editor) = s.editor_view.editor_widget(index) else { return };
    let count = editor.line_count();
    let Some(known) = s.debug.lines.iter_mut().find(|l| l.0 == file) else { return };
    let before = core::mem::replace(&mut known.1, count);
    if before == count {
        return;
    }
    let (row, column) = editor.cursor();
    // Enter at the very start of a line pushes its text down.
    let pushed = count > before && column == 0 && {
        let start = (row + before).saturating_sub(count) as usize;
        let text = assist::editor_text(index);
        text.is_some_and(|t| t.split('\n').nth(start).is_some_and(|l| l.trim().is_empty()))
    };
    follow_text(&file, &|line| super::gdb::moved(line, before, count, row, pushed));
}

/// A tool has replaced the text as a whole and knows where its lines went.
pub fn text_replaced(index: usize, to: &dyn Fn(u32) -> u32) {
    let s = app();
    let Some(file) = s.file_mgr.files.get(index).map(|f| f.path.clone()) else { return };
    let Some(editor) = s.editor_view.editor_widget(index) else { return };
    if let Some(known) = s.debug.lines.iter_mut().find(|l| l.0 == file) {
        known.1 = editor.line_count();
    }
    follow_text(&file, to);
}

fn follow_text(file: &str, to: &dyn Fn(u32) -> u32) {
    let s = app();
    super::bookmarks::moved(file, to);
    let mut changed = false;
    let mut moved = Vec::new();
    for b in s.debug.breakpoints.iter_mut().filter(|b| b.file_path == file) {
        let line = to(b.line);
        let known = s.debug.moved.iter().find(|m| m.0 == file && m.2 == b.line);
        moved.push((String::from(file), known.map_or(b.line, |m| m.1), line));
        changed |= line != b.line;
        b.line = line;
    }
    text_saved(file);
    s.debug.moved.append(&mut moved);
    if changed {
        let mut seen: Vec<(String, u32)> = Vec::new();
        s.debug.breakpoints.retain(|b| {
            let key = (b.file_path.clone(), b.line);
            let new = !seen.contains(&key);
            seen.push(key);
            new
        });
        breakpoints_changed();
    }
}

/// The breakpoints stay where they are now.
pub fn text_saved(file: &str) {
    app().debug.moved.retain(|m| m.0 != file);
}

/// The saved text counts again, so breakpoints return to their lines in it.
pub fn text_discarded(file: &str) {
    let s = app();
    let mut changed = false;
    for b in s.debug.breakpoints.iter_mut().filter(|b| b.file_path == file) {
        if let Some(m) = s.debug.moved.iter().find(|m| m.0 == file && m.2 == b.line) {
            changed |= b.line != m.1;
            b.line = m.1;
        }
    }
    text_saved(file);
    if changed {
        breakpoints_changed();
    }
}

/// An editor shows this file from now on.
pub fn opened(index: usize) {
    let s = app();
    let Some(file) = s.file_mgr.files.get(index).map(|f| f.path.clone()) else { return };
    let Some(editor) = s.editor_view.editor_widget(index) else { return };
    let count = editor.line_count();
    s.debug.lines.retain(|l| l.0 != file);
    text_saved(&file);
    s.debug.lines.push((file.clone(), count));
    editor.set_marks(&marks(&s.debug, &file));
    super::testing::refresh_lines();
}

// ── Values ─────────────────────────────────────────────────────

pub fn add_watch(expression: &str) {
    let s = app();
    let expression = expression.trim();
    if expression.is_empty() || s.debug.watches.iter().any(|w| w == expression) {
        return;
    }
    s.debug.watches.push(String::from(expression));
    if let Some(session) = &mut s.debug.session {
        session.engine.watch(expression);
    }
    refresh();
}

/// Watches a variable of the list under the name that the program uses.
pub fn watch_variable(path: &str) {
    fn find<'a>(list: &'a [super::gdb::Variable], path: &str) -> Option<&'a super::gdb::Variable> {
        list.iter().find_map(|v| if v.path == path { Some(v) } else { find(&v.children, path) })
    }
    let known = app().debug.session.as_ref().and_then(|s| {
        let view = s.engine.view();
        find(&view.locals, path).or_else(|| find(&view.watches, path)).map(|v| v.expression.clone())
    });
    match known.filter(|e| !e.is_empty()) {
        Some(expression) => add_watch(&expression),
        None => add_watch(&path.replace('/', ".")),
    }
}

pub fn remove_watch(expression: &str) {
    let s = app();
    s.debug.watches.retain(|w| w != expression);
    if let Some(session) = &mut s.debug.session {
        session.engine.unwatch(expression);
    }
    refresh();
}

pub fn set_open(path: &str, open: bool) {
    if let Some(session) = &mut app().debug.session {
        session.engine.set_open(path, open);
    }
}

pub fn change_value(path: &str, name: &str, value: &str) {
    let path = String::from(path);
    input_dialog::show(
        input_dialog::Text {
            title: t("Change Value"),
            label: &tf("New value for {}", &[&name]),
            value,
            accept: t("Change"),
        },
        move |text| {
            if !text.is_empty() {
                with(|gdb| gdb.assign(&path, text));
            }
        },
    );
}

pub fn command(text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    note(&format!("> {text}"));
    match &mut app().debug.session {
        Some(session) => session.engine.command(text),
        None => note(t("No program is being debugged.")),
    }
}

pub fn show_machine(visible: bool) {
    let s = app();
    if let Some(session) = &mut s.debug.session {
        if let Some(gdb) = session.engine.machine_mut().filter(|g| g.low_level != visible) {
            gdb.low_level = visible;
            gdb.look_closer();
        }
    }
}

pub fn show_memory(at: &str) {
    if let Some(gdb) = app().debug.session.as_mut().and_then(|s| s.engine.machine_mut()) {
        gdb.show_memory(at);
    }
}
