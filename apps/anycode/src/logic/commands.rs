use anyos_std::i18n::{t, tf};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::app;
use crate::app_state::DesignerHistoryEntry;
use crate::logic::{
    ai, app_project, assist, build, crates, debugging, designer, diagnostics, driver_project, file_manager, git, intellisense, kernel_project, program_project,
    language, language_service, live_analysis, lsp, suggest, node_packages, node_project, project, search,
    storyboard, subsystem, symbols, tasks,
};
use crate::ui::problems_panel::ProblemFilter;
use crate::util::path;
use crate::AppState;

// ════════════════════════════════════════════════════════════════
//  IDE commands — each function implements one user action
// ════════════════════════════════════════════════════════════════

pub fn new_file() {
    crate::ui::new_item_dialog::show();
}

pub fn show_new_project_dialog() {
    crate::ui::new_project_dialog::show();
}

/// Whether a project that is built in LXE can be made there. Says why not.
fn new_linux_project(name: &str, root: &str) -> bool {
    let problem = if !is_valid_project_name(name) {
        Some("Start the name with a letter and use only letters, digits, spaces and hyphens.")
    } else if root.is_empty() || path::exists(root) {
        Some("Choose a new empty project folder")
    } else if !path::is_directory(path::parent(root)) {
        Some("Project parent folder does not exist")
    } else if super::workspace::linux_command(root, "make", "").is_none() {
        Some("Choose a folder without spaces in the Linux environment.")
    } else {
        None
    };
    if let Some(problem) = problem {
        app().status.set_analysis_status(anyos_std::i18n::t(problem));
    }
    problem.is_none()
}

fn write_project(root: &str, folders: &[&str], files: &[(&str, String)]) -> bool {
    let created = mkdir_ok(root)
        && folders.iter().all(|folder| mkdir_ok(&format!("{root}/{folder}")))
        && files.iter().all(|(file, text)| {
            anyos_std::fs::write_bytes(&format!("{root}/{file}"), text.as_bytes()).is_ok()
        });
    if !created {
        app().status.set_analysis_status(anyos_std::i18n::t("Could not create project folders"));
    }
    created
}

/// False if the user is asked about unsaved changes in the old project first.
fn open_new_project(root: &str, file: &str) -> bool {
    open_workspace(root, false);
    let opened = app().current_project.as_ref().is_some_and(|p| p.root == root);
    if opened {
        open_file(&format!("{root}/{file}"));
        update_status();
    }
    opened
}

/// Builds a new project, or offers the tools that are missing for it.
fn first_build(workload: usize) {
    let s = app();
    if let (Some(_), Some(project)) = (s.task_mgr.hint, &s.current_project) {
        crate::ui::workloads_dialog::offer_for_new(workload, &project.root);
    } else {
        build();
    }
}

/// An anyOS app in Rust. Its first build loads the matching libraries.
pub fn create_rust_ui_project_named(project_name: String, project_root: String) -> bool {
    let s = app();
    let project_name = project_name.trim();
    let project_root = project_root.trim();
    if !new_linux_project(project_name, project_root) {
        return false;
    }
    let files = app_project::files(&app_project::bundle_name(project_name), &to_crate_name(project_name));
    if !write_project(project_root, &[".cargo", "src", "src/ui"], &files) {
        return false;
    }

    if let Err(err) = designer::create_form_files(project_root, "MainForm") {
        s.status.set_analysis_status(err);
        return false;
    }
    if open_new_project(project_root, "src/main.rs") {
        first_build(super::workloads::APPS);
    }
    true
}

/// A program for the Linux environment.
pub fn create_program_project_named(language: program_project::Language, project_name: String, project_root: String) -> bool {
    let project_root = project_root.trim();
    let name = program_project::program_name(&to_crate_name(project_name.trim()));
    if !new_linux_project(project_name.trim(), project_root)
        || !write_project(project_root, program_project::folders(language), &program_project::files(language, &name))
    {
        return false;
    }
    if open_new_project(project_root, program_project::main_file(language)) {
        first_build(match language {
            program_project::Language::Rust => super::workloads::RUST_TOOLS,
            _ => super::workloads::C_TOOLS,
        });
    }
    true
}

/// An anyOS driver in C. Its first build loads the matching sources.
pub fn create_driver_project_named(project_name: String, project_root: String) -> bool {
    let project_root = project_root.trim();
    let name = driver_project::module_name(&project_name);
    if !new_linux_project(project_name.trim(), project_root)
        || !write_project(project_root, &["src", "test"], &driver_project::files(&name))
    {
        return false;
    }
    if open_new_project(project_root, "src/driver.c") {
        first_build(super::workloads::DRIVERS);
    }
    true
}

/// The kernel of the running anyOS. Its first build loads the sources.
pub fn create_kernel_project_named(project_name: String, project_root: String) -> bool {
    let project_root = project_root.trim();
    let files = kernel_project::files().map(|(name, text)| (name, String::from(text)));
    if !new_linux_project(project_name.trim(), project_root) || !write_project(project_root, &[".cargo"], &files) {
        return false;
    }
    if open_new_project(project_root, "Makefile") {
        first_build(super::workloads::KERNEL);
    }
    true
}

pub fn create_node_ui_project_named(project_name: String, project_root: String) -> bool {
    let s = app();
    let project_name = project_name.trim();
    let project_root = project_root.trim();
    if !is_valid_project_name(project_name) {
        s.status
            .set_analysis_status("Begin the project name with a letter. Letters, digits and _ may follow.");
        return false;
    }
    if project_root.is_empty() || path::exists(project_root) {
        s.status
            .set_analysis_status("Choose a new empty project folder");
        return false;
    }
    let parent = path::parent(project_root);
    if parent.is_empty() || !path::is_directory(parent) {
        s.status
            .set_analysis_status("Project parent folder does not exist");
        return false;
    }
    if !mkdir_ok(project_root)
        || !mkdir_ok(&format!("{}/src", project_root))
        || !mkdir_ok(&format!("{}/src/ui", project_root))
    {
        s.status
            .set_analysis_status("Could not create project folders");
        return false;
    }

    let package_name = to_crate_name(project_name);
    let package_json = node_project::package_json(&package_name);
    if anyos_std::fs::write_bytes(
        &format!("{}/package.json", project_root),
        package_json.as_bytes(),
    )
    .is_err()
    {
        s.status.set_analysis_status("Could not write package.json");
        return false;
    }
    if let Err(err) = node_project::ensure_support_files(project_root) {
        s.status.set_analysis_status(err);
        return false;
    }
    if let Err(err) = designer::create_form_files_for_target(
        project_root,
        "MainForm",
        designer::UiCodeTarget::Node,
    ) {
        s.status.set_analysis_status(err);
        return false;
    }
    let storyboard_path = format!("{}/src/ui/Main.Storyboard", project_root);
    let designer_path = designer::designer_file_path(project_root, "MainForm");
    let storyboard_doc = storyboard::StoryboardDocument {
        name: String::from("Main"),
        scenes: vec![storyboard::StoryboardScene {
            form_name: String::from("MainForm"),
            designer_path,
            x: 48,
            y: 48,
        }],
        segues: Vec::new(),
    };
    if let Err(err) = storyboard::save_storyboard_for_target(
        &storyboard_path,
        &storyboard_doc,
        storyboard::UiCodeTarget::Node,
    ) {
        s.status.set_analysis_status(err);
        return false;
    }
    if let Err(err) = storyboard::ensure_startup_main_for_target(
        project_root,
        &storyboard_path,
        storyboard::UiCodeTarget::Node,
    ) {
        s.status.set_analysis_status(err);
        return false;
    }

    let project = project::Project::open(project_root);
    let mut solution = crate::logic::solution::SolutionMetadata::load(&project);
    solution.startup_storyboard = storyboard_path;
    let _ = solution.save();
    open_workspace(project_root, false);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Created Node UI App {}", &[&project_name]));
    true
}

pub fn new_text_file() {
    let s = app();
    let (_idx, ref p) = s.file_mgr.add_untitled(&s.config.temp_dir);
    s.editor_view.create_editor(p, None, &s.config);
    let count = s.file_mgr.count();
    s.editor_view.set_active(count - 1);
    s.file_mgr.set_active(count - 1);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    update_status();
}

/// Opens a text that is no file yet.
pub fn show_text(text: &str) {
    new_text_file();
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.set_text(text);
    }
}

pub fn open_manifest() {
    if let Some(file) = choose_project(true) {
        if super::workspace::manifest(path::basename(&file)) && path::exists(&file) {
            open_workspace(&file, false);
        } else {
            app()
                .status
                .set_analysis_status("Choose a Cargo, CMake, Make, Node.js or .NET project file.");
        }
    }
}

/// Begins next to the open project or where new projects are.
fn choose_project(file: bool) -> Option<String> {
    let folder = match &app().current_project {
        Some(project) => String::from(path::parent(&project.root)),
        None => crate::ui::new_project_dialog::projects_folder(),
    };
    let panel = libanyui_client::FilePanel {
        files: file,
        folders: !file,
        folder: &folder,
        title: t(if file { "Open Project" } else { "Open Folder" }),
        ..Default::default()
    };
    panel.run().pop()
}

pub fn open_folder() {
    if let Some(folder) = choose_project(false) {
        open_workspace(&folder, true);
    }
}

pub fn quit() {
    crate::ui::unsaved_dialog::before(None, || {
        persist_session();
        app().config.save_layout();
        libanyui_client::quit();
    });
}

pub fn save() {
    save_tab(app().file_mgr.active);
}

pub fn save_tab(active: usize) {
    let s = app();
    if active >= s.file_mgr.count() {
        return;
    }
    save_index(s, active);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    update_status();
    s.git_idle = u32::MAX / 2;
    schedule_live_check(active);
}

/// Lets the user choose another name. A file that is there is not replaced
/// without asking.
pub fn ask_new_path(old: &str, done: impl Fn(&str) + 'static) {
    let Some(to) = libanyui_client::FileDialog::save_file(old) else { return };
    if to == old || app().file_mgr.find_open(&to).is_some() {
        app().status.set_analysis_status(t("File is already open"));
        return;
    }
    if file_manager::stamp(&to).is_none() {
        return done(&to);
    }
    let title = tf("Replace {}?", &[&path::basename(&to)]);
    crate::ui::confirm_dialog::show(t("Save As"), &title, t("What is in the file now is lost."), t("Replace"), move || done(&to));
}

pub fn save_as() {
    let s = app();
    let index = s.file_mgr.active;
    let Some(file) = s.file_mgr.files.get(index) else { return };
    if super::webviews::title(&file.path).is_some() {
        if !super::webviews::save_as(&file.path) {
            s.status.set_analysis_status(t("This tab cannot be saved."));
        }
        return;
    }
    if file.is_untitled {
        return save();
    }
    if !s.editor_view.is_text_editor(index) {
        s.status.set_analysis_status(t("This tab cannot be saved."));
        return;
    }
    let old = file.path.clone();
    ask_new_path(&old.clone(), move |to| {
        let s = app();
        let Some(index) = s.file_mgr.find_open(&old) else { return };
        let Some(text) = editor_text(s, index) else { return };
        if !file_manager::write_file(to, &text) {
            s.status.set_analysis_status(t("Unable to save file"));
            return;
        }
        // The new file has its own language, checks and marks.
        close_confirmed(index);
        open_file(to);
        refresh_explorer();
    });
}

pub fn save_all() {
    let s = app();
    let count = s.file_mgr.count();
    save_all_files(s);
    s.git_idle = u32::MAX / 2;
    update_status();
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    for idx in 0..count {
        schedule_live_check(idx);
    }
}

/// Tools read from disk. Files without a name yet are not part of the
/// project. False when a change could not be written.
fn save_project_files() -> bool {
    let s = app();
    let mut saved = true;
    for index in 0..s.file_mgr.count() {
        let changed = |f: &super::file_manager::OpenFileData| f.modified && !f.is_untitled;
        if s.file_mgr.files[index].modified && super::webviews::title(&s.file_mgr.files[index].path).is_some() {
            save_index(s, index);
        }
        if changed(&s.file_mgr.files[index]) {
            save_index(s, index);
            saved &= !changed(&s.file_mgr.files[index]);
        }
    }
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    saved
}

/// Without its tools, a project has no tasks. Shows how to get them.
pub fn offer_missing_tools() -> bool {
    let s = app();
    let missing = s.current_project.as_ref().and_then(super::subsystem::missing_for);
    let Some(index) = missing.filter(|_| s.task_mgr.hint.is_some()) else { return false };
    crate::ui::workloads_dialog::offer(index);
    true
}

pub fn build() {
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before building");
        update_action_state();
        return;
    }
    if let Some(hint) = s.task_mgr.hint {
        if !offer_missing_tools() {
            s.output.show_output();
            s.output.append_line(anyos_std::i18n::t(hint));
        }
        return;
    }
    // Try task manager first
    if let Some(task) = s.task_mgr.selected_build() {
        let task_clone = task.clone();
        execute_task_direct(&task_clone);
        return;
    }
    if !can_use_legacy_build_fallback(s) {
        s.status
            .set_analysis_status("This project has nothing to build");
        s.output.show_output();
        s.output
            .append_line("[Build] No valid build task was detected for this project.");
        s.output
            .append_line("[Build] Open Settings > Toolchains and configure ccargo/crust/cc.");
        return;
    }
    // Legacy fallback
    if let Some(ref proj) = s.current_project {
        s.output.clear();
        s.diagnostics.clear();
        s.build_output_buffer.clear();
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
        let cargo = task.display_label.contains(" cargo ");
        let own = format!("{}{own}", if cargo { " -- " } else { " " });
        task.args.push_str(&own);
        task.display_label.push_str(&own);
    }
    task
}

pub fn run() {
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before running");
        update_action_state();
        return;
    }
    if let Some(task_clone) = s.task_mgr.selected_run().cloned() {
        repair_node_generated_files_on_open();
        // Starting an old version after a change would only be confusing.
        let build = s.task_mgr.selected_build().cloned();
        if let Some(build) = build.filter(|_| matches!(task_clone.name.as_str(), subsystem::LOAD_DRIVER | subsystem::TEST_DRIVER | subsystem::RUN_DRIVER_PROGRAM | subsystem::RUN_APP | subsystem::RUN_KERNEL | subsystem::RUN_KERNEL_PARALLEL)) {
            execute_task_direct(&build);
            s.run_after_build = s.build_process.is_some().then(|| with_arguments(task_clone));
            return;
        }
        execute_task_direct(&with_arguments(task_clone));
        return;
    }
    if !s.extensions.debuggers.is_empty() {
        debugging::choose_profile(debugging::Begin::Plain, false);
        return;
    }
    if offer_missing_tools() {
        return;
    }
    s.status.set_analysis_status("Choose what to run first");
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
    let s = app();
    if s.current_project.is_none() {
        s.status
            .set_analysis_status("Open a project before running tests");
        update_action_state();
        return;
    }
    if super::testing::possible() {
        return super::testing::run_all(super::testing::How::Run);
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
            .append_line("[Test] Run task discovery or configure a ccargo test target.");
        update_action_state();
    }
}

