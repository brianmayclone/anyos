//! Build, run, test and stop, and what is started for that.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::app;
use crate::logic::{
    app_project, build, debugging, driver_project, kernel_project, project, python, subsystem,
    tasks, web_project,
};
use crate::ui::notebook_view;
use crate::util::path;
use crate::AppState;
use super::{
    find_repository, open_file, persist_session, refresh_editor_diagnostics,
    refresh_project_metadata, repair_node_generated_files_on_open, restore_node_packages, save_all,
    save_project_files, update_action_state, update_status,
};

/// Says so when a driver for the running kernel would be of no use, because
/// anyOS was updated and has not started again.
pub(super) fn restart_due() -> bool {
    let s = app();
    let driver = s.current_project.as_ref().is_some_and(|p| p.driver.is_some());
    if !driver || !driver_project::outdated(&running_kernel()) {
        return false;
    }
    s.output.show_output();
    s.output.clear();
    for line in [
        "anyOS was updated, but the previous version still runs.",
        "A driver built now would not start. Restart the computer first.",
        "If this message returns, install the update again.",
    ] {
        s.output.append_line(t(line));
    }
    s.status.set_analysis_status(t("Restart the computer to go on with drivers"));
    true
}

fn running_kernel() -> String {
    anyos_std::sys::kernel_source().map_or(String::new(), |kernel| kernel.id)
}

/// Without its tools, a project has no tasks. Shows how to get them.
/// Says what keeps the project from being built. False when nothing does.
pub fn offer_missing_tools() -> bool {
    if restart_due() {
        return true;
    }
    let s = app();
    if let Some(project) = s.current_project.as_ref().filter(|p| p.driver.is_some()) {
        // The folder may have been deleted meanwhile.
        driver_project::provide_interface(&project.root, &running_kernel());
    }
    if s.current_project.as_ref().is_some_and(|p| subsystem::rust_project(p) || active_rust_file(s))
        && !subsystem::rust(&s.config)
    {
        crate::ui::workloads_dialog::offer(crate::logic::workloads::RUST_TOOLS);
        return true;
    }
    let missing = s.current_project.as_ref().and_then(crate::logic::subsystem::missing_for);
    let Some(index) = missing.filter(|_| s.task_mgr.hint.is_some()) else { return false };
    crate::ui::workloads_dialog::offer(index);
    true
}

/// Builds as a part of something larger. False if there is nothing to wait for.
pub fn build_step() -> bool {
    let s = app();
    let Some(task) = s.task_mgr.selected_build().filter(|_| s.build_process.is_none()).cloned() else { return false };
    execute_task_direct(&task);
    s.build_process.is_some()
}

pub fn build() {
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before building");
        update_action_state();
        return;
    }
    if offer_missing_tools() {
        return;
    }
    if let Some(hint) = s.task_mgr.hint.filter(|_| !active_rust_file(s)) {
        s.output.show_output();
        s.output.append_line(anyos_std::i18n::t(hint));
        return;
    }
    // Try task manager first
    if let Some(task) = s.task_mgr.selected_build() {
        let task_clone = task.clone();
        execute_task_direct(&task_clone);
        return;
    }
    if s.current_project.as_ref().is_some_and(crate::logic::debugger::runs_python) {
        s.status.set_analysis_status(anyos_std::i18n::t("This project needs no packages"));
        return;
    }
    if !can_use_legacy_build_fallback(s) {
        s.status
            .set_analysis_status("This project has nothing to build");
        s.output.show_output();
        s.output
            .append_line("[Build] No valid build task was detected for this project.");
        s.output
            .append_line("[Build] Choose Build > Install Tools to set up a compiler.");
        return;
    }
    // Legacy fallback
    if let Some(ref proj) = s.current_project {
        s.output.clear();
        s.diagnostics.clear();
        s.build_output_buffer.clear();
        s.debug.ended = None;
        let active_file = s
            .file_mgr
            .active_file()
            .map(|f| f.path.as_str())
            .unwrap_or("");
        let (cmd, args) = if let Some(ca) =
            s.build_rules
                .build_command(active_file, &proj.root, &s.config)
        {
            ca
        } else if active_file.ends_with(".rs") {
            s.output.show_output();
            s.output.append_line(t(
                "Open a short Rust project path without spaces in your home or Linux folder.",
            ));
            return;
        } else {
            build::build_command(proj.build_type, &s.config)
        };
        let msg = format!("$ {}", path::basename(&cmd));
        s.output.append_line(&msg);
        s.output.show_output();
        anyos_std::fs::chdir(&proj.root);
        s.build_process = build::BuildProcess::spawn(&cmd, &args);
        s.active_task_category = Some(tasks::TaskCategory::Build);
        if s.build_process.is_some() {
            crate::start_build_timer();
        }
        update_action_state();
    }
}