pub fn check() {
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
            .append_line("[Check] Configure ccargo/crust in Settings > Toolchains.");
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
    // A driver may clean up. Stopping again ends its machine at once.
    if !s.debug.active() && s.build_process.as_mut().is_some_and(|p| p.ask_to_end()) {
        s.status.set_analysis_status(anyos_std::i18n::t("Unloading the driver"));
        return;
    }
    let had_tests = super::testing::stop();
    let had_debug = s.debug.active();
    let attached = s.debug.session.as_ref().is_some_and(|d| d.attached);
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
    if super::profiling::ended() {
        // What was recorded so far is shown.
    } else if attached {
        s.status.set_analysis_status(anyos_std::i18n::t("The program runs on without the debugger"));
    } else if had_debug {
        s.status.set_analysis_status(anyos_std::i18n::t("The program was ended"));
    } else if had_tests {
        s.status.set_analysis_status(anyos_std::i18n::t("The tests were stopped"));
    } else if !had_build && !had_live_check {
        s.status.set_analysis_status(anyos_std::i18n::t("Nothing is running"));
    }
    update_action_state();
}

pub fn about() {
    libanyui_client::MessageBox::show(
        libanyui_client::MessageBoxType::Info,
        anyos_std::i18n::t("AnyCode Studio\n\nDevelop and debug apps for anyOS with the editor, visual designer, terminal and Git tools."),
        Some("OK"),
    );
}

pub fn open_settings() {
    crate::ui::settings_dialog::show();
}

pub fn configure_run_profiles() {
    // Profiles belong to Cargo. Other Linux programs only take arguments.
    let s = app();
    if s.current_project.as_ref().is_some_and(|p| {
        p.project_type != project::ProjectType::Cargo && super::debugger::supports(p)
    }) {
        debugging::choose_target(None);
        return;
    }
    crate::ui::run_config_dialog::show();
}

pub fn save_run_configuration(
    name: String,
    target: String,
    kind_index: u32,
    profile_index: u32,
    args: String,
    working_dir: String,
    package: String,
) {
    let s = app();
    if name.trim().is_empty() || target.trim().is_empty() {
        s.status
            .set_analysis_status("Run configuration needs a name and Cargo target");
        return;
    }
    let Some(ref mut proj) = s.current_project else {
        s.status.set_analysis_status("No Rust project open");
        return;
    };
    if proj.project_type != project::ProjectType::Cargo
        && proj.project_type != project::ProjectType::RustFolder
    {
        s.status
            .set_analysis_status("Run configurations are stored in Cargo.toml");
        return;
    }
    let manifest_root = if proj.project_type == project::ProjectType::RustFolder {
        match find_run_config_project_root(proj, &target, &package) {
            Some(root) => root,
            None => {
                s.status
                    .set_analysis_status("Select a Cargo target from a discovered Rust project");
                return;
            }
        }
    } else {
        proj.root.clone()
    };
    let cfg = project::CargoRunConfig {
        id: project::run_config_id(&name),
        name,
        target,
        kind: match kind_index {
            1 => project::TargetKind::Example,
            2 => project::TargetKind::Test,
            3 => project::TargetKind::Bench,
            _ => project::TargetKind::Binary,
        },
        profile: if profile_index == 1 {
            project::BuildConfiguration::Release
        } else {
            project::BuildConfiguration::Debug
        },
        args,
        working_dir,
        package,
    };
    match project::save_cargo_run_config(&manifest_root, &cfg) {
        Ok(()) => {
            proj.refresh();
            s.task_mgr.detect_from_project(proj, &s.config);
            s.task_mgr.select_run_by_name(&cfg.name);
            s.run_panel.update(&s.task_mgr);
            s.sidebar.populate_project(proj, &s.task_mgr);
            refresh_run_config_selector();
            s.status
                .set_analysis_status(&anyos_std::i18n::tf("Run configuration saved: {}", &[&cfg.name]));
        }
        Err(err) => s.status.set_analysis_status(err),
    }
}

fn find_run_config_project_root(
    proj: &project::Project,
    target: &str,
    package: &str,
) -> Option<String> {
    for cargo_project in &proj.cargo_projects {
        if !package.is_empty() && cargo_project.name != package && cargo_project.rel_path != package
        {
            continue;
        }
        if cargo_project.targets.iter().any(|t| t.name == target) {
            return Some(cargo_project.root.clone());
        }
    }
    proj.cargo_projects
        .first()
        .map(|cargo_project| cargo_project.root.clone())
}

// ════════════════════════════════════════════════════════════════
//  AI commands
// ════════════════════════════════════════════════════════════════

/// Send a chat message to the AI.
pub fn ai_chat() {
    let s = app();
    let input = s.ai_panel.get_input();
    if input.is_empty() {
        return;
    }
    s.ai_panel.clear_input();
    s.ai_panel.append_user_message(&input);
    s.ai_panel.set_status(anyos_std::i18n::t("Thinking..."));

    match s.ai_client.chat(&input) {
        Ok(response) => {
            s.ai_panel.append_ai_response(&response);
            s.ai_panel.set_status("");
        }
        Err(err) => {
            s.ai_panel.append_error(&err);
            s.ai_panel.set_status(anyos_std::i18n::t("Error"));
        }
    }
}

/// Execute an AI code action on the current editor content.
pub fn ai_action(action: ai::CodeAction) {
    let s = app();

    // Get current file content (or selection — full file for now)
    if s.file_mgr.count() == 0 {
        s.ai_panel.append_error("No file open.");
        return;
    }

    let active_path = s.file_mgr.active_file().unwrap().path.clone();
    let filename = path::basename(&active_path);
    let lang = language::language_for_filename(filename);

    let mut buf = vec![0u8; 64 * 1024];
    let len = s.editor_view.get_editor_text(s.file_mgr.active, &mut buf);
    if len == 0 {
        s.ai_panel.append_error("Editor is empty.");
        return;
    }

    let code = match core::str::from_utf8(&buf[..len as usize]) {
        Ok(s) => s,
        Err(_) => {
            s.ai_panel.append_error("Invalid UTF-8 in editor.");
            return;
        }
    };

    // Switch to AI panel
    switch_sidebar_view(5);
    s.ai_panel.set_status(&format!("{}...", action.label()));

    let diagnostics = ai_diagnostics_context(&active_path);
    let symbols = ai_symbols_context(&active_path);
    let project = s
        .current_project
        .as_ref()
        .map(|p| format!("{} ({})", p.name, p.display_context()))
        .unwrap_or_default();

    match s.ai_client.code_action_with_context(ai::AiCodeContext {
        action,
        code,
        language: lang.id.display_name(),
        file_path: &active_path,
        diagnostics: &diagnostics,
        symbols: &symbols,
        project: &project,
    }) {
        Ok(response) => {
            s.ai_panel
                .append_user_message(&format!("[{}] {}", action.label(), filename));
            s.ai_panel.append_ai_response(&response);
            s.ai_panel.set_status("");
        }
        Err(err) => {
            s.ai_panel.append_error(&err);
            s.ai_panel.set_status(anyos_std::i18n::t("Error"));
        }
    }
}

fn ai_diagnostics_context(file_path: &str) -> String {
    let s = app();
    let mut out = String::new();
    for diag in s.diagnostics.for_file(file_path).into_iter().take(20) {
        if !out.is_empty() {
            out.push('\n');
        }
        let code = diag.code.as_deref().unwrap_or("");
        out.push_str(&format!(
            "{}:{}:{} [{} {}] {}",
            path::basename(&diag.file_path),
            diag.line,
            diag.column,
            diag.source,
            code,
            diag.message
        ));
    }
    out
}

fn ai_symbols_context(file_path: &str) -> String {
    let s = app();
    let mut out = String::new();
    for symbol in s
        .symbol_index
        .symbols
        .iter()
        .filter(|symbol| symbol.file_path == file_path)
        .take(40)
    {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!(
            "{} {} at line {}",
            symbol.kind.label(),
            symbol.name,
            symbol.line + 1
        ));
    }
    out
}

/// Open the AI settings dialog.
pub fn ai_settings() {
    crate::ui::ai_settings_dialog::AiSettingsDialog::show();
}

// ════════════════════════════════════════════════════════════════
//  Editor intelligence
// ════════════════════════════════════════════════════════════════

pub fn show_completion_list() {
    let s = app();
    if assist::request(lsp::Request::Completion) {
        return;
    }
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };

    let set = intellisense::completions_for_cursor(
        &file_path,
        &text,
        row,
        col,
        &s.symbol_index,
        s.current_project.as_ref(),
    );
    if set.items.is_empty() {
        s.editor_view.hide_completions();
        s.status.set_analysis_status("No suggestions");
        return;
    }

    let detail = String::from(
        set.items
            .first()
            .map(|item| item.detail.as_str())
            .unwrap_or(""),
    );
    s.active_completions = set.items;
    s.active_completion_prefix = set.prefix;
    s.assist.offer = assist::Offer::Nothing;
    let (icon, tint) = suggest::icon(0);
    let rows: alloc::vec::Vec<_> = s
        .active_completions
        .iter()
        .map(|item| (icon, tint, item.label.as_str()))
        .collect();
    s.editor_view
        .show_completions(s.file_mgr.active, &rows, &detail);
    s.status.set_analysis_status(&anyos_std::i18n::tf("{} suggestions", &[&(s.active_completions.len())]));
}

pub fn accept_completion(index: usize) {
    let s = app();
    if assist::accept(index) {
        return;
    }
    if s.file_mgr.count() == 0 || index >= s.active_completions.len() {
        return;
    }

    let insert_text = s.active_completions[index].insert_text.clone();
    let prefix_len = s.active_completion_prefix.len();
    let suffix = if insert_text.len() >= prefix_len
        && insert_text[..prefix_len].eq_ignore_ascii_case(&s.active_completion_prefix)
    {
        String::from(&insert_text[prefix_len..])
    } else {
        insert_text
    };

    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.insert_text(&suffix);
        editor.focus();
    }
    s.editor_view.hide_completions();
    s.active_completions.clear();
    s.active_completion_prefix.clear();
    schedule_live_check(s.file_mgr.active);
}

pub fn update_completion_detail(index: usize) {
    let s = app();
    if let Some(detail) = assist::detail(index) {
        s.editor_view.set_completion_detail(&detail);
        return;
    }
    if let Some(item) = s.active_completions.get(index) {
        s.editor_view.set_completion_detail(&item.detail);
    }
}

pub fn maybe_show_auto_completion(editor_index: usize) {
    let s = app();
    // Undoing or pasting is no typing.
    let key = crate::anyui::get_key_info();
    if key.ctrl() && (key.char_code as u8).is_ascii_alphabetic() {
        assist::hide_offer();
        return;
    }
    if editor_index != s.file_mgr.active || assist::typed() {
        return;
    }
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };
    if intellisense::should_auto_popup(&file_path, &text, row, col) {
        show_completion_list();
    }
}

pub fn update_editor_hover() {
    let s = app();
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };
    let hover = intellisense::hover_for_cursor(&file_path, &text, row, col, &s.symbol_index);
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.set_tooltip(&hover);
    }
}

pub fn go_to_definition_at_cursor() {
    let s = app();
    if assist::request(lsp::Request::Definition) {
        return;
    }
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };
    let word = intellisense::word_at_cursor(&text, row, col);
    if word.is_empty() {
        s.status.set_analysis_status("No symbol under cursor");
        return;
    }
    let Some(symbol) = intellisense::best_symbol_for_word(&file_path, &word, &s.symbol_index)
    else {
        s.status
            .set_analysis_status(&anyos_std::i18n::tf("No definition found for {}", &[&word]));
        return;
    };

    let target_name = symbol.name.clone();
    let target_path = symbol.file_path.clone();
    let target_line = symbol.line;
    open_file(&target_path);
    if let Some(editor) = app().editor_view.editor_widget(app().file_mgr.active) {
        editor.set_cursor(target_line, 0);
        editor.ensure_line_visible(target_line);
    }
    app().status.set_analysis_status(&anyos_std::i18n::tf("Definition: {} in {}", &[&target_name, &(path::basename(&target_path))]));
}

pub fn peek_symbol_at_cursor() {
    let s = app();
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };
    let word = intellisense::word_at_cursor(&text, row, col);
    if let Some(symbol) = intellisense::best_symbol_for_word(&file_path, &word, &s.symbol_index) {
        s.output.show_output();
        s.output.append_line(&format!(
            "[Symbol] {} {} at {}:{}",
            symbol.kind.label(),
            symbol.detail,
            symbol.file_path,
            symbol.line + 1
        ));
    }
}

pub fn fold_block_at_cursor() {
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.toggle_fold_at_cursor();
        editor.focus();
    }
}

pub fn editor_cut() {
    if active_tab_is_selected_designer() {
        if designer_copy_selected_control() {
            delete_selected_designer_control();
        }
        return;
    }
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.cut();
    }
}

pub fn editor_copy() {
    if active_tab_is_selected_designer() {
        designer_copy_selected_control();
        return;
    }
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.copy();
    }
}

pub fn editor_paste() {
    if active_tab_is_selected_designer() {
        designer_paste_control();
        return;
    }
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.paste();
    }
}

fn active_tab_is_selected_designer() -> bool {
    let s = app();
    if s.selected_designer_file.is_empty() {
        return false;
    }
    s.file_mgr
        .active_file()
        .map(|file| file.path == s.selected_designer_file)
        .unwrap_or(false)
}

pub fn editor_select_all() {
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.select_all();
    }
}

fn active_editor_context() -> Option<(String, String, u32, u32)> {
    let s = app();
    let file = s.file_mgr.active_file()?;
    let mut buf = vec![0u8; 128 * 1024];
    let len = s.editor_view.get_editor_text(s.file_mgr.active, &mut buf);
    let text = core::str::from_utf8(&buf[..len as usize]).ok()?;
    let (row, col) = s.editor_view.get_cursor(s.file_mgr.active);
    Some((file.path.clone(), String::from(text), row, col))
}

// ════════════════════════════════════════════════════════════════
//  File operations
// ════════════════════════════════════════════════════════════════

/// Makes a form that can be designed from the controls in the current file.
pub fn design_current_file() {
    let file = app().file_mgr.active_file().map(|f| f.path.clone());
    match file.and_then(|f| designer::try_create_designer_from_rust_ui(&f)) {
        Some(form) => open_file(&form),
        None => app().status.set_analysis_status(anyos_std::i18n::t("This file has no new form to design")),
    }
}

pub fn open_file(file_path: &str) {
    clear_designer_drag_state();
    if super::profiling::open_file(file_path) || debugging::open_crash(file_path) {
        return;
    }

    let s = app();
    // Hide welcome tab when opening a file
    s.welcome.hide();

    if let Some(idx) = s.file_mgr.find_open(file_path) {
        s.file_mgr.set_active(idx);
        s.editor_view.set_active(idx);
        refresh_inspector_for_file(file_path);
        schedule_live_check(idx);
        return;
    }
    let Some(content) = file_manager::read_file(file_path) else {
        s.status
            .set_analysis_status("Could not read the selected file");
        update_status();
        return;
    };
    let idx = s.file_mgr.add_file(file_path);
    s.editor_view
        .create_editor(file_path, Some(&content), &s.config);
    debugging::opened(idx);
    s.file_mgr.set_active(idx);
    s.editor_view.set_active(idx);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    refresh_editor_diagnostics();
    refresh_inspector_for_file(file_path);
    if !s.restoring_session {
        schedule_live_check(idx);
        persist_session();
    }
}

fn refresh_inspector_for_file(file_path: &str) {
    let s = app();
    if designer::is_designer_file(file_path) {
        if let Some(doc) = designer::load_designer(file_path) {
            s.inspector_panel.show_designer(&doc);
            return;
        }
    }
    s.inspector_panel.show_file(file_path);
}

const DESIGNER_MIN_DRAG_SIZE: i32 = 8;
const DESIGNER_SNAP: i32 = 8;

pub fn designer_pointer_down_at(file_path: &str, x: i32, y: i32) {
    let s = app();
    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    s.designer_drag_moved = false;
    let doc = match designer::load_designer(file_path) {
        Some(doc) => doc,
        None => return,
    };
    let hit = crate::ui::designer_surface::hit_test_resize_handle(&doc, x, y).or_else(|| {
        crate::ui::designer_surface::hit_test_doc(&doc, x, y)
            .map(|name| (name, crate::ui::designer_surface::DESIGNER_DRAG_MOVE))
    });
    if let Some((control_name, drag_mode)) = hit {
        let Some(control) = doc
            .controls
            .iter()
            .find(|control| control.name == control_name)
        else {
            return;
        };
        s.selected_designer_file = String::from(file_path);
        s.selected_designer_control = control_name.clone();
        s.designer_drag_file = String::from(file_path);
        s.designer_drag_control = control_name.clone();
        s.designer_drag_mode = drag_mode;
        s.designer_drag_start_x = x;
        s.designer_drag_start_y = y;
        s.designer_drag_orig_x = control.x;
        s.designer_drag_orig_y = control.y;
        s.designer_drag_orig_w = control.width;
        s.designer_drag_orig_h = control.height;
        s.designer_drag_moved = false;
        s.inspector_panel.show_designer_control(&doc, &control_name);
        s.editor_view
            .select_designer_control(file_path, &control_name);
        s.status
            .set_analysis_status(&anyos_std::i18n::tf("Selected {}", &[&control_name]));
    } else {
        s.selected_designer_file = String::from(file_path);
        s.selected_designer_control.clear();
        s.designer_drag_file.clear();
        s.designer_drag_control.clear();
        s.designer_drag_mode = crate::ui::designer_surface::DESIGNER_DRAG_NONE;
        s.designer_drag_moved = false;
        s.inspector_panel.show_designer(&doc);
        s.status.set_analysis_status("Form selected");
    }
}

pub fn designer_pointer_move_at(file_path: &str, x: i32, y: i32) {
    update_designer_drag(file_path, x, y, false);
}

pub fn designer_pointer_up_at(file_path: &str, x: i32, y: i32) {
    update_designer_drag(file_path, x, y, true);
    let s = app();
    s.designer_drag_file.clear();
    s.designer_drag_control.clear();
    s.designer_drag_mode = crate::ui::designer_surface::DESIGNER_DRAG_NONE;
}

pub fn designer_zoom(file_path: &str, delta: i32) {
    let s = app();
    let selected =
        if s.selected_designer_file == file_path && !s.selected_designer_control.is_empty() {
            Some(s.selected_designer_control.clone())
        } else {
            None
        };
    s.editor_view
        .zoom_designer(file_path, delta, selected.as_deref());
}

pub fn designer_drop_tool_at(file_path: &str, x: i32, y: i32, payload: &str) {
    let Some(control_kind) = payload.strip_prefix("anycode-control:") else {
        return;
    };
    if control_kind.is_empty() {
        return;
    }
    let s = app();
    let mut doc = match designer::load_designer(file_path) {
        Some(doc) => doc,
        None => return,
    };
    let before = doc.clone();
    let (x, y) = if x == i32::MIN { crate::ui::designer_surface::free_place(&doc) } else { (x, y) };
    let (form_x, form_y) = crate::ui::designer_surface::canvas_to_form(x, y);
    let parent_name = crate::ui::designer_surface::hit_test_container(&doc, x, y);
    let page_index = parent_name
        .as_ref()
        .and_then(|parent| doc.control_parent_page_index_at_form(parent, form_x, form_y))
        .or_else(|| crate::ui::designer_surface::hit_test_page_index(&doc, x, y));
    let (local_x, local_y) = if let Some(ref parent_name) = parent_name {
        if let Some((parent_x, parent_y)) = doc.control_parent_client_origin(parent_name) {
            (form_x - parent_x, form_y - parent_y)
        } else {
            (form_x, form_y)
        }
    } else {
        (form_x, form_y)
    };
    let local_x = snap_i32(local_x.max(0), DESIGNER_SNAP);
    let local_y = snap_i32(local_y.max(0), DESIGNER_SNAP);
    let control_name = match doc.add_control(
        control_kind,
        local_x,
        local_y,
        parent_name.as_deref(),
        page_index,
    ) {
        Ok(name) => name,
        Err(err) => {
            s.status.set_analysis_status(err);
            return;
        }
    };
    if let Err(err) = save_form(file_path, &doc) {
        s.status.set_analysis_status(err);
        return;
    }
    record_designer_history(
        "Add Control",
        file_path,
        before,
        doc.clone(),
        "",
        &control_name,
    );
    s.selected_designer_file = String::from(file_path);
    s.selected_designer_control = control_name.clone();
    s.editor_view
        .update_designer_document(file_path, doc.clone(), Some(&control_name));
    s.inspector_panel.show_designer_control(&doc, &control_name);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Added {}", &[&control_name]));
}

pub fn select_storyboard_segue(file_path: &str, segue_id: &str) {
    let s = app();
    let Some(doc) = storyboard::load_storyboard(file_path) else {
        s.status.set_analysis_status("Could not load storyboard");
        return;
    };
    let Some(segue) = doc.segue_by_id(segue_id) else {
        s.status.set_analysis_status("Storyboard segue not found");
        return;
    };
    s.selected_designer_file.clear();
    s.selected_designer_control.clear();
    s.selected_storyboard_file = String::from(file_path);
    s.selected_storyboard_segue = String::from(segue_id);
    s.inspector_panel.show_storyboard_segue(&doc.name, segue);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Selected segue {}", &[&segue_id]));
}

pub fn clear_storyboard_selection(file_path: &str) {
    let s = app();
    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    s.inspector_panel.show_file(file_path);
}

fn update_designer_drag(file_path: &str, x: i32, y: i32, persist: bool) {
    let s = app();
    if s.designer_drag_mode == crate::ui::designer_surface::DESIGNER_DRAG_NONE
        || s.designer_drag_file != file_path
        || s.designer_drag_control.is_empty()
    {
        return;
    }
    let control_name = s.designer_drag_control.clone();
    let drag_mode = s.designer_drag_mode;
    let start_x = s.designer_drag_start_x;
    let start_y = s.designer_drag_start_y;
    let orig_x = s.designer_drag_orig_x;
    let orig_y = s.designer_drag_orig_y;
    let orig_w = s.designer_drag_orig_w;
    let orig_h = s.designer_drag_orig_h;

    let mut doc = match designer::load_designer(file_path) {
        Some(doc) => doc,
        None => return,
    };
    let before = doc.clone();
    let dx = x - start_x;
    let dy = y - start_y;
    if dx.abs() > 2 || dy.abs() > 2 {
        s.designer_drag_moved = true;
    }
    let (new_x, new_y, new_w, new_h) =
        designer_drag_bounds(drag_mode, orig_x, orig_y, orig_w, orig_h, dx, dy);
    if let Err(err) = doc.set_control_bounds(&control_name, new_x, new_y, new_w, new_h) {
        s.status.set_analysis_status(err);
        return;
    }
    if persist {
        if let Err(err) = save_form(file_path, &doc) {
            s.status.set_analysis_status(err);
            return;
        }
        record_designer_history(
            "Move/Resize Control",
            file_path,
            before,
            doc.clone(),
            &control_name,
            &control_name,
        );
    }
    s.editor_view
        .update_designer_document(file_path, doc.clone(), Some(&control_name));
    s.inspector_panel.show_designer_control(&doc, &control_name);
    if persist {
        s.status
            .set_analysis_status(&anyos_std::i18n::tf("Updated layout for {}", &[&control_name]));
    }
}

fn designer_drag_bounds(
    mode: u32,
    orig_x: i32,
    orig_y: i32,
    orig_w: u32,
    orig_h: u32,
    dx: i32,
    dy: i32,
) -> (i32, i32, u32, u32) {
    let w = orig_w as i32;
    let h = orig_h as i32;
    match mode {
        crate::ui::designer_surface::DESIGNER_DRAG_MOVE => (
            snap_i32(orig_x + dx, DESIGNER_SNAP),
            snap_i32(orig_y + dy, DESIGNER_SNAP),
            orig_w,
            orig_h,
        ),
        crate::ui::designer_surface::DESIGNER_DRAG_RESIZE_NW => {
            let adx = dx.min(w - DESIGNER_MIN_DRAG_SIZE);
            let ady = dy.min(h - DESIGNER_MIN_DRAG_SIZE);
            let new_x = snap_i32(orig_x + adx, DESIGNER_SNAP);
            let new_y = snap_i32(orig_y + ady, DESIGNER_SNAP);
            (
                new_x,
                new_y,
                (orig_x + w - new_x).max(DESIGNER_MIN_DRAG_SIZE) as u32,
                (orig_y + h - new_y).max(DESIGNER_MIN_DRAG_SIZE) as u32,
            )
        }
        crate::ui::designer_surface::DESIGNER_DRAG_RESIZE_NE => {
            let ady = dy.min(h - DESIGNER_MIN_DRAG_SIZE);
            let new_y = snap_i32(orig_y + ady, DESIGNER_SNAP);
            let nw = snap_i32((w + dx).max(DESIGNER_MIN_DRAG_SIZE), DESIGNER_SNAP)
                .max(DESIGNER_MIN_DRAG_SIZE) as u32;
            (
                orig_x,
                new_y,
                nw,
                (orig_y + h - new_y).max(DESIGNER_MIN_DRAG_SIZE) as u32,
            )
        }
        crate::ui::designer_surface::DESIGNER_DRAG_RESIZE_SW => {
            let adx = dx.min(w - DESIGNER_MIN_DRAG_SIZE);
            let new_x = snap_i32(orig_x + adx, DESIGNER_SNAP);
            let nh = snap_i32((h + dy).max(DESIGNER_MIN_DRAG_SIZE), DESIGNER_SNAP)
                .max(DESIGNER_MIN_DRAG_SIZE) as u32;
            (
                new_x,
                orig_y,
                (orig_x + w - new_x).max(DESIGNER_MIN_DRAG_SIZE) as u32,
                nh,
            )
        }
        crate::ui::designer_surface::DESIGNER_DRAG_RESIZE_SE => {
            let nw = snap_i32((w + dx).max(DESIGNER_MIN_DRAG_SIZE), DESIGNER_SNAP)
                .max(DESIGNER_MIN_DRAG_SIZE) as u32;
            let nh = snap_i32((h + dy).max(DESIGNER_MIN_DRAG_SIZE), DESIGNER_SNAP)
                .max(DESIGNER_MIN_DRAG_SIZE) as u32;
            (orig_x, orig_y, nw, nh)
        }
        _ => (orig_x, orig_y, orig_w, orig_h),
    }
}

fn snap_i32(value: i32, grid: i32) -> i32 {
    if grid <= 1 {
        return value;
    }
    let half = grid / 2;
    if value >= 0 {
        ((value + half) / grid) * grid
    } else {
        ((value - half) / grid) * grid
    }
}

pub fn designer_double_click_at(file_path: &str, x: i32, y: i32) {
    let s = app();
    if s.designer_drag_moved {
        clear_designer_drag_state();
        s.designer_drag_moved = false;
        s.status
            .set_analysis_status("");
        return;
    }
    let doc = match designer::load_designer(file_path) {
        Some(doc) => doc,
        None => return,
    };
    let control_name = match crate::ui::designer_surface::hit_test_doc(&doc, x, y) {
        Some(name) => name,
        None => return,
    };
    let control = match doc
        .controls
        .iter()
        .find(|control| control.name == control_name)
    {
        Some(control) => control,
        None => return,
    };
    let Some(event) = designer::main_event(control) else {
        s.status.set_analysis_status(anyos_std::i18n::t("This control has no events"));
        return;
    };
    let handler = control.property_value(event);
    s.selected_designer_file = String::from(file_path);
    s.selected_designer_control = control_name.clone();
    clear_designer_drag_state();
    open_event(file_path, doc, &control_name, event, &handler);
}

/// Writes the form and its code. What the user typed there is saved first, as
/// new functions are added to that file.
fn save_form(file_path: &str, doc: &designer::DesignerDocument) -> Result<(), &'static str> {
    save_form_code(file_path);
    let result = designer::save_designer(file_path, doc);
    super::source_control::reload_changed_files();
    result
}