/// The arguments that the user gave for this program.
fn with_arguments(mut task: tasks::Task) -> tasks::Task {
    let own = task.program.as_ref().map_or("", |p| app().debug.arguments(p).trim());
    if !own.is_empty() {
        let cargo = task.toolchain == tasks::ToolchainKind::Cargo;
        let own = format!("{}{own}", if cargo { " -- " } else { " " });
        task.args.push_str(&own);
        task.display_label.push_str(&own);
    }
    task
}

/// Asks before the packages of a project are downloaded, then goes on.
/// False if there is nothing to wait for.
pub fn packages_first(go_on: impl Fn() + 'static) -> bool {
    let t = anyos_std::i18n::t;
    let Some(project) = app().current_project.as_ref() else { return false };
    let node = crate::logic::debugger::runs_node(project) && web_project::needs_packages(&project.root);
    if !node && !(crate::logic::debugger::runs_python(project) && python::needs_packages(&project.root)) {
        return false;
    }
    let go_on = alloc::rc::Rc::new(go_on);
    crate::ui::confirm_dialog::ask(
        t("Install Packages"),
        t("Install the packages of this project first?"),
        t(if node {
            "They are downloaded from the npm registry and stay in the folder of the project. Some run a program of their own to set themselves up."
        } else {
            "They are downloaded from the Python Package Index and stay in the folder of the project."
        }),
        t("Install"),
        move || {
            // A new list of packages may have come since the project was opened.
            refresh_project_metadata();
            if node {
                restore_node_packages();
            } else {
                build();
            }
            let go_on = go_on.clone();
            let runs = app().build_process.is_some();
            app().after_packages = runs.then(|| -> alloc::boxed::Box<dyn Fn()> { alloc::boxed::Box::new(move || go_on()) });
        },
    );
    true
}

/// A server with tools waits for an assistant, so a window plays that part.
fn try_tools() -> bool {
    let s = app();
    let Some(p) = s.current_project.as_ref().filter(|p| crate::logic::debugger::runs_python(p) && python::serves_tools(&p.root)) else {
        return false;
    };
    let selected = s.task_mgr.selected_run().and_then(|task| task.program.as_deref());
    if selected.is_some_and(|program| path::basename(program) != "server.py") {
        return false;
    }
    if !crate::logic::workloads::ALL[crate::logic::workloads::PYTHON].installed() {
        return false;
    }
    let Some(folder) = crate::logic::workspace::relative(&p.root, crate::logic::workspace::LINUX) else { return false };
    if !crate::logic::linux_tool::home_ready() {
        return false;
    }
    let command = format!("run --user /usr/bin/env -C {folder} {} -u server.py", python::interpreter(&p.root));
    crate::ui::mcp_window::show(&p.name, command);
    true
}

/// Shows the page that is being edited, or else the first one.
fn open_page(task: &tasks::Task) {
    save_all();
    let edited = app().file_mgr.active_file().map(|f| f.path.clone());
    let inside = |f: &String| f.ends_with(".html") && f.strip_prefix(task.working_dir.as_str()).is_some_and(|f| f.starts_with('/'));
    let file = edited.filter(inside).unwrap_or_else(|| path::join(&task.working_dir, &task.args));
    anyos_std::process::launch_app_async(&task.command, &format!("Surf file://{file}"));
}