fn save_form_code(file_path: &str) {
    let s = app();
    if let Some(index) = s.file_mgr.find_open(&designer::events_file_for_designer(file_path)) {
        if s.file_mgr.files[index].modified {
            save_tab(index);
        }
    }
}

/// Connects the control's event to its function and opens the function.
fn open_event(
    file_path: &str,
    mut doc: designer::DesignerDocument,
    control_name: &str,
    event: &str,
    handler: &str,
) {
    let s = app();
    let Some(control) = doc.controls.iter().find(|c| c.name == control_name) else {
        s.status.set_analysis_status("Designer control not found");
        return;
    };
    if !designer::supports_event(control, event) {
        s.status
            .set_analysis_status(anyos_std::i18n::t("This control does not have this event"));
        return;
    }
    save_form_code(file_path);
    let events_path = match designer::ensure_named_event_handler(file_path, handler) {
        Ok(path) => path,
        Err(err) => {
            s.status.set_analysis_status(err);
            return;
        }
    };
    let before = doc.clone();
    if let Err(err) = doc
        .update_control_property(control_name, event, handler)
        .and_then(|_| save_form(file_path, &doc))
    {
        s.status.set_analysis_status(err);
        return;
    }
    record_designer_history(
        "Edit Control Property",
        file_path,
        before,
        doc.clone(),
        control_name,
        control_name,
    );
    s.editor_view
        .update_designer_document(file_path, doc.clone(), Some(control_name));
    s.inspector_panel.show_designer_control(&doc, control_name);
    open_file(&events_path);
    jump_to_text_in_active_editor(&designer::handler_signature(file_path, handler));
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Opened handler {}", &[&handler]));
}

fn clear_designer_drag_state() {
    let s = app();
    s.designer_drag_file.clear();
    s.designer_drag_control.clear();
    s.designer_drag_mode = crate::ui::designer_surface::DESIGNER_DRAG_NONE;
    s.designer_drag_start_x = 0;
    s.designer_drag_start_y = 0;
    s.designer_drag_orig_x = 0;
    s.designer_drag_orig_y = 0;
    s.designer_drag_orig_w = 0;
    s.designer_drag_orig_h = 0;
}

fn jump_to_text_in_active_editor(needle: &str) {
    let s = app();
    let mut buf = vec![0u8; 128 * 1024];
    let len = s.editor_view.get_editor_text(s.file_mgr.active, &mut buf);
    let Ok(text) = core::str::from_utf8(&buf[..len as usize]) else {
        return;
    };
    let mut lines = text.split('\n').enumerate();
    if let Some((mut line, _)) = lines.find(|(_, l)| l.contains(needle)) {
        // Ready to type when the function is empty.
        let mut column = 0;
        if let Some((_, empty)) = lines.next().filter(|(_, l)| l.trim().is_empty()) {
            line += 1;
            column = empty.len() as u32;
        }
        if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
            editor.set_cursor(line as u32, column);
            editor.ensure_line_visible(line as u32);
            editor.focus();
        }
    }
    update_status();
}

pub fn designer_property_selection_changed() {
    let s = app();
    if s.selected_designer_file.is_empty() {
        return;
    }
    let Some(doc) = designer::load_designer(&s.selected_designer_file) else {
        return;
    };
    s.inspector_panel
        .update_property_value_from_selection(&doc, &s.selected_designer_control);
}

pub fn open_designer_color_picker() {
    let s = app();
    let Some((property_name, value)) = selected_designer_property(s) else {
        s.status
            .set_analysis_status("Select a designer color property first");
        return;
    };
    if !is_color_property(&property_name) {
        s.status
            .set_analysis_status("Select TextColor, BackgroundColor or BorderColor first");
        return;
    }
    libanyui_client::ColorPickerDialog::show(&value, apply_designer_property_value);
}

pub fn apply_designer_property() {
    if !app().selected_storyboard_file.is_empty() {
        apply_storyboard_property_from_grid();
        return;
    }
    let value = app().inspector_panel.property_value_text();
    apply_designer_property_value(value);
}

pub fn apply_designer_property_from_grid() {
    if !app().selected_storyboard_file.is_empty() {
        apply_storyboard_property_from_grid();
        return;
    }
    let value = app().inspector_panel.property_grid_value_text();
    apply_designer_property_value(value);
}

pub fn apply_storyboard_property_from_grid() {
    let s = app();
    if s.selected_storyboard_file.is_empty() || s.selected_storyboard_segue.is_empty() {
        return;
    }
    let file_path = s.selected_storyboard_file.clone();
    let segue_id = s.selected_storyboard_segue.clone();
    let row = s.inspector_panel.selected_property_index();
    let property_name = storyboard_segue_property_name(row);
    let value = s.inspector_panel.property_grid_value_text();
    let mut doc = match storyboard::load_storyboard(&file_path) {
        Some(doc) => doc,
        None => {
            s.status.set_analysis_status("Could not load storyboard");
            return;
        }
    };
    if let Err(err) = doc.update_segue_property(&segue_id, property_name, &value) {
        s.status.set_analysis_status(err);
        return;
    }
    if let Err(err) = storyboard::save_storyboard(&file_path, &doc) {
        s.status.set_analysis_status(err);
        return;
    }
    s.editor_view.refresh_storyboards();
    if let Some(segue) = doc.segue_by_id(&segue_id) {
        s.inspector_panel.show_storyboard_segue(&doc.name, segue);
    }
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Updated segue.{}", &[&property_name]));
}

fn storyboard_segue_property_name(row: u32) -> &'static str {
    match row {
        3 => "TriggerEvent",
        4 => "ToForm",
        5 => "Condition",
        6 => "NavigationMode",
        7 => "Handler",
        1 => "FromForm",
        2 => "FromControl",
        _ => "Id",
    }
}

pub fn apply_designer_event_from_grid() {
    let s = app();
    if s.selected_designer_file.is_empty() {
        s.status
            .set_analysis_status("Select a designer surface or control first");
        return;
    }
    let file_path = s.selected_designer_file.clone();
    let control_name = s.selected_designer_control.clone();
    let mut handler = s.inspector_panel.event_grid_handler_text();
    let event_index = s.inspector_panel.selected_event_index();
    if event_index == u32::MAX {
        return;
    }
    let Some(doc) = designer::load_designer(&file_path) else {
        s.status.set_analysis_status("Could not load designer file");
        return;
    };

    if control_name.is_empty() {
        let event_name = doc.form_event_name_at(event_index);
        if handler.is_empty() {
            handler = doc.form_event_value(&event_name);
        }
        match designer::ensure_named_event_handler(&file_path, &handler) {
            Ok(events_path) => {
                open_file(&events_path);
                jump_to_text_in_active_editor(&designer::handler_signature(&file_path, &handler));
                s.status
                    .set_analysis_status(&anyos_std::i18n::tf("Opened handler {}", &[&handler]));
            }
            Err(err) => s.status.set_analysis_status(err),
        }
        return;
    }

    let Some(control) = doc
        .controls
        .iter()
        .find(|control| control.name == control_name)
    else {
        s.status.set_analysis_status("Designer control not found");
        return;
    };
    let event_property = match event_index {
        1 => "OnDoubleClick",
        2 => "OnChanged",
        3 => "OnSubmit",
        _ => "OnClick",
    };
    if handler.is_empty() {
        handler = control.property_value(event_property);
    }
    open_event(&file_path, doc.clone(), &control_name, event_property, &handler);
}

pub fn apply_designer_property_value(value: String) -> bool {
    let s = app();
    if s.selected_designer_file.is_empty() {
        s.status
            .set_analysis_status("Select a designer surface or control first");
        return false;
    }
    let file_path = s.selected_designer_file.clone();
    let control_name = s.selected_designer_control.clone();
    let mut doc = match designer::load_designer(&file_path) {
        Some(doc) => doc,
        None => {
            s.status.set_analysis_status("Could not load designer file");
            return false;
        }
    };
    let before = doc.clone();
    let property_index = s.inspector_panel.selected_property_index();
    if control_name.is_empty() {
        let property_name = doc.form_property_name_at(property_index);
        if let Err(err) = doc.update_form_property(&property_name, &value) {
            s.status.set_analysis_status(err);
            return false;
        }
        if let Err(err) = save_form(&file_path, &doc) {
            s.status.set_analysis_status(err);
            return false;
        }
        record_designer_history(
            "Edit Form Property",
            &file_path,
            before,
            doc.clone(),
            "",
            "",
        );
        s.editor_view
            .update_designer_document(&file_path, doc.clone(), None);
        s.inspector_panel.show_designer(&doc);
        s.status
            .set_analysis_status(&anyos_std::i18n::tf("Updated form.{}", &[&property_name]));
        return true;
    }
    let property_name = doc.control_property_name_at(&control_name, property_index);
    if property_name.starts_with("On") {
        let Some(control) = doc
            .controls
            .iter()
            .find(|control| control.name == control_name)
        else {
            s.status.set_analysis_status("Designer control not found");
            return false;
        };
        // An empty field stands for the usual name.
        let handler = if value.is_empty() {
            control.property_value(&property_name)
        } else {
            value
        };
        open_event(&file_path, doc.clone(), &control_name, &property_name, &handler);
        return true;
    }
    if let Err(err) = doc.update_control_property(&control_name, &property_name, &value) {
        s.status.set_analysis_status(err);
        return false;
    }
    if let Err(err) = save_form(&file_path, &doc) {
        s.status.set_analysis_status(err);
        return false;
    }
    record_designer_history(
        "Edit Control Property",
        &file_path,
        before,
        doc.clone(),
        &control_name,
        &control_name,
    );
    s.editor_view
        .update_designer_document(&file_path, doc.clone(), Some(&control_name));
    s.inspector_panel.show_designer_control(&doc, &control_name);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Updated {}.{}", &[&control_name, &property_name]));
    true
}

fn selected_designer_property(s: &crate::AppState) -> Option<(String, String)> {
    if s.selected_designer_file.is_empty() {
        return None;
    }
    let doc = designer::load_designer(&s.selected_designer_file)?;
    let property_index = s.inspector_panel.selected_property_index();
    if s.selected_designer_control.is_empty() {
        let property_name = doc.form_property_name_at(property_index);
        let value = doc.form_property_value(&property_name);
        Some((property_name, value))
    } else {
        let property_name =
            doc.control_property_name_at(&s.selected_designer_control, property_index);
        let value = doc.control_property_value(&s.selected_designer_control, &property_name);
        Some((property_name, value))
    }
}

fn is_color_property(property_name: &str) -> bool {
    matches!(
        property_name.to_ascii_lowercase().as_str(),
        "textcolor" | "backgroundcolor" | "bordercolor"
    )
}

pub fn delete_selected_designer_control() {
    let s = app();
    if !s.selected_storyboard_file.is_empty() {
        delete_selected_storyboard_segue();
        return;
    }
    if s.selected_designer_file.is_empty() || s.selected_designer_control.is_empty() {
        s.status
            .set_analysis_status("Select a designer control first");
        return;
    }
    let file_path = s.selected_designer_file.clone();
    let control_name = s.selected_designer_control.clone();
    let mut doc = match designer::load_designer(&file_path) {
        Some(doc) => doc,
        None => {
            s.status.set_analysis_status("Could not load designer file");
            return;
        }
    };
    let before = doc.clone();
    if let Err(err) = doc.remove_control(&control_name) {
        s.status.set_analysis_status(err);
        return;
    }
    if let Err(err) = save_form(&file_path, &doc) {
        s.status.set_analysis_status(err);
        return;
    }
    record_designer_history(
        "Delete Control",
        &file_path,
        before,
        doc.clone(),
        &control_name,
        "",
    );
    s.selected_designer_control.clear();
    s.editor_view
        .update_designer_document(&file_path, doc.clone(), None);
    s.inspector_panel.show_designer(&doc);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Deleted control {}", &[&control_name]));
}

pub fn designer_copy_selected_control() -> bool {
    let s = app();
    if s.selected_designer_file.is_empty() || s.selected_designer_control.is_empty() {
        s.status
            .set_analysis_status("Select a designer control first");
        return false;
    }
    let Some(doc) = designer::load_designer(&s.selected_designer_file) else {
        s.status.set_analysis_status("Could not load designer file");
        return false;
    };
    let Some(control) = doc
        .controls
        .iter()
        .find(|control| control.name == s.selected_designer_control)
        .cloned()
    else {
        s.status.set_analysis_status("Designer control not found");
        return false;
    };
    let name = control.name.clone();
    s.designer_clipboard = Some(control);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Copied control {}", &[&name]));
    true
}

pub fn designer_paste_control() -> bool {
    let s = app();
    if s.selected_designer_file.is_empty() {
        s.status
            .set_analysis_status("Open a designer surface first");
        return false;
    }
    let Some(template) = s.designer_clipboard.clone() else {
        s.status.set_analysis_status("No designer control copied");
        return false;
    };
    let file_path = s.selected_designer_file.clone();
    let mut doc = match designer::load_designer(&file_path) {
        Some(doc) => doc,
        None => {
            s.status.set_analysis_status("Could not load designer file");
            return false;
        }
    };
    let before = doc.clone();
    let selected_before = s.selected_designer_control.clone();
    let control_name = match doc.add_control_copy(&template, DESIGNER_SNAP * 2, DESIGNER_SNAP * 2) {
        Ok(name) => name,
        Err(err) => {
            s.status.set_analysis_status(err);
            return false;
        }
    };
    if let Err(err) = save_form(&file_path, &doc) {
        s.status.set_analysis_status(err);
        return false;
    }
    record_designer_history(
        "Paste Control",
        &file_path,
        before,
        doc.clone(),
        &selected_before,
        &control_name,
    );
    s.selected_designer_control = control_name.clone();
    s.editor_view
        .update_designer_document(&file_path, doc.clone(), Some(&control_name));
    s.inspector_panel.show_designer_control(&doc, &control_name);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Pasted control {}", &[&control_name]));
    true
}

pub fn delete_selected_storyboard_segue() -> bool {
    let s = app();
    if s.selected_storyboard_file.is_empty() || s.selected_storyboard_segue.is_empty() {
        return false;
    }
    let file_path = s.selected_storyboard_file.clone();
    let segue_id = s.selected_storyboard_segue.clone();
    let mut doc = match storyboard::load_storyboard(&file_path) {
        Some(doc) => doc,
        None => {
            s.status.set_analysis_status("Could not load storyboard");
            return true;
        }
    };
    let Some(segue) = doc.remove_segue(&segue_id) else {
        s.status.set_analysis_status("Storyboard segue not found");
        s.selected_storyboard_file.clear();
        s.selected_storyboard_segue.clear();
        s.editor_view.refresh_storyboards();
        s.inspector_panel.show_file(&file_path);
        return true;
    };
    if let Err(err) = storyboard::save_storyboard(&file_path, &doc) {
        s.status.set_analysis_status(err);
        return true;
    }

    if let Some((designer_path, form)) = clear_storyboard_source_event_hook(&doc, &segue) {
        s.editor_view
            .update_designer_document(&designer_path, form, Some(&segue.from_control));
    }

    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    s.editor_view.refresh_storyboards();
    s.inspector_panel.show_file(&file_path);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Deleted segue {}", &[&segue_id]));
    true
}

fn clear_storyboard_source_event_hook(
    doc: &storyboard::StoryboardDocument,
    segue: &storyboard::StoryboardSegue,
) -> Option<(String, designer::DesignerDocument)> {
    let scene = doc
        .scenes
        .iter()
        .find(|scene| scene.form_name == segue.from_form)?;
    let mut form = designer::load_designer(&scene.designer_path)?;
    if form.control_property_value(&segue.from_control, &segue.trigger_event) != segue.handler {
        return None;
    }
    if form
        .update_control_property(&segue.from_control, &segue.trigger_event, "")
        .is_err()
    {
        return None;
    }
    if save_form(&scene.designer_path, &form).is_err() {
        return None;
    }
    Some((scene.designer_path.clone(), form))
}

fn record_designer_history(
    label: &str,
    file_path: &str,
    before: designer::DesignerDocument,
    after: designer::DesignerDocument,
    selected_before: &str,
    selected_after: &str,
) {
    if before.to_designer_metadata() == after.to_designer_metadata() {
        return;
    }
    let s = app();
    s.designer_undo.push(DesignerHistoryEntry {
        label: String::from(label),
        file_path: String::from(file_path),
        before,
        after,
        selected_before: String::from(selected_before),
        selected_after: String::from(selected_after),
    });
    s.designer_redo.clear();
    if s.designer_undo.len() > 100 {
        s.designer_undo.remove(0);
    }
}

pub fn undo_designer_action() -> bool {
    let Some(entry) = app().designer_undo.pop() else {
        return false;
    };
    let label = entry.label.clone();
    let file_path = entry.file_path.clone();
    let selected = entry.selected_before.clone();
    if apply_designer_history_document(&entry.file_path, &entry.before, &entry.selected_before) {
        let s = app();
        s.designer_redo.push(entry);
        s.status.set_analysis_status(&anyos_std::i18n::tf("Undid {}", &[&label]));
        if s.designer_redo.len() > 100 {
            s.designer_redo.remove(0);
        }
        true
    } else {
        let s = app();
        s.designer_undo.push(entry);
        s.status
            .set_analysis_status("Could not undo designer action");
        if !file_path.is_empty() {
            s.selected_designer_file = file_path;
            s.selected_designer_control = selected;
        }
        true
    }
}

pub fn redo_designer_action() -> bool {
    let Some(entry) = app().designer_redo.pop() else {
        return false;
    };
    let label = entry.label.clone();
    if apply_designer_history_document(&entry.file_path, &entry.after, &entry.selected_after) {
        let s = app();
        s.designer_undo.push(entry);
        s.status.set_analysis_status(&anyos_std::i18n::tf("Redid {}", &[&label]));
        if s.designer_undo.len() > 100 {
            s.designer_undo.remove(0);
        }
        true
    } else {
        let s = app();
        s.designer_redo.push(entry);
        s.status
            .set_analysis_status("Could not redo designer action");
        true
    }
}

fn apply_designer_history_document(
    file_path: &str,
    doc: &designer::DesignerDocument,
    selected_control: &str,
) -> bool {
    let s = app();
    if save_form(file_path, doc).is_err() {
        return false;
    }
    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    s.selected_designer_file = String::from(file_path);
    s.selected_designer_control = String::from(selected_control);
    s.editor_view.update_designer_document(
        file_path,
        doc.clone(),
        if selected_control.is_empty() {
            None
        } else {
            Some(selected_control)
        },
    );
    if selected_control.is_empty() {
        s.inspector_panel.show_designer(doc);
    } else {
        s.inspector_panel
            .show_designer_control(doc, selected_control);
    }
    s.editor_view.refresh_storyboards_for_designer(file_path);
    true
}

pub fn toggle_inspector() {
    let s = app();
    s.config.inspector_visible = !s.config.inspector_visible;
    s.fit_workspace();
    s.config.save_layout();
}

pub fn show_new_ui_form_dialog() {
    let s = app();
    let root = match s.current_project.as_ref() {
        Some(project) => project.root.clone(),
        None => {
            s.status.set_analysis_status("Open a project first");
            return;
        }
    };
    let default_name = designer::next_form_name(&root, "MainForm");
    crate::ui::input_dialog::show(
        crate::ui::input_dialog::Text {
            title: anyos_std::i18n::t("New UI Form"),
            label: anyos_std::i18n::t("Form name"),
            value: &default_name,
            accept: anyos_std::i18n::t("Create"),
        },
        |name| {
            create_ui_form_named(String::from(name));
        },
    );
}

pub fn show_new_storyboard_dialog() {
    let s = app();
    let root = match s.current_project.as_ref() {
        Some(project) => project.root.clone(),
        None => {
            s.status.set_analysis_status("Open a project first");
            return;
        }
    };
    let default_name = next_storyboard_name(&root, "Main");
    crate::ui::input_dialog::show(
        crate::ui::input_dialog::Text {
            title: anyos_std::i18n::t("New Storyboard"),
            label: anyos_std::i18n::t("Storyboard name"),
            value: &default_name,
            accept: anyos_std::i18n::t("Create"),
        },
        |name| {
            create_storyboard_named(String::from(name), false);
        },
    );
}

pub fn create_storyboard() {
    let s = app();
    let root = match s.current_project.as_ref() {
        Some(project) => project.root.clone(),
        None => {
            s.status.set_analysis_status("Open a project first");
            return;
        }
    };
    let name = next_storyboard_name(&root, "Main");
    let _ = create_storyboard_named(name, false);
}

pub fn create_storyboard_named(storyboard_name: String, set_startup: bool) -> bool {
    let s = app();
    let (root, target) = match s.current_project.as_ref() {
        Some(project) => (
            project.root.clone(),
            if project.project_type == project::ProjectType::NodeJS {
                designer::UiCodeTarget::Node
            } else {
                designer::UiCodeTarget::Rust
            },
        ),
        None => {
            s.status.set_analysis_status("Open a project first");
            return false;
        }
    };
    let storyboard_name = storyboard_name.trim();
    if !is_valid_storyboard_name(storyboard_name) {
        s.status
            .set_analysis_status("The name contains characters that a file name cannot have");
        return false;
    }
    let ui_dir = format!("{}/src/ui", root);
    let _ = anyos_std::fs::mkdir(&format!("{}/src", root));
    let _ = anyos_std::fs::mkdir(&ui_dir);
    let path = format!("{}/{}.Storyboard", ui_dir, storyboard_name);
    if crate::util::path::exists(&path) {
        s.status.set_analysis_status("Storyboard already exists");
        return false;
    }
    let doc = storyboard::StoryboardDocument {
        name: String::from(storyboard_name),
        scenes: Vec::new(),
        segues: Vec::new(),
    };
    if let Err(err) = storyboard::save_storyboard_for_target(&path, &doc, target) {
        s.status.set_analysis_status(err);
        return false;
    }
    if set_startup {
        set_startup_storyboard(path.clone());
    } else if let Some(project) = s.current_project.as_ref() {
        s.sidebar.populate_project(project, &s.task_mgr);
    }
    open_file(&path);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Created Storyboard {}", &[&storyboard_name]));
    true
}

pub fn set_startup_storyboard(storyboard_path: String) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        s.status.set_analysis_status("Open a project first");
        return;
    };
    let project_root = project.root.clone();
    let target = if project.project_type == project::ProjectType::NodeJS {
        storyboard::UiCodeTarget::Node
    } else {
        storyboard::UiCodeTarget::Rust
    };
    if storyboard_path.is_empty() {
        if let Some(solution) = s.solution.as_mut() {
            solution.startup_storyboard.clear();
            let _ = solution.save();
        }
        if let Some(project) = s.current_project.as_ref() {
            s.sidebar.populate_project(project, &s.task_mgr);
        }
        s.status.set_analysis_status("Startup Storyboard cleared");
        return;
    }

    match storyboard::ensure_startup_main_for_target(&project_root, &storyboard_path, target) {
        Ok(created_main) => {
            if s.solution.is_none() {
                s.solution = s
                    .current_project
                    .as_ref()
                    .map(crate::logic::solution::SolutionMetadata::load);
            }
            if let Some(solution) = s.solution.as_mut() {
                solution.startup_storyboard = storyboard_path;
                if let Err(err) = solution.save() {
                    s.status.set_analysis_status(err);
                    return;
                }
            }
            if let Some(project) = s.current_project.as_ref() {
                s.sidebar.populate_project(project, &s.task_mgr);
            }
            if created_main {
                s.status
                    .set_analysis_status("Startup Storyboard saved; startup source generated");
            } else {
                s.status
                    .set_analysis_status("Startup Storyboard saved; existing src/main.rs kept");
            }
        }
        Err(err) => s.status.set_analysis_status(err),
    }
}

pub fn manage_crates() {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        s.status.set_analysis_status("Open a project first");
        return;
    };
    if project.project_type == project::ProjectType::NodeJS {
        crate::ui::node_package_manager_dialog::show();
    } else {
        crate::ui::crate_manager_dialog::show();
    }
}

pub fn add_node_package(name: String, version: String, kind_index: u32) {
    let s = app();
    let Some(ref project) = s.current_project else {
        s.status.set_analysis_status("Open a Node project first");
        return;
    };
    let kind = node_packages::NodeDependencyKind::from_index(kind_index);
    match node_packages::add_or_update_package(project, &name, &version, kind) {
        Ok(()) => {
            refresh_project_metadata();
            app()
                .status
                .set_analysis_status(&anyos_std::i18n::tf("Updated npm package {}", &[&(name.trim())]));
        }
        Err(err) => s.status.set_analysis_status(err),
    }
}

pub fn remove_node_package(name: String) {
    let s = app();
    let Some(ref project) = s.current_project else {
        s.status.set_analysis_status("Open a Node project first");
        return;
    };
    match node_packages::remove_package(project, &name) {
        Ok(()) => {
            refresh_project_metadata();
            app()
                .status
                .set_analysis_status(&anyos_std::i18n::tf("Removed npm package {}", &[&(name.trim())]));
        }
        Err(err) => s.status.set_analysis_status(err),
    }
}

pub fn restore_node_packages() {
    spawn_node_package_task("install", tasks::TaskCategory::Custom, "npm install");
}

pub fn repair_node_generated_files_on_open() {
    let s = app();
    let Some(ref project) = s.current_project else {
        return;
    };
    if super::subsystem::managed(project) || project.project_type != project::ProjectType::NodeJS {
        return;
    }
    let changed = designer::regenerate_node_forms_for_project(&project.root);
    if changed > 0 {
        s.output.append_line(&format!(
            "[Node] Regenerated {} generated UI file set(s)",
            changed
        ));
    }
}

pub fn auto_restore_node_packages_on_open() {
    let s = app();
    if !s.config.node_auto_install_on_open {
        return;
    }
    if s.build_process.is_some() {
        return;
    }
    let Some(ref project) = s.current_project else {
        return;
    };
    if project.project_type != project::ProjectType::NodeJS {
        return;
    }
    if !path::exists(&format!("{}/package.json", project.root)) {
        return;
    }
    // Those of anyOS are always there, and tools are not needed to run it.
    let deps: Vec<_> = node_packages::packages_for_project(project)
        .into_iter()
        .filter(|p| p.kind == node_packages::NodeDependencyKind::Runtime && !p.name.starts_with("@anyos/"))
        .collect();
    if deps.is_empty() {
        return;
    }
    if path::is_directory(&format!("{}/node_modules", project.root)) {
        s.output.append_line(&format!(
            "[Node] {} package dependency/dependencies declared; node_modules already present",
            deps.len()
        ));
        return;
    }

    s.status
        .set_analysis_status("Node dependencies missing. Choose Install/Restore in Node Packages.");
    s.output.append_line(
        "[Node] Dependencies missing. Choose Install/Restore in Node Packages to run npm install.",
    );
}

pub fn check_node_package_updates() {
    spawn_node_package_task("outdated", tasks::TaskCategory::Check, "npm outdated");
}

pub fn update_node_packages() {
    spawn_node_package_task("update", tasks::TaskCategory::Custom, "npm update");
}

fn spawn_node_package_task(args: &str, category: tasks::TaskCategory, label: &str) {
    let s = app();
    let Some(ref project) = s.current_project else {
        s.status.set_analysis_status("Open a Node project first");
        return;
    };
    if super::subsystem::managed(project) {
        if project.project_type == project::ProjectType::NodeJS
            && super::subsystem::linux("node")
            && super::subsystem::linux("npm")
        {
            if let Some(args) = super::workspace::linux_command(
                &project.root,
                "node",
                // Its moving bar is meant for a terminal.
                &format!("/usr/bin/npm {args} --no-progress"),
            ) {
                let mut task =
                    tasks::Task::new(label, category, "/System/bin/lxe", &args, &project.root);
                task.display_label = format!("LXE · {label}");
                execute_task_direct(&task);
                return;
            }
        }
        s.status
            .set_analysis_status("Node.js or npm is missing in the Linux environment.");
        return;
    }
    let cmd = if s.config.npm_path.is_empty() {
        crate::logic::config::find_tool("npm")
    } else {
        s.config.npm_path.clone()
    };
    if !cmd.is_empty() {
        anyos_std::fs::chdir(&project.root);
        s.output.show_output();
        s.output.append_line(&format!("$ {}", label));
        s.build_process = build::BuildProcess::spawn(&cmd, args);
        s.active_task_category = Some(category);
        if s.build_process.is_some() {
            crate::start_build_timer();
        }
    } else {
        s.status
            .set_analysis_status("npm was not found. Install the tools for Node.js first.");
    }
}

pub fn manage_connected_services() {
    let s = app();
    if s.current_project.is_none() {
        s.status.set_analysis_status("Open a Rust project first");
        return;
    }
    crate::ui::connected_services_dialog::show();
}