/// A started program has written something.
pub fn program_wrote(text: &str) {
    if app().web.hear(text) {
        update_action_state();
    }
}

/// Shows what the running program serves.
pub fn open_served_page() {
    if let Some(address) = app().web.address() {
        crate::logic::extensions::open_page(address);
    }
}

/// The environment of the project has changed.
fn packages_installed(root: &str) {
    if app().current_project.as_ref().is_some_and(crate::logic::debugger::runs_python) {
        python::packages_installed(root);
    }
    refresh_project_metadata();
    crate::logic::assist::restart();
}

pub fn run() {
    if let Some(view) = notebook_view::active() {
        return view.run_all();
    }
    run_project();
}

/// Builds if that is needed and runs the chosen program.
pub fn run_project() {
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before running");
        update_action_state();
        return;
    }
    if offer_missing_tools() {
        return;
    }
    if packages_first(run_project) {
        return;
    }
    if try_tools() {
        return;
    }
    if let Some(task_clone) = s.task_mgr.selected_run().cloned() {
        if task_clone.name == tasks::OPEN_PAGE {
            return open_page(&task_clone);
        }
        repair_node_generated_files_on_open();
        // Starting an old version after a change would only be confusing.
        let build = s.task_mgr.selected_build().cloned();
        let compiled = s.current_project.as_ref().is_some_and(|p| matches!(p.project_type, project::ProjectType::CMake | project::ProjectType::Go | project::ProjectType::Java));
        if let Some(build) = build.filter(|_| compiled || matches!(task_clone.name.as_str(), subsystem::LOAD_DRIVER | subsystem::TEST_DRIVER | subsystem::RUN_DRIVER_PROGRAM | subsystem::RUN_APP | subsystem::RUN_KERNEL | subsystem::RUN_KERNEL_PARALLEL)) {
            execute_task_direct(&build);
            s.run_after_build = s.build_process.is_some().then(|| with_arguments(task_clone));
            return;
        }
        execute_task_direct(&with_arguments(task_clone));
        return;
    }
    let script = s.current_project.as_ref().and_then(|p| {
        let script = crate::logic::debugger::open_script(p).filter(|f| !f.contains(' '))?;
        if crate::logic::debugger::runs_python(p) {
            let words = format!("{} -u {script}", python::interpreter(&p.root));
            return subsystem::linux_task(p, crate::logic::tasks::TaskCategory::Run, "env", &words);
        }
        subsystem::linux_task(p, crate::logic::tasks::TaskCategory::Run, "node", &script)
    });
    if let Some(task) = script {
        execute_task_direct(&task);
        return;
    }
    if !s.extensions.debuggers.is_empty() {
        debugging::choose_profile(debugging::Begin::Plain, false);
        return;
    }
    s.status.set_analysis_status(t("Choose what to run first"));
    if !s.task_mgr.tasks.is_empty() {
        return;
    }
    if !can_use_legacy_build_fallback(s) {
        s.output.show_output();
        s.output
            .append_line("[Run] No runnable target was detected for this project.");
        s.output
            .append_line("[Run] Select or configure a Run task in the Run and Debug panel.");
        return;
    }
    // Legacy fallback for old workspaces without detected tasks.
    if let Some(ref proj) = s.current_project {
        s.output.clear();
        let active_file = s
            .file_mgr
            .active_file()
            .map(|f| f.path.as_str())
            .unwrap_or("");
        let (cmd, args) = if let Some(ca) =
            s.build_rules
                .run_command(active_file, &proj.root, &s.config)
        {
            ca
        } else if active_file.ends_with(".rs") {
            s.output.show_output();
            s.output.append_line(t(
                "Open a short Rust project path without spaces in your home or Linux folder.",
            ));
            return;
        } else {
            build::run_command(proj.build_type, &s.config)
        };
        let msg = format!("$ {}", path::basename(&cmd));
        s.output.append_line(&msg);
        s.output.show_output();
        anyos_std::fs::chdir(&proj.root);
        s.build_process = build::BuildProcess::spawn(&cmd, &args);
        s.active_task_category = Some(tasks::TaskCategory::Run);
        if s.build_process.is_some() {
            crate::start_build_timer();
        }
        update_action_state();
    }
}