pub fn add_connected_service(
    name: String,
    endpoint: String,
    module_name: String,
    kind_index: u32,
) -> Result<String, String> {
    let s = app();
    let Some(ref project) = s.current_project else {
        return Err(String::from("Open a Rust project first"));
    };
    let kind = crate::logic::connected_services::ConnectedServiceKind::from_index(kind_index);
    match crate::logic::connected_services::add_service(
        project,
        &name,
        &endpoint,
        &module_name,
        kind,
    ) {
        Ok(service) => {
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
            s.status
                .set_analysis_status(&anyos_std::i18n::tf("Generated connected service {}", &[&service.name]));
            s.output.append_line(&format!(
                "[Connected Services] Generated {} in {}",
                service.name, service.output_dir
            ));
            Ok(format!("Generated {}", service.name))
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            Err(String::from(err))
        }
    }
}

pub fn regenerate_connected_services() -> Result<String, String> {
    let s = app();
    let Some(ref project) = s.current_project else {
        return Err(String::from("Open a Rust project first"));
    };
    let services = crate::logic::connected_services::services_for_project(project);
    let mut count = 0usize;
    for service in &services {
        match crate::logic::connected_services::regenerate_service(project, &service.module_name) {
            Ok(_) => count += 1,
            Err(err) => {
                s.status.set_analysis_status(err);
                return Err(String::from(err));
            }
        }
    }
    match crate::logic::connected_services::regenerate_all(project) {
        Ok(_) => {
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
            let msg = format!("Regenerated {} connected services", count);
            s.status.set_analysis_status(&msg);
            s.output
                .append_line(&format!("[Connected Services] {}", msg));
            Ok(msg)
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            Err(String::from(err))
        }
    }
}

pub fn remove_first_connected_service() -> Result<String, String> {
    let s = app();
    let Some(ref project) = s.current_project else {
        return Err(String::from("Open a Rust project first"));
    };
    let Some(module_name) = crate::logic::connected_services::first_service_module(project) else {
        return Err(String::from("No connected service to remove"));
    };
    match crate::logic::connected_services::remove_service(project, &module_name) {
        Ok(()) => {
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
            let msg = format!("Removed connected service {}", module_name);
            s.status.set_analysis_status(&msg);
            s.output
                .append_line(&format!("[Connected Services] {}", msg));
            Ok(msg)
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            Err(String::from(err))
        }
    }
}

pub fn show_project_properties() {
    let s = app();
    if s.current_project.is_none() {
        s.status.set_analysis_status("Open a Rust project first");
        return;
    }
    crate::ui::project_properties_dialog::show();
}

pub fn check_crate_updates_on_open() {
    let s = app();
    let Some(ref project) = s.current_project else {
        return;
    };
    let deps = crates::dependencies_for_project(project);
    if deps.is_empty() {
        return;
    }
    s.output.append_line(&format!(
        "[Crates] {}",
        crates::update_check_message(deps.len())
    ));
}

pub fn add_crate_dependency(name: String, version: String, kind_index: u32) {
    let s = app();
    let Some(ref project) = s.current_project else {
        s.status.set_analysis_status("Open a Rust project first");
        return;
    };
    let kind = crates::DependencyKind::from_index(kind_index);
    match crates::add_dependency(project, &name, &version, kind) {
        Ok(()) => {
            refresh_project_metadata();
            app()
                .status
                .set_analysis_status(&anyos_std::i18n::tf("Added crate dependency {}", &[&(name.trim())]));
        }
        Err(err) => s.status.set_analysis_status(err),
    }
}

pub fn update_crate_dependency(name: String, version: String, kind_index: u32) {
    let s = app();
    let Some(ref project) = s.current_project else {
        s.status.set_analysis_status("Open a Rust project first");
        return;
    };
    let kind = crates::DependencyKind::from_index(kind_index);
    match crates::update_dependency(project, &name, &version, kind) {
        Ok(()) => {
            refresh_project_metadata();
            app()
                .status
                .set_analysis_status(&anyos_std::i18n::tf("Updated crate dependency {}", &[&(name.trim())]));
        }
        Err(err) => s.status.set_analysis_status(err),
    }
}

pub fn refresh_project_metadata() {
    let s = app();
    if let Some(ref mut project) = s.current_project {
        project.refresh();
        s.task_mgr.detect_from_project(project, &s.config);
        s.run_panel.update(&s.task_mgr);
        s.sidebar.populate_project(project, &s.task_mgr);
        s.status.set_project_type(&project.display_context());
        refresh_run_config_selector();
        super::testing::changed();
    }
}

pub fn create_ui_form_named(form_name: String) -> bool {
    let s = app();
    let (root, target) = match s.current_project.as_ref() {
        Some(project) => (
            project.root.clone(),
            if project.project_type == project::ProjectType::NodeJS {
                designer::UiCodeTarget::Node
            } else {
                designer::UiCodeTarget::Rust
            },
        ),
        None => {
            s.status.set_analysis_status("Open a project first");
            return false;
        }
    };
    if !designer::is_valid_form_name(&form_name) {
        s.status
            .set_analysis_status("Use a valid type name, for example MainForm");
        return false;
    }
    if designer::form_exists(&root, &form_name) {
        s.status
            .set_analysis_status("A UI form with this name already exists");
        return false;
    }
    match designer::create_form_files_for_target(&root, &form_name, target) {
        Ok(()) => {
            let designer_path = designer::designer_file_path(&root, &form_name);
            let synced_storyboards = storyboard::sync_storyboards_for_project(&root);
            if synced_storyboards > 0 {
                s.status.set_analysis_status(&anyos_std::i18n::tf("Created Rust UI form and added it to {} storyboard(s)", &[&synced_storyboards]));
            } else {
                s.status
                    .set_analysis_status("Created Rust UI form and designer files");
            }
            open_file(&designer_path);
            if let Some(ref project) = s.current_project {
                s.sidebar.populate_project(project, &s.task_mgr);
            }
            s.editor_view.refresh_storyboards();
            true
        }
        Err(err) => {
            s.status.set_analysis_status(err);
            false
        }
    }
}

pub fn open_file_to_side(file_path: &str) {
    let s = app();
    ensure_split_visible();

    if let Some(idx) = s.side_file_mgr.find_open(file_path) {
        show_side_tab(idx);
        return;
    }

    let content = file_manager::read_file(file_path);
    let idx = s.side_file_mgr.add_file(file_path);
    s.side_editor_view
        .create_editor_with_mode(file_path, content.as_deref(), &s.config, true);
    show_side_tab(idx);
}

pub fn open_active_file_to_side() {
    let s = app();
    if let Some(file) = s.file_mgr.active_file() {
        let owned = file.path.clone();
        open_file_to_side(&owned);
    }
}

/// Shows an open file and everything that belongs to it.
pub fn activate_tab(index: usize) {
    let s = app();
    s.file_mgr.set_active(index);
    super::assist::hide_offer();
    s.editor_view.set_active(index);
    super::assist::attend(index);
    update_status();
    refresh_symbols();
}

pub fn close_tab(index: usize) {
    if app().file_mgr.files.get(index).is_some_and(|f| f.modified) {
        // The user sees what the question is about.
        activate_tab(index);
    }
    crate::ui::unsaved_dialog::before(Some(index), move || close_confirmed(index));
}

fn close_confirmed(index: usize) {
    let s = app();
    if index >= s.file_mgr.count() {
        return;
    }
    let path = s.file_mgr.files[index].path.clone();
    s.editor_view.remove_editor(index);
    let new_active = s.file_mgr.remove(index);
    super::webviews::tab_closed(&path);
    if s.file_mgr.count() > 0 {
        s.editor_view.set_active(new_active);
        s.editor_view
            .update_tab_labels(&s.file_mgr.tab_labels(), new_active);
    } else {
        s.editor_view.update_tab_labels("", 0);
        s.status.set_analysis_status("");
    }
    update_status();
    persist_session();
}

/// An extension closes the tab of its page.
pub fn close_page_tab(side: bool, index: usize) {
    if side {
        close_side_tab(index);
    } else {
        close_confirmed(index);
    }
}

pub fn activate_side_tab(index: usize) {
    let s = app();
    let Some(file) = s.side_file_mgr.files.get(index) else { return };
    let name = super::webviews::title(&file.path).unwrap_or(&file.path);
    s.side_editor_view.set_breadcrumb(name);
    s.side_file_mgr.set_active(index);
    s.side_editor_view.set_active(index);
}

/// Shows a tab of the editor beside, also when that is hidden.
pub fn show_side_tab(index: usize) {
    ensure_split_visible();
    activate_side_tab(index);
    let s = app();
    s.side_editor_view
        .update_tab_labels(&s.side_file_mgr.tab_labels(), s.side_file_mgr.active);
}

/// Reads the project folder again.
pub fn refresh_explorer() {
    let s = app();
    if let Some(ref proj) = s.current_project {
        s.sidebar.populate_project(proj, &s.task_mgr);
    }
}

/// The path below `new` for a path that was `old` or below it.
fn moved_path(path: &str, old: &str, new: &str) -> Option<String> {
    let rest = path.strip_prefix(old)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{new}{rest}"))
}

/// Open files and breakpoints follow a file or folder to its new name.
pub fn path_renamed(old: &str, new: &str) {
    let s = app();
    for index in (0..s.file_mgr.count()).rev() {
        let Some(target) = moved_path(&s.file_mgr.files[index].path, old, new) else {
            continue;
        };
        // Forms and pictures remember where they came from.
        if s.editor_view.is_text_editor(index) {
            s.file_mgr.files[index].path = target;
        } else {
            close_confirmed(index);
        }
    }
    for b in &mut s.debug.breakpoints {
        if let Some(target) = moved_path(&b.file_path, old, new) {
            b.file_path = target;
        }
    }
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    update_status();
    persist_session();
}

/// Closes files that were deleted. Unsaved text stays open.
pub fn path_deleted(target: &str) {
    let s = app();
    for index in (0..s.file_mgr.count()).rev() {
        let file = &s.file_mgr.files[index];
        if !file.modified && moved_path(&file.path, target, "").is_some() {
            close_confirmed(index);
        }
    }
    s.debug
        .breakpoints
        .retain(|b| moved_path(&b.file_path, target, "").is_none());
}

pub fn close_side_tab(index: usize) {
    let s = app();
    if index >= s.side_file_mgr.count() {
        return;
    }
    let path = s.side_file_mgr.files[index].path.clone();
    s.side_editor_view.remove_editor(index);
    let new_active = s.side_file_mgr.remove(index);
    super::webviews::tab_closed(&path);
    if s.side_file_mgr.count() > 0 {
        activate_side_tab(new_active);
        s.side_editor_view
            .update_tab_labels(&s.side_file_mgr.tab_labels(), new_active);
    } else {
        // An empty editor beside only takes space.
        if s.split_visible {
            toggle_editor_split();
        }
        s.side_editor_view.update_tab_labels("", 0);
        s.side_editor_view
            .set_breadcrumb("Open a file to the side for reference");
    }
}

pub fn toggle_editor_split() {
    let s = app();
    s.split_visible = !s.split_visible;
    if s.split_visible {
        s.editor_groups_split.set_split_ratio(58);
        s.side_editor_view.panel.set_visible(true);
    } else {
        s.editor_groups_split.set_split_ratio(100);
        s.side_editor_view.panel.set_visible(false);
    }
}

fn save_all_files(s: &mut AppState) {
    for i in 0..s.file_mgr.count() {
        if s.file_mgr.files[i].modified {
            save_index(s, i);
        }
    }
}

/// Saves an open file. False if that did not work.
pub fn save_path(file: &str) -> bool {
    let s = app();
    let Some(index) = s.file_mgr.find_open(file) else {
        return false;
    };
    save_index(s, index);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    s.file_mgr.files.get(index).is_some_and(|f| !f.modified)
}

fn editor_text(s: &mut AppState, index: usize) -> Option<Vec<u8>> {
    // get_text returns the copied length. Grow until the entire document fits.
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let n = s.editor_view.get_editor_text(index, &mut buf) as usize;
        if n < buf.len() {
            buf.truncate(n);
            return Some(buf);
        }
        if buf.try_reserve_exact(buf.len()).is_err() {
            s.status.set_analysis_status(t("Not enough memory to save this file"));
            return None;
        }
        buf.resize(buf.len() * 2, 0);
    }
}

fn save_index(s: &mut AppState, index: usize) {
    if let Some(page) = s.file_mgr.files.get(index).filter(|f| super::webviews::title(&f.path).is_some()) {
        return super::webviews::save(&page.path);
    }
    if !s.editor_view.is_text_editor(index) {
        s.status
            .set_analysis_status("This viewer does not edit text content");
        return;
    }
    let Some(f) = s.file_mgr.files.get(index) else {
        return;
    };
    let path = if f.is_untitled {
        let name = path::basename(&f.path);
        let name = s.current_project.as_ref().map_or(String::from(name), |p| path::join(&p.root, name));
        let Some(path) = libanyui_client::FileDialog::save_file(&name) else {
            return;
        };
        if s.file_mgr.find_open(&path).is_some_and(|i| i != index) {
            s.status.set_analysis_status("File is already open");
            return;
        }
        path
    } else {
        f.path.clone()
    };
    let Some(text) = editor_text(s, index) else { return };
    if file_manager::write_file(&path, &text) {
        s.file_mgr.files[index].is_untitled = false;
        s.file_mgr.files[index].path = path;
        s.file_mgr.mark_saved(index);
        if let Some(file) = s.file_mgr.files.get(index) {
            debugging::text_saved(&file.path);
            super::testing::saved(&file.path);
        }
        super::assist::saved(index);
    } else {
        s.status.set_analysis_status("Unable to save file");
    }
}

pub fn autosave_editor(index: usize) {
    let s = app();
    if !s.config.auto_save || index >= s.file_mgr.count() || s.file_mgr.files[index].is_untitled {
        return;
    }
    save_index(s, index);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
}

// ════════════════════════════════════════════════════════════════
//  Live analysis
// ════════════════════════════════════════════════════════════════

#[derive(Clone)]
struct ProblemTarget {
    file_path: String,
    line: u32,
    column: u32,
    message: String,
}

pub fn schedule_live_check(editor_index: usize) {
    super::source_control::show_conflicts();
    let s = app();
    if !s.editor_view.is_text_editor(editor_index) {
        if let Some(file) = s.file_mgr.files.get(editor_index) {
            s.diagnostics
                .remove_source_for_file(live_analysis::LIVE_SOURCE, &file.path);
            s.diagnostics
                .remove_source_for_file(live_analysis::LIVE_CHECK_SOURCE, &file.path);
            refresh_problem_views();
        }
        return;
    }
    if assist::attend(editor_index) {
        return;
    }
    run_static_analysis_for_editor(editor_index);

    let file = match s.file_mgr.files.get(editor_index) {
        Some(file) => file,
        None => return,
    };
    let file_path = file.path.clone();
    let file_version = file.version;
    s.diagnostics
        .remove_source_for_file(live_analysis::LIVE_CHECK_SOURCE, &file_path);
    s.live_check.queue(editor_index, file_version, 3);
    refresh_problem_views();
    crate::start_live_check_timer();
}

pub fn analyze_active_file() {
    let active = {
        let s = app();
        if s.file_mgr.count() == 0 {
            s.status.set_analysis_status("No file to analyze");
            return;
        }
        s.file_mgr.active
    };
    schedule_live_check(active);
    app().output.show_problems();
    update_status();
}

pub fn restart_live_analysis() {
    let active = {
        let s = app();
        if s.file_mgr.count() == 0 {
            s.status.set_analysis_status("No file to analyze");
            return;
        }
        if let Some(proc) = s.live_check_process.as_mut() {
            proc.kill();
        }
        s.live_check_process = None;
        s.live_check.reset();
        s.diagnostics.remove_source(live_analysis::LIVE_SOURCE);
        s.diagnostics
            .remove_source(live_analysis::LIVE_CHECK_SOURCE);
        s.status.set_analysis_status("Live analysis restarted");
        s.file_mgr.active
    };
    crate::stop_live_check_timer();
    refresh_problem_views();
    schedule_live_check(active);
    app().output.show_problems();
    update_status();
}

pub fn clear_problems() {
    {
        let s = app();
        if let Some(proc) = s.live_check_process.as_mut() {
            proc.kill();
        }
        s.live_check_process = None;
        s.diagnostics.clear();
        s.live_check.reset();
        s.status.set_analysis_status("Problems cleared");
    }
    crate::stop_live_check_timer();
    refresh_problem_views();
    update_status();
    app().output.show_problems();
}

pub fn set_problem_filter(filter: ProblemFilter) {
    {
        let s = app();
        s.problems_panel.set_filter(filter);
        s.status.set_analysis_status(problem_filter_status(filter));
    }
    refresh_problem_views();
    app().output.show_problems();
}

fn problem_filter_status(filter: ProblemFilter) -> &'static str {
    match filter {
        ProblemFilter::All => "Error List: all problems",
        ProblemFilter::Errors => "Error List: errors",
        ProblemFilter::Warnings => "Error List: warnings",
        ProblemFilter::CurrentFile => "Error List: current file",
    }
}

pub fn next_problem() {
    navigate_problem(ProblemDirection::Next);
}

pub fn previous_problem() {
    navigate_problem(ProblemDirection::Previous);
}

#[derive(Clone, Copy)]
enum ProblemDirection {
    Next,
    Previous,
}

fn navigate_problem(direction: ProblemDirection) {
    let (targets, active_file, cursor_line, cursor_col) = {
        let s = app();
        let project_root = s.current_project.as_ref().map(|p| p.root.as_str());
        let filter = s.problems_panel.filter();
        let active_path = s.file_mgr.active_file().map(|f| f.path.as_str());
        let mut targets = Vec::new();
        for diag in &s.diagnostics.diagnostics {
            if !diag.has_location() {
                continue;
            }
            let resolved = resolve_diagnostic_path(&diag.file_path, project_root);
            if !problem_filter_accepts(filter, diag.severity, &resolved, active_path) {
                continue;
            }
            targets.push(ProblemTarget {
                file_path: resolved,
                line: diag.line,
                column: diag.column,
                message: diag.message.clone(),
            });
        }
        targets.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then(a.line.cmp(&b.line))
                .then(a.column.cmp(&b.column))
        });

        let active_file = s.file_mgr.active_file().map(|f| f.path.clone());
        let (row, col) = if active_file.is_some() {
            s.editor_view.get_cursor(s.file_mgr.active)
        } else {
            (0, 0)
        };
        (targets, active_file, row + 1, col + 1)
    };

    if targets.is_empty() {
        let s = app();
        s.status.set_analysis_status("No problems");
        s.output.show_problems();
        return;
    }

    let idx = select_problem_target(
        &targets,
        active_file.as_deref(),
        cursor_line,
        cursor_col,
        direction,
    );
    open_problem_target(&targets[idx]);
}

fn select_problem_target(
    targets: &[ProblemTarget],
    active_file: Option<&str>,
    cursor_line: u32,
    cursor_col: u32,
    direction: ProblemDirection,
) -> usize {
    let active_file = match active_file {
        Some(file) => file,
        None => {
            return match direction {
                ProblemDirection::Next => 0,
                ProblemDirection::Previous => targets.len() - 1,
            };
        }
    };

    match direction {
        ProblemDirection::Next => targets
            .iter()
            .position(|target| problem_after(target, active_file, cursor_line, cursor_col))
            .unwrap_or(0),
        ProblemDirection::Previous => targets
            .iter()
            .rposition(|target| problem_before(target, active_file, cursor_line, cursor_col))
            .unwrap_or(targets.len() - 1),
    }
}

fn problem_after(target: &ProblemTarget, file_path: &str, line: u32, column: u32) -> bool {
    target.file_path.as_str() > file_path
        || (target.file_path == file_path
            && (target.line > line || (target.line == line && target.column > column)))
}

fn problem_before(target: &ProblemTarget, file_path: &str, line: u32, column: u32) -> bool {
    target.file_path.as_str() < file_path
        || (target.file_path == file_path
            && (target.line < line || (target.line == line && target.column < column)))
}

fn open_problem_target(target: &ProblemTarget) {
    open_file(&target.file_path);
    {
        let s = app();
        if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
            editor.set_cursor(
                target.line.saturating_sub(1),
                target.column.saturating_sub(1),
            );
        }
        let label = format!("Problem: {}", target.message);
        s.status.set_analysis_status(&label);
        s.output.show_problems();
    }
    update_status();
}

fn problem_filter_accepts(
    filter: ProblemFilter,
    severity: diagnostics::Severity,
    file_path: &str,
    active_file: Option<&str>,
) -> bool {
    match filter {
        ProblemFilter::All => true,
        ProblemFilter::Errors => severity == diagnostics::Severity::Error,
        ProblemFilter::Warnings => severity == diagnostics::Severity::Warning,
        ProblemFilter::CurrentFile => active_file
            .map(|active| {
                file_path == active || path::basename(file_path) == path::basename(active)
            })
            .unwrap_or(false),
    }
}

fn resolve_diagnostic_path(file_path: &str, project_root: Option<&str>) -> String {
    if file_path.starts_with('/') {
        return String::from(file_path);
    }
    if let Some(root) = project_root {
        return path::join(root, file_path);
    }
    String::from(file_path)
}

pub fn poll_live_check() {
    let mut finished_output: Option<String> = None;

    {
        let s = app();
        if let Some(ref mut proc) = s.live_check_process {
            let mut buf = [0u8; 1024];
            while let Some(n) = proc.poll_output(&mut buf) {
                if let Ok(text) = core::str::from_utf8(&buf[..n]) {
                    s.live_check.output_buffer.push_str(text);
                }
            }
            if proc.check_finished().is_some() {
                finished_output = Some(s.live_check.output_buffer.clone());
                s.live_check_process = None;
                s.live_check.output_buffer.clear();
            }
        }
    }

    if let Some(output) = finished_output {
        finish_external_live_check(&output);
    }

    let s = app();
    if s.live_check_process.is_some() {
        return;
    }

    if s.live_check.debounce_ticks > 0 {
        s.live_check.debounce_ticks -= 1;
        return;
    }

    if let Some(check) = s.live_check.take_pending() {
        if s.build_process.is_some() {
            s.live_check.requeue(check, 2);
            s.status.set_analysis_status("Analysis waiting");
            return;
        }
        if start_external_live_check(check.editor_index, check.version) {
            return;
        }
    }

    if s.live_check.pending.is_none() && s.live_check_process.is_none() {
        crate::stop_live_check_timer();
    }
}

fn run_static_analysis_for_editor(editor_index: usize) {
    let s = app();
    let file = match s.file_mgr.files.get(editor_index) {
        Some(file) => file,
        None => return,
    };
    let file_path = file.path.clone();

    let mut buf = vec![0u8; 256 * 1024];
    let len = s.editor_view.get_editor_text(editor_index, &mut buf);
    let text = match core::str::from_utf8(&buf[..len as usize]) {
        Ok(text) => text,
        Err(_) => {
            s.diagnostics
                .remove_source_for_file(live_analysis::LIVE_SOURCE, &file_path);
            s.diagnostics.diagnostics.push(diagnostics::Diagnostic {
                severity: diagnostics::Severity::Error,
                file_path,
                line: 1,
                column: 1,
                end_line: 1,
                end_column: 1,
                message: String::from("file is not valid UTF-8"),
                code: None,
                source: String::from(live_analysis::LIVE_SOURCE),
            });
            refresh_problem_views();
            return;
        }
    };

    let live_diags = language_service::analyze_document_with_config(&file_path, text, &s.config);
    s.diagnostics
        .remove_source_for_file(live_analysis::LIVE_SOURCE, &file_path);
    s.diagnostics.append_many(live_diags);
    refresh_problem_views();
}

fn start_external_live_check(editor_index: usize, expected_version: u32) -> bool {
    let s = app();
    // Never launch the native project checker for an LXE or WXE workspace.
    if s.current_project
        .as_ref()
        .is_some_and(super::subsystem::managed)
    {
        return false;
    }
    let file = match s.file_mgr.files.get(editor_index) {
        Some(file) => file,
        None => return false,
    };
    if file.version != expected_version {
        s.live_check.queue(editor_index, file.version, 2);
        s.status.set_analysis_status("Analysis queued");
        crate::start_live_check_timer();
        return true;
    }
    if file.is_untitled {
        s.status.set_analysis_status("Live analysis");
        return false;
    }
    if file.modified {
        s.status.set_analysis_status("Live analysis: unsaved");
        return false;
    }

    let ctx = language_service::ServiceContext {
        config: &s.config,
        project: s.current_project.as_ref(),
        task_mgr: &s.task_mgr,
    };
    let cmd = match language_service::check_command(&file.path, &ctx) {
        Some(cmd) => cmd,
        None => {
            s.status.set_analysis_status("Live analysis");
            return false;
        }
    };

    if !cmd.working_dir.is_empty() {
        anyos_std::fs::chdir(&cmd.working_dir);
    }
    s.live_check
        .begin_running(&file.path, file.version, &cmd.label);
    s.live_check_process = build::BuildProcess::spawn(&cmd.command, &cmd.args);
    if s.live_check_process.is_some() {
        s.status
            .set_analysis_status(&anyos_std::i18n::tf("Checking: {}", &[&cmd.label]));
        true
    } else {
        s.status.set_analysis_status("Live check failed");
        s.live_check.finish_running();
        false
    }
}

fn finish_external_live_check(output: &str) {
    let s = app();
    let is_stale = if let Some(ref running) = s.live_check.running {
        s.file_mgr
            .files
            .iter()
            .any(|file| file.path == running.file_path && file.version != running.version)
    } else {
        false
    };
    if is_stale {
        s.live_check.finish_running();
        s.status.set_analysis_status("");
        refresh_problem_views();
        return;
    }

    s.diagnostics
        .remove_source(live_analysis::LIVE_CHECK_SOURCE);
    if !output.trim().is_empty() {
        let mut parsed = diagnostics::DiagnosticSet::new();
        parsed.parse_output(output);
        for diag in &mut parsed.diagnostics {
            diag.source = String::from(live_analysis::LIVE_CHECK_SOURCE);
        }
        s.diagnostics.append_many(parsed.diagnostics);
    }

    let label = if s.live_check.label.is_empty() {
        String::from("Live analysis")
    } else {
        format!("Checked: {}", s.live_check.label)
    };
    s.status.set_analysis_status(&label);
    s.live_check.finish_running();
    refresh_problem_views();
}

pub fn refresh_problem_views() {
    let s = app();
    let active_path = s.file_mgr.active_file().map(|f| f.path.clone());
    s.problems_panel.set_current_file(active_path.as_deref());
    s.problems_panel.update(&s.diagnostics);
    refresh_editor_diagnostics();
    update_status();
}

// ════════════════════════════════════════════════════════════════
//  Task execution
// ════════════════════════════════════════════════════════════════

pub fn execute_task(task_idx: usize) {
    let s = app();
    if let Some(task) = s.task_mgr.tasks.get(task_idx) {
        let task_clone = task.clone();
        execute_task_direct(&task_clone);
    }
}