pub fn test() {
    if offer_missing_tools() { return; }
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before running tests");
        update_action_state();
        return;
    }
    if crate::logic::testing::possible() {
        return crate::logic::testing::run_all(crate::logic::testing::How::Run);
    }
    let test_tasks: Vec<usize> = s
        .task_mgr
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.category == tasks::TaskCategory::Test)
        .map(|(i, _)| i)
        .collect();
    if let Some(&idx) = test_tasks.first() {
        execute_task(idx);
    } else {
        s.status.set_analysis_status("This project has no tests");
        s.output.show_output();
        s.output
            .append_line("[Test] No test task was detected for this project.");
        s.output
            .append_line("[Test] Run task discovery or configure a cargo test target.");
        update_action_state();
    }
}

pub fn check() {
    if offer_missing_tools() { return; }
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before checking");
        update_action_state();
        return;
    }
    let check_tasks: Vec<usize> = s
        .task_mgr
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.category == tasks::TaskCategory::Check)
        .map(|(i, _)| i)
        .collect();
    if let Some(&idx) = check_tasks.first() {
        execute_task(idx);
    } else {
        s.status.set_analysis_status("This project has no check");
        s.output.show_output();
        s.output
            .append_line("[Check] No check task was detected for this project.");
        s.output
            .append_line("[Check] Install Rust and Cargo via Build > Install Tools.");
        update_action_state();
    }
}

pub fn clean() {
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before cleaning");
        update_action_state();
        return;
    }
    let clean_tasks: Vec<usize> = s
        .task_mgr
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.category == tasks::TaskCategory::Clean)
        .map(|(i, _)| i)
        .collect();
    if let Some(&idx) = clean_tasks.first() {
        execute_task(idx);
    } else {
        s.status.set_analysis_status("This project has nothing to clean");
        s.output.show_output();
        s.output
            .append_line("[Clean] No clean task was detected for this project.");
        update_action_state();
    }
}

pub fn stop() {
    let s = app();
    if let Some(view) = notebook_view::active().filter(|view| view.busy() && s.build_process.is_none()) {
        return view.interrupt();
    }
    // A driver may clean up. Stopping again ends its machine at once.
    if !s.debug.active() && s.build_process.as_mut().is_some_and(|p| p.ask_to_end()) {
        s.status.set_analysis_status(anyos_std::i18n::t("Unloading the driver"));
        return;
    }
    let had_tests = crate::logic::testing::stop();
    let had_debug = s.debug.active();
    let attached = s.debug.session.as_ref().is_some_and(|d| d.attached);
    let had_run = s.build_process.is_some() && matches!(s.active_task_category, Some(tasks::TaskCategory::Run));
    let had_build = s.build_process.is_some();
    let had_live_check = s.live_check_process.is_some();
    debugging::cancel();
    if let Some(ref mut proc) = s.build_process {
        proc.kill();
        if !attached {
            s.output.append_line(&format!("\n[{}]", t("The program was ended")));
        }
    }
    if let Some(ref mut proc) = s.live_check_process {
        proc.kill();
        s.status.set_analysis_status("Live check stopped");
    }
    s.build_process = None;
    s.run_after_build = None;
    s.next_step = None;
    s.active_task_category = None;
    s.live_check_process = None;
    s.live_check.reset();
    crate::stop_build_timer();
    crate::stop_live_check_timer();
    if crate::logic::profiling::ended() {
        // What was recorded so far is shown.
    } else if attached {
        s.status.set_analysis_status(anyos_std::i18n::t("The program runs on without the debugger"));
    } else if had_debug || had_run {
        s.status.set_analysis_status(anyos_std::i18n::t("The program was ended"));
    } else if had_tests {
        s.status.set_analysis_status(anyos_std::i18n::t("The tests were stopped"));
    } else if had_build {
        s.status.set_analysis_status(anyos_std::i18n::t("Stopped"));
    } else if !had_live_check {
        s.status.set_analysis_status(anyos_std::i18n::t("Nothing is running"));
    }
    update_action_state();
}