/// Shows the changes of the project in the Git view.
pub fn find_repository(root: &str) {
    let s = app();
    // The kernel is a checkout below the project folder.
    let kernel = s.current_project.as_ref().is_some_and(|p| p.kernel);
    let sources = crate::util::path::join(root, kernel_project::SOURCES);
    let found = git::find_repository_root(if kernel { &sources } else { root });
    match found {
        Some(found) => {
            s.git_state.is_repo = true;
            s.git_state.root = found;
        }
        None => s.git_state = git::GitState::empty(),
    }
    if !git::available(&s.config.git_path, root) {
        s.git_panel.show_not_installed();
        s.activity_bar.set_git_change_count(0);
    } else if s.git_state.is_repo {
        crate::trigger_git_refresh();
    } else {
        s.git_panel.show_no_repo();
        s.activity_bar.set_git_change_count(0);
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
            super::assist::restart();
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
    if let Some(task) = app().run_after_build.take().filter(|_| good) {
        execute(&task, true);
    }
    debugging::build_finished(good);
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
    if s.build_process.is_some() || !save_project_files() {
        return;
    }
    super::assist::allow_project_code();
    s.sources_wanted = !sources_present();
    if !keep_output {
        s.output.clear();
    }
    forget_problems();
    s.build_output_buffer.clear();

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

fn can_use_legacy_build_fallback(s: &AppState) -> bool {
    if s.current_project
        .as_ref()
        .is_some_and(super::subsystem::managed)
    {
        return false;
    }
    match s.current_project.as_ref().map(|proj| proj.project_type) {
        Some(project::ProjectType::Generic) => true,
        _ => false,
    }
}

// ════════════════════════════════════════════════════════════════
//  Status / symbol refresh
// ════════════════════════════════════════════════════════════════

pub fn update_status() {
    super::source_control::show_conflicts();
    let s = app();
    let editing = s.file_mgr.count() > 0;
    s.welcome.panel.set_visible(!editing);
    s.editor_view.tab_bar.set_visible(editing);
    s.tools.set_visible(s.current_project.is_none());
    s.sidebar
        .explorer_panel
        .set_visible(s.current_project.is_some());
    if !editing {
        s.welcome.set_workspace(
            s.current_project.as_ref().map(|p| p.root.as_str()),
            s.task_mgr.hint.map(anyos_std::i18n::t).or(s.current_project.as_ref().map(|p| {
                // Projects of the Linux environment have their path there.
                super::workspace::relative(&p.root, super::workspace::LINUX).unwrap_or(&p.root)
            })),
        );
    }
    if let Some(title) = s.file_mgr.active_file().and_then(|f| super::webviews::title(&f.path)) {
        s.status.set_filename(title);
        s.status.set_page(true);
        s.editor_view.set_breadcrumb(title);
    } else if let Some(f) = s.file_mgr.active_file() {
        s.status.set_page(false);
        let (line, column) = s.editor_view.get_cursor(s.file_mgr.active);
        s.status.set_cursor(line, column);
        let filename = path::basename(&f.path);
        s.status.set_filename(filename);
        let lang = language::language_for_filename(filename);
        s.status.set_language(lang.id.display_name());
        let path = s
            .current_project
            .as_ref()
            .and_then(|project| f.path.strip_prefix(project.root.as_str()))
            .unwrap_or(&f.path);
        s.editor_view.set_breadcrumb(path);
    } else {
        s.status.set_filename("AnyCode Studio");
        s.status.set_language("Plain Text");
        s.editor_view.set_breadcrumb("");
    }
    s.status.set_branch(&s.git_state.branch);
    s.status
        .set_problems(s.diagnostics.error_count(), s.diagnostics.warning_count());
    update_action_state();
}

pub fn update_action_state() {
    let s = app();
    let has_project = s.current_project.is_some();
    let has_files = s.file_mgr.count() > 0;
    let process_running = s.build_process.is_some();
    let has_build =
        has_project && (s.task_mgr.selected_build().is_some() || s.task_mgr.hint.is_some() || can_use_legacy_build_fallback(s));
    let has_run = has_project
        && (s.task_mgr.selected_run().is_some()
            || !s.extensions.debuggers.is_empty()
            || (s.task_mgr.tasks.is_empty() && can_use_legacy_build_fallback(s)));
    let has_tests = has_project
        && (super::testing::possible() || s.task_mgr
            .tasks
            .iter()
            .any(|task| task.category == tasks::TaskCategory::Test));
    let debugging = s.debug.active();
    let can_step = s.debug.stopped();

    s.fit_workspace();
    s.toolbar.btn_save.set_enabled(has_files);
    s.toolbar.btn_save_all.set_enabled(has_files);
    s.toolbar
        .btn_build
        .set_enabled(has_build && !process_running);
    s.toolbar
        .btn_run_config
        .set_enabled(has_project && !process_running);
    s.toolbar
        .run_config
        .set_enabled(has_project && !process_running);
    s.toolbar
        .debug_profile
        .set_enabled(has_project && !process_running);
    s.toolbar.btn_run.set_enabled(has_run && !process_running);
    let supported = debugging::possible();
    s.run_panel.btn_debug.set_visible(supported);
    s.run_panel.btn_target.set_visible(supported);
    let cargo = s.current_project.as_ref().is_some_and(|p| p.project_type == project::ProjectType::Cargo);
    s.run_panel.btn_configure.set_visible(cargo);
    s.toolbar.btn_debug.set_enabled(!process_running);
    for button in [
        &s.toolbar.btn_debug_continue,
        &s.toolbar.btn_step_over,
        &s.toolbar.btn_step_into,
        &s.toolbar.btn_step_out,
    ] {
        button.set_enabled(can_step);
    }
    s.toolbar.btn_stop.set_enabled(process_running || debugging);

    s.run_panel
        .btn_build
        .set_enabled(has_build && !process_running);
    s.run_panel.btn_run.set_enabled(has_run && !process_running);
    s.run_panel
        .btn_test
        .set_enabled(has_tests && !process_running);
    s.run_panel.btn_debug.set_enabled(!process_running);
    s.run_panel.btn_stop.set_enabled(process_running || debugging);
}

fn is_valid_project_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    for (idx, ch) in trimmed.chars().enumerate() {
        if ch == ' ' || ch == '-' {
            continue;
        }
        if idx == 0 && ch.is_ascii_digit() {
            return false;
        }
        if !(ch.is_ascii_alphanumeric() || ch == '_') {
            return false;
        }
    }
    true
}

fn to_crate_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_');
    if out.is_empty() {
        String::from("anycode_app")
    } else {
        String::from(out)
    }
}

fn next_storyboard_name(project_root: &str, base_name: &str) -> String {
    if !storyboard_exists(project_root, base_name) {
        return String::from(base_name);
    }
    let mut index = 2u32;
    loop {
        let candidate = format!("{}{}", base_name, index);
        if !storyboard_exists(project_root, &candidate) {
            return candidate;
        }
        index = index.saturating_add(1);
    }
}

fn storyboard_exists(project_root: &str, name: &str) -> bool {
    path::exists(&format!("{}/src/ui/{}.Storyboard", project_root, name))
}

fn is_valid_storyboard_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx == 0 && ch.is_ascii_digit() {
            return false;
        }
        if !(ch.is_ascii_alphanumeric() || ch == '_') {
            return false;
        }
    }
    true
}

fn mkdir_ok(path: &str) -> bool {
    anyos_std::fs::mkdir(path) != u32::MAX || crate::util::path::is_directory(path)
}

pub fn show_recent_projects() {
    let s = app();
    s.command_palette
        .show_recent_projects(&s.config.recent_projects);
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
    let dropdown = &s.toolbar.run_config;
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

pub fn select_run_config_from_toolbar(index: usize) {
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

pub fn rebuild_symbol_index() {
    let root = {
        let s = app();
        match s.current_project.as_ref() {
            Some(proj) => proj.root.clone(),
            None => {
                s.status.set_analysis_status("No project open");
                return;
            }
        }
    };

    let count = {
        let s = app();
        s.status.set_analysis_status("Indexing workspace...");
        s.symbol_index.rebuild(&root);
        s.symbol_index.count()
    };

    let s = app();
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("{} symbols found", &[&count]));
}

pub fn open_workspace(folder: &str, should_restore_session: bool) {
    if !project::valid_entry(folder) {
        app()
            .status
            .set_analysis_status("This project is no longer available.");
        return;
    }
    let folder = String::from(folder);
    crate::ui::unsaved_dialog::before(None, move || {
        open_confirmed(&folder, should_restore_session)
    });
}

fn open_confirmed(folder: &str, should_restore_session: bool) {
    let s = app();
    reset_workspace_views();
    let proj = project::Project::open(folder);
    let solution = crate::logic::solution::SolutionMetadata::load(&proj);
    if !path::exists(&solution.path) {
        let _ = solution.save();
    }
    let project_context = proj.display_context();
    let workspace_root = proj.root.clone();
    let entry = proj.entry_path.clone();

    s.task_mgr.detect_from_project(&proj, &s.config);
    s.run_panel.update(&s.task_mgr);
    s.sidebar.populate_project(&proj, &s.task_mgr);
    s.status.set_project_type(&project_context);
    libanyui_client::Window::from_id(s.window)
        .set_title(&anyos_std::i18n::tf("{}  —  AnyCode Studio", &[&(proj.name)]));

    s.status.set_branch("");
    s.output.set_expanded(false);
    s.terminals.set_folder(&workspace_root);

    s.solution = Some(solution);
    s.current_project = Some(proj);
    debugging::restore();
    repair_node_generated_files_on_open();
    refresh_run_config_selector();
    s.git_state = git::GitState::empty();
    find_repository(&workspace_root);
    check_crate_updates_on_open();
    s.symbol_index.rebuild(&workspace_root);
    let indexed_symbols = s.symbol_index.count();
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("{} symbols found", &[&indexed_symbols]));
    s.config.last_project = entry.clone();
    s.config.push_recent_project(&entry);
    s.config.save_workspace();
    update_status();
    auto_restore_node_packages_on_open();

    if should_restore_session {
        restore_session();
    }

    let s = app();
    if s.file_mgr.count() == 0 {
        s.welcome.show();
    }
}

pub fn restore_session() {
    let s = app();
    let project_root = match s.current_project.as_ref() {
        Some(proj) => proj.root.clone(),
        None => return,
    };
    if s.config.session_project != project_root {
        return;
    }

    // Restoring N tabs must not overwrite the saved workspace N times
    // with an incomplete file list or start N external analysis processes.
    s.restoring_session = true;
    let files = s.config.session_files.clone();
    let active_file = s.config.session_active_file.clone();
    for file in files {
        if path::exists(&file) {
            open_file(&file);
        }
    }

    if !active_file.is_empty() {
        let s = app();
        if let Some(idx) = s.file_mgr.find_open(&active_file) {
            s.file_mgr.set_active(idx);
            s.editor_view.set_active(idx);
            s.editor_view
                .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
        }
    }
    s.restoring_session = false;
    if s.file_mgr.count() > 0 {
        schedule_live_check(s.file_mgr.active);
    }
    update_status();
}

pub fn persist_session() {
    let s = app();
    if s.restoring_session {
        return;
    }
    s.config.session_project = s
        .current_project
        .as_ref()
        .map(|proj| proj.root.clone())
        .unwrap_or_else(String::new);
    s.config.session_files.clear();
    for file in &s.file_mgr.files {
        if !file.is_untitled && path::exists(&file.path) {
            s.config.session_files.push(file.path.clone());
        }
    }
    s.config.session_active_file = s
        .file_mgr
        .active_file()
        .filter(|f| !f.is_untitled)
        .map(|f| f.path.clone())
        .unwrap_or_else(String::new);
    s.config.save_workspace();
}

fn ensure_split_visible() {
    let s = app();
    if !s.split_visible {
        s.split_visible = true;
        s.editor_groups_split.set_split_ratio(58);
        s.side_editor_view.panel.set_visible(true);
    }
}

fn reset_workspace_views() {
    assist::stop();
    let s = app();
    if let Some(ref mut proc) = s.live_check_process {
        proc.kill();
    }
    s.live_check_process = None;
    s.live_check.reset();
    s.diagnostics.remove_source(live_analysis::LIVE_SOURCE);
    s.diagnostics
        .remove_source(live_analysis::LIVE_CHECK_SOURCE);
    s.status.set_analysis_status("");
    crate::stop_live_check_timer();

    super::webviews::ended();
    while s.file_mgr.count() > 0 {
        s.editor_view.remove_editor(s.file_mgr.count() - 1);
        s.file_mgr.remove(s.file_mgr.count() - 1);
    }
    s.editor_view.update_tab_labels("", 0);
    s.editor_view.set_breadcrumb("");

    while s.side_file_mgr.count() > 0 {
        s.side_editor_view
            .remove_editor(s.side_file_mgr.count() - 1);
        s.side_file_mgr.remove(s.side_file_mgr.count() - 1);
    }
    s.side_editor_view.update_tab_labels("", 0);
    s.side_editor_view
        .set_breadcrumb("Open a file to the side for reference");
    s.symbol_index.clear();
    s.solution = None;
    s.active_task_category = None;
    debugging::cancel();
    super::profiling::forget();
    super::testing::forget();
}

pub fn refresh_symbols() {
    let s = app();
    if let Some(f) = s.file_mgr.active_file() {
        let filename = path::basename(&f.path);
        let lang = language::language_for_filename(filename);

        let mut buf = vec![0u8; 128 * 1024];
        let len = s.editor_view.get_editor_text(s.file_mgr.active, &mut buf);
        if len > 0 {
            if let Ok(text) = core::str::from_utf8(&buf[..len as usize]) {
                let syms = symbols::extract_symbols(text, lang.id);
                s.symbols_panel.update(&syms, filename);
            }
        }
    } else {
        s.symbols_panel.clear();
    }
}

pub fn refresh_editor_diagnostics() {
    let s = app();
    let project_root = s.current_project.as_ref().map(|p| p.root.as_str());
    // Drawn in this order. An error must not hide under a hint.
    let mut ordered: Vec<_> = s.diagnostics.diagnostics.iter().collect();
    ordered.sort_by_key(|d| core::cmp::Reverse(severity_to_editor(d.severity)));
    for (idx, file) in s.file_mgr.files.iter().enumerate() {
        let editor = match s.editor_view.editor_widget(idx) {
            Some(editor) => editor,
            None => continue,
        };
        editor.clear_diagnostics();
        for diag in &ordered {
            if !diag.has_location()
                || !diagnostic_matches_file(&diag.file_path, &file.path, project_root)
            {
                continue;
            }
            editor.add_diagnostic(
                diag.line.saturating_sub(1),
                diag.column.saturating_sub(1),
                diag.end_line.saturating_sub(1),
                diag.end_column.saturating_sub(1),
                severity_to_editor(diag.severity),
            );
        }
    }
}

fn diagnostic_matches_file(diag_path: &str, file_path: &str, project_root: Option<&str>) -> bool {
    if diag_path == file_path {
        return true;
    }
    if let Some(root) = project_root {
        if path::join(root, diag_path) == file_path {
            return true;
        }
    }
    false
}

fn severity_to_editor(severity: diagnostics::Severity) -> u32 {
    match severity {
        diagnostics::Severity::Error => 0,
        diagnostics::Severity::Warning => 1,
        diagnostics::Severity::Info => 2,
        diagnostics::Severity::Hint => 3,
    }
}

// ════════════════════════════════════════════════════════════════
//  Sidebar view switching
// ════════════════════════════════════════════════════════════════

pub fn switch_sidebar_view(index: u32) {
    let s = app();
    let before = s.sidebar_view;
    s.sidebar_view = index;
    if index == 1 {
        crate::trigger_git_refresh();
    }
    for (i, &panel_id) in s.panel_ids.iter().enumerate() {
        libanyui_client::Control::from_id(panel_id).set_visible(i as u32 == index);
    }
    s.activity_bar.set_active(index);
    if index == 6 {
        super::extensions::show();
    }
    if index == super::testing::VIEW {
        super::testing::look();
    }
    if (before == 7) != (index == 7) {
        s.views_panel.look(index == 7);
    }
}