pub fn execute_task(task_idx: usize) {
    let s = app();
    if let Some(task) = s.task_mgr.tasks.get(task_idx) {
        let task_clone = task.clone();
        execute_task_direct(&task_clone);
    }
}

/// Goes on with what waited for the build.
pub fn build_finished(mut good: bool) {
    // The first build of an app or driver brings the anyOS sources. The language
    // server has to look for them again.
    if app().sources_wanted {
        app().sources_wanted = !sources_present();
        if !app().sources_wanted {
            refresh_project_metadata();
            crate::logic::assist::restart();
            let kernel = app().current_project.as_ref().filter(|p| p.kernel).map(|p| p.root.clone());
            if let Some(root) = kernel {
                find_repository(&root);
                open_file(&crate::util::path::join(&root, kernel_project::MAIN));
                update_status();
            }
        }
    }
    if let Some(task) = app().next_step.take().filter(|_| good) {
        let run = app().run_after_build.take();
        execute(&task, true);
        if app().build_process.is_some() {
            app().run_after_build = run;
            return;
        }
        good = false;
    }
    let go_on = app().after_packages.take();
    if app().installs_packages && good {
        if let Some(root) = app().current_project.as_ref().map(|p| p.root.clone()) {
            packages_installed(&root);
        }
        if let Some(go_on) = go_on {
            go_on();
        }
    }
    if let Some(task) = app().run_after_build.take().filter(|_| good) {
        execute(&task, true);
    }
    debugging::build_finished(good);
    crate::logic::app_install::build_finished(good);
    if crate::ui::drivers_dialog::waits_for_build() {
        crate::ui::drivers_dialog::build_finished(good);
    }
}

fn sources_present() -> bool {
    app().current_project.as_ref().is_none_or(|p| {
        !p.needs_sources() || crate::util::path::exists(&crate::util::path::join(&p.root, p.sources_mark()))
    })
}

pub fn execute_task_direct(task: &tasks::Task) {
    if let Some(first) = &task.before {
        execute(first, false);
        app().next_step = app().build_process.is_some().then(|| tasks::Task { before: None, ..task.clone() });
    } else {
        execute(task, false);
    }
}

/// Runs a task that is part of something larger. False if it did not start.
pub fn execute_step(task: &tasks::Task) -> bool {
    execute(task, true);
    app().build_process.is_some()
}

/// Something new is starting, and the old problems may be solved.
pub fn forget_problems() {
    let s = app();
    s.crash_report = None;
    s.diagnostics.clear();
    s.problems_panel.update(&s.diagnostics);
    refresh_editor_diagnostics();
    update_status();
}

fn execute(task: &tasks::Task, keep_output: bool) {
    let s = app();
    s.run_after_build = None;
    s.next_step = None;
    s.installs_packages = task.name == "Install Packages"
        && s.current_project.as_ref().is_some_and(|p| crate::logic::debugger::runs_python(p) || crate::logic::debugger::runs_node(p));
    s.web.forget();
    if s.build_process.is_some() || !save_project_files() {
        return;
    }
    crate::logic::assist::allow_project_code();
    s.sources_wanted = !sources_present();
    if !keep_output {
        s.output.clear();
    }
    forget_problems();
    s.build_output_buffer.clear();
    s.debug.ended = None;

    let app = s.current_project.as_ref().filter(|p| p.app.is_some());
    if task.category == tasks::TaskCategory::Build && app.is_some_and(|p| app_project::renew(&p.root)) {
        s.output.append_line(t("The Makefile was adapted to this version of anyOS."));
        crate::logic::source_control::reload_changed_files();
    }
    let msg = format!("$ {}", task.display_label);
    s.output.append_line(&msg);
    s.output.show_output();

    if task.command.is_empty() {
        s.status
            .set_analysis_status("The tool for this task is missing");
        s.output
            .append_line("[Task] Command is empty. Open Settings > Toolchains.");
        return;
    }

    // The kernel would cut the rest off.
    if task.args.len() > 250 {
        s.output.append_line(anyos_std::i18n::t("The path or the arguments are too long."));
        return;
    }

    if !task.working_dir.is_empty() {
        anyos_std::fs::chdir(&task.working_dir);
    }

    s.build_process = build::BuildProcess::spawn(&task.command, &task.args);
    s.active_task_category = Some(task.category);
    if s.build_process.is_some() {
        crate::start_build_timer();
    } else {
        s.output
            .append_line("[Task] Failed to start the selected tool.");
        s.active_task_category = None;
    }
    update_action_state();
}

fn active_rust_file(s: &AppState) -> bool {
    s.current_project.as_ref().is_some_and(|p| p.project_type == project::ProjectType::Generic && p.dotnet.is_none())
        && s.task_mgr.tasks.is_empty()
        && s.file_mgr.active_file().is_some_and(|file| file.path.ends_with(".rs"))
}

pub(super) fn can_use_legacy_build_fallback(s: &AppState) -> bool {
    if active_rust_file(s) { return true; }
    if s.current_project.as_ref().is_some_and(subsystem::rust_project) { return false; }
    if s.current_project
        .as_ref()
        .is_some_and(crate::logic::subsystem::managed)
    {
        return false;
    }
    match s.current_project.as_ref().map(|proj| proj.project_type) {
        Some(project::ProjectType::Generic) => true,
        _ => false,
    }
}

pub fn set_build_configuration(config: project::BuildConfiguration) {
    let s = app();
    let project_context = {
        let proj = match s.current_project.as_mut() {
            Some(proj) => proj,
            None => {
                s.status.set_analysis_status("No project open");
                return;
            }
        };
        proj.set_active_configuration(config);
        proj.display_context()
    };

    if let Some(ref proj) = s.current_project {
        s.task_mgr.detect_from_project(proj, &s.config);
        s.run_panel.update(&s.task_mgr);
        s.sidebar.populate_project(proj, &s.task_mgr);
        s.status.set_project_type(&project_context);
        refresh_run_config_selector();
    }
}

pub fn refresh_run_config_selector() {
    let s = app();
    let dropdown = &s.status.run_config;
    if let Some(targets) = s.current_project.as_ref().and_then(|p| p.dotnet.as_ref()) {
        dropdown.set_tooltip(anyos_std::i18n::t("Choose a .NET solution to build or a project to build and run"));
        dropdown.set_items(&targets.items());
        dropdown.set_selected_index(targets.selected_index());
        return;
    }
    dropdown.set_tooltip(anyos_std::i18n::t("Active run configuration"));
    if s.current_project.is_none() {
        dropdown.set_text(anyos_std::i18n::t("No project open"));
        dropdown.set_state(0);
    } else {
        dropdown.set_text(&s.task_mgr.run_config_labels());
        dropdown.set_state(s.task_mgr.selected_run_dropdown_index());
    }
}

pub fn select_run_config(index: usize) {
    let s = app();
    if s.current_project.is_none() {
        s.status.set_analysis_status("Open a project first");
        refresh_run_config_selector();
        update_action_state();
        return;
    }
    if let Some(project) = s.current_project.as_mut().filter(|p| p.dotnet.is_some()) {
        let Some(targets) = project.dotnet.as_ref() else {
            return;
        };
        let Some(name) = targets.choice(index) else {
            return;
        };
        if Some(name) == targets.selected() || s.build_process.is_some() {
            return;
        }
        let entry = path::join(&project.root, name);
        if !path::exists(&entry) {
            refresh_project_metadata();
            update_status();
            return;
        }
        // Switching build targets keeps all open editors and unsaved buffers.
        project.entry_path = entry.clone();
        s.config.last_project = entry.clone();
        s.config.push_recent_project(&entry);
        persist_session();
        refresh_project_metadata();
        update_status();
        return;
    }
    if let Some(task_idx) = s.task_mgr.run_task_index_for_dropdown(index) {
        s.task_mgr.selected_run_task = task_idx;
        s.run_panel.update(&s.task_mgr);
        refresh_run_config_selector();
        update_action_state();
    }
}
