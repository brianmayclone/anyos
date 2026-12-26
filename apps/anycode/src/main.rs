//! anyOS Studio — Professional IDE for anyOS
//!
//! Architecture:
//!   logic/    — Business logic (no UI imports)
//!   ui/       — UI layer (libanyui_client widgets)
//!   util/     — Shared utilities (path, syntax mapping)
//!
//! Key files:
//!   logic/commands.rs  — All IDE commands (build, run, open, save, etc.)
//!   ui/events.rs       — Event wiring (connects UI → commands)
//!   ui/toolchain.rs    — Local development tool availability

#![no_std]
#![no_main]

mod app_state;
mod logic;
mod ui;
mod util;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyui::Widget;
use libanyui_client as anyui;

use crate::logic::{
    ai, build, config, diagnostic_pipeline, diagnostics,
    file_manager, git, project, solution, symbol_index, tasks,
};
use crate::ui::{
    activity_bar, ai_panel, command_palette, editor_view, events, extensions_panel, git_panel,
    inspector_panel, output_panel, problems_panel, run_panel, search_panel, sidebar, status_bar,
    symbols_panel, title_bar, toolchain, welcome_tab,
};
use crate::util::path;
pub use app_state::AppState;

anyos_std::global_app_state!(AppState);

// ════════════════════════════════════════════════════════════════
//  Entry point
// ════════════════════════════════════════════════════════════════

anyos_std::entry!(main);

fn main() {
    if !anyui::init() {
        anyos_std::println!("Failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();

    // ── Configuration ──
    let config = config::Config::load();

    // ── Detect project from command-line args ──
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf);
    let args = match args.trim_matches('"') {
        "" => String::new(),
        given => {
            let mut folder = [0u8; 256];
            let length = anyos_std::fs::getcwd(&mut folder) as usize;
            let folder = folder.get(..length).and_then(|f| core::str::from_utf8(f).ok()).unwrap_or("/");
            path::normalize(given, folder.trim_end_matches('\0'))
        }
    };
    let args = args.as_str();
    let open_file = (path::exists(args) && !project::valid_entry(args)).then(|| String::from(args));
    let open_folder = if !args.is_empty() {
        if project::valid_entry(args) { Some(String::from(args)) } else { project::around(args) }
    } else if config.reopen_last_project
        && !config.last_project.is_empty()
        && project::valid_entry(&config.last_project)
    {
        Some(config.last_project.clone())
    } else {
        None
    };

    // ── Build UI, init state, wire events, run ──
    build_and_run(config, open_folder, open_file);
}

/// Build the full UI, initialize state, wire events, and run.
fn build_and_run(
    config: config::Config,
    open_folder: Option<String>,
    open_file: Option<String>,
) {
    let t = anyos_std::i18n::t;
    let tc = anyui::theme::colors();

    // ── Window ──
    let (sw, sh) = anyui::screen_size();
    let win = anyui::Window::new(
        t("anyOS Studio"),
        -1,
        -1,
        sw.saturating_sub(48).clamp(580, 1320),
        sh.saturating_sub(166).clamp(396, 860),
    );
    win.set_min_size(580, 396);

    // ── Status bar (DOCK_BOTTOM) ──
    let status = status_bar::StatusBar::new();
    status.panel.set_dock(anyui::DOCK_BOTTOM);
    win.add(&status.panel);

    // ── Activity bar (DOCK_LEFT) ──
    let activity_bar = activity_bar::ActivityBar::new(&config);
    win.add(&activity_bar.panel);

    // ── Main split: sidebar | editor ──
    let main_split = anyui::SplitView::new();
    main_split.set_dock(anyui::DOCK_FILL);
    main_split.set_split_ratio(config.sidebar_width.clamp(18, 40));
    main_split.set_min_split(15);
    main_split.set_max_split(40);
    win.add(&main_split);

    // ── Sidebar container ──
    let sidebar_container = anyui::View::new();
    sidebar_container.set_color(tc.sidebar_bg);

    let mut sidebar = sidebar::Sidebar::new();
    let tools = toolchain::build();
    sidebar.explorer_panel.set_visible(open_folder.is_some());
    tools.set_visible(open_folder.is_none());
    sidebar.panel.add(&tools);
    sidebar_container.add(&sidebar.panel);

    let git_panel = git_panel::GitPanel::new();
    sidebar_container.add(&git_panel.panel);

    let search_panel = search_panel::SearchPanel::new();
    sidebar_container.add(&search_panel.panel);

    let run_panel = run_panel::RunPanel::new();
    sidebar_container.add(&run_panel.panel);

    let symbols_panel = symbols_panel::SymbolsPanel::new();
    sidebar_container.add(&symbols_panel.panel);

    let ai_panel = ai_panel::AiPanel::new();
    sidebar_container.add(&ai_panel.panel);

    let extensions_panel = extensions_panel::ExtensionsPanel::new();
    sidebar_container.add(&extensions_panel.panel);

    let views_panel = ui::views_panel::ViewsPanel::new();
    sidebar_container.add(&views_panel.panel);

    let testing_panel = ui::testing_panel::TestingPanel::new();
    sidebar_container.add(&testing_panel.panel);

    let relations_panel = ui::relations_panel::RelationsPanel::new();
    sidebar_container.add(&relations_panel.panel);

    let panel_ids = [
        sidebar.panel.id(),
        git_panel.panel.id(),
        search_panel.panel.id(),
        run_panel.panel.id(),
        symbols_panel.panel.id(),
        ai_panel.panel.id(),
        extensions_panel.panel.id(),
        views_panel.panel.id(),
        testing_panel.panel.id(),
        relations_panel.panel.id(),
    ];

    // Show only explorer
    sidebar.panel.set_visible(true);
    git_panel.panel.set_visible(false);
    search_panel.panel.set_visible(false);
    run_panel.panel.set_visible(false);
    testing_panel.panel.set_visible(false);
    relations_panel.panel.set_visible(false);
    symbols_panel.panel.set_visible(false);
    ai_panel.panel.set_visible(false);
    extensions_panel.panel.set_visible(false);
    views_panel.panel.set_visible(false);

    main_split.add(&sidebar_container);

    // ── Workbench split: editor/output | inspector ──
    let workbench_split = anyui::SplitView::new();
    workbench_split.set_split_ratio(100 - config.inspector_width.clamp(16, 45));
    workbench_split.set_min_split(55);
    workbench_split.set_max_split(95);
    main_split.add(&workbench_split);

    // ── Editor + Output split ──
    let editor_split = anyui::SplitView::new();
    editor_split.set_orientation(anyui::ORIENTATION_VERTICAL);
    editor_split.set_split_ratio(100 - config.output_height.clamp(15, 50));
    editor_split.set_min_split(50);
    editor_split.set_max_split(95);
    workbench_split.add(&editor_split);

    let editor_groups_split = anyui::SplitView::new();
    editor_groups_split.set_dock(anyui::DOCK_FILL);
    editor_groups_split.set_split_ratio(100);
    editor_groups_split.set_min_split(35);
    editor_groups_split.set_max_split(100);
    editor_split.add(&editor_groups_split);

    let editor_view = editor_view::EditorView::new(&config);
    editor_groups_split.add(&editor_view.panel);

    // Welcome tab (inside editor panel, shown when no files open)
    let welcome = welcome_tab::WelcomeTab::new(&config);
    editor_view.panel.add(&welcome.panel);
    welcome.panel.set_visible(open_folder.is_none());

    let mut side_editor_view = editor_view::EditorView::new(&config);
    side_editor_view.put_beside();
    side_editor_view.panel.set_visible(false);
    side_editor_view.set_breadcrumb("");
    editor_groups_split.add(&side_editor_view.panel);

    let (machine_panel, machine_view) = ui::machine_panel::MachinePanel::new();
    let (performance_panel, performance_view) = ui::performance_panel::PerformancePanel::new();
    let terminals = ui::terminals::Terminals::new(config.terminal_font_size as u16);
    let output = output_panel::OutputPanel::new(&config, editor_split, &machine_view, &performance_view, &terminals.panel);
    output.set_expanded(false);

    let problems_panel = problems_panel::ProblemsPanel::new();
    output.problems_panel_view.add(&problems_panel.panel);

    let inspector_panel = inspector_panel::InspectorPanel::new();
    inspector_panel.panel.set_visible(config.inspector_visible);
    workbench_split.add(&inspector_panel.panel);

    // ── Project setup ──
    let current_project = open_folder.as_deref().map(|folder| {
        let project = if folder == config.last_project {
            project::Project::resume(folder, &config.session_project)
        } else {
            project::Project::open(folder)
        };
        project
    });
    let solution = current_project.as_ref().map(|project| {
        let metadata = solution::SolutionMetadata::load(project);
        if !path::exists(&metadata.path) {
            let _ = metadata.save();
        }
        metadata
    });

    let mut git_state = git::GitState::empty();
    if let Some(ref proj) = current_project {
        if let Some(root) = git::find_repository_root(&proj.root) {
            git_state.is_repo = true;
            git_state.root = root;
        }
    }

    let build_rules = build::BuildRules::load(&config::bundle_path("build.conf"));

    let mut task_mgr = tasks::TaskManager::new();
    if let Some(ref proj) = current_project {
        task_mgr.detect_from_project(proj, &config);
    }

    // ── Init global state ──
    unsafe {
        APP = Some(AppState {
            file_mgr: file_manager::FileManager::new(),
            config,
            current_project,
            solution,
            task_mgr,
            testing: Default::default(),
            diagnostics: diagnostics::DiagnosticSet::new(),
            symbol_index: symbol_index::SymbolIndex::new(),
            assist: logic::assist::Assist::new(),
            places: logic::places::Places::new(),
            active_completions: alloc::vec::Vec::new(),
            active_completion_prefix: String::new(),
            debug: Default::default(),
            bookmarks: Vec::new(),
            machine_panel,
            performance_panel,
            terminals,
            profiling: None,
            crash_report: None,
            extensions: Default::default(),
            webviews: Default::default(),
            ai_client: ai::AiClient::new(),
            build_process: None,
            run_after_build: None,
            after_packages: None,
            installs_packages: false,
            web: Default::default(),
            install_after_build: None,
            next_step: None,
            sources_wanted: false,
            active_task_category: None,
            build_rules,
            build_timer_id: 0,
            build_output_buffer: String::new(),
            live_check_process: None,
            live_check: diagnostic_pipeline::LiveCheckState::new(),
            git_state,
            git_process: None,
            git_pending_op: None,
            git_running_in: String::new(),
            git_timer_id: 0,
            git_idle: 0,
            git_next: None,
            git_sign_ins: Default::default(),
            git_wanted: None,
            git_pulled: false,
            git_switch: String::new(),
            git_argument: String::new(),
            git_join: String::new(),
            line_history: Default::default(),
            line_changes: Default::default(),
            stage_lines: Default::default(),
            rescue: Default::default(),
            text_view: Default::default(),
            parameters: Default::default(),
            peek: Default::default(),
            git_comparison: None,
            sidebar_view: 0,
            editor_view,
            side_editor_view,
            welcome,
            sidebar,
            git_panel,
            search_panel,
            finder: Default::default(),
            run_panel,
            testing_panel,
            symbols_panel,
            relations: logic::relations::Relations::new(),
            relations_panel,
            ai_panel,
            extensions_panel,
            views_panel,
            output,
            problems_panel,
            inspector_panel,
            status,
            activity_bar,
            command_palette: command_palette::CommandPalette::new(&win),
            editor_groups_split,
            side_file_mgr: file_manager::FileManager::new(),
            split_visible: false,
            side_active: false,
            panel_ids,
            restoring_session: false,
            title_bar: title_bar::TitleBar::default(),
            window: win.id(),
            workbench_split,
            sidebar_split: main_split,
            tools,
            form_editor: Default::default(),
            text_files: Default::default(),
            window_editor: Default::default(),
            selected_storyboard_file: String::new(),
            selected_storyboard_segue: String::new(),
        });
    }

    if let Some(ref proj) = app().current_project {
        win.set_title(&anyos_std::i18n::tf("{}  —  anyOS Studio", &[&(proj.name)]));
        if app().config.last_project != proj.entry_path
            || app().config.recent_projects.first() != Some(&proj.entry_path)
        {
            app().config.push_recent_project(&proj.entry_path);
            app().config.last_project = proj.entry_path.clone();
            app().config.save_workspace();
        }
        app().status.set_project_type(&proj.display_context());
    } else {
        app().status.set_project_type("");
    }

    // ── Menu bar ──
    ui::shortcuts_window::apply(win.id());
    let menu = ui::menu::set(win.id());

    // ── Wire all events ──
    events::wire_keyboard(&win);
    events::wire_find_bar();
    events::wire_menu(&menu);
    app().title_bar.wire(&win);
    events::wire_run_target();
    win.on_resize(|_| {
        let s = app();
        s.fit_workspace();
        match s.sidebar_view {
            6 => s.extensions_panel.fit(),
            7 => s.views_panel.fit(),
            _ => {}
        }
    });
    // Another program may have changed open files in the meantime.
    win.on_focus(|_| logic::source_control::reload_changed_files());
    win.on_theme_changed(|_| logic::extensions::appearance_changed());
    win.on_close_request(|_| logic::commands::quit());
    app()
        .sidebar_split
        .on_split_changed(|e| {
            let s = app();
            s.config.sidebar_width = e.value.clamp(18, 40);
            match s.sidebar_view {
                6 => s.extensions_panel.fit(),
                7 => s.views_panel.fit(),
                _ => {}
            }
        });
    app().workbench_split.on_split_changed(|e| {
        if e.value < 100 {
            app().config.inspector_width = 100 - e.value;
        }
    });
    events::wire_activity_bar();
    events::wire_sidebar();
    events::wire_search_panel();
    events::wire_run_panel();
    app().testing_panel.wire();
    app().relations_panel.wire();
    events::wire_symbols_panel();
    events::wire_extensions_panel();
    app().views_panel.wire();
    events::wire_problems_panel();
    events::wire_git_panel();
    events::wire_ai_panel();
    events::wire_inspector();
    events::wire_editor();
    events::wire_command_palette();
    events::wire_timers();

    // ── Initial panel states ──
    {
        let s = app();

        match s.current_project.as_ref().map(|p| p.root.clone()) {
            Some(root) => logic::commands::find_repository(&root),
            None => s.git_panel.show_no_repo(),
        }

        if s.current_project.is_some() {
            s.run_panel.update(&s.task_mgr);
            logic::commands::repair_node_generated_files_on_open();
            logic::commands::refresh_run_config_selector();
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
            logic::commands::auto_restore_node_packages_on_open();
        } else {
            s.run_panel.show_no_project();
            logic::commands::refresh_run_config_selector();
        }

        if let Some(ref proj) = s.current_project {
            s.status.set_project_type(&proj.display_context());
            s.terminals.set_folder(&proj.root);
            logic::commands::index_symbols(&proj.root);
        } else {
            // Native file dialogs start at the process working directory.
            anyos_std::fs::chdir("/Users/Shared");
        }

        logic::debugging::restore();
        if s.current_project.is_some() && s.config.reopen_last_project {
            logic::commands::restore_session();
        }
        logic::rescue::restore();

        if let Some(file) = &open_file {
            logic::commands::open_file(file);
        }
        if s.file_mgr.count() == 0 {
            s.welcome.show();
        }
        logic::assist::attend_project();
    }
    logic::commands::update_status();

    // ── Run ──
    anyui::run();
}

// ════════════════════════════════════════════════════════════════
//  Build timer (called from commands.rs)
// ════════════════════════════════════════════════════════════════

pub fn start_build_timer() {
    let s = app();
    // The result of the last one is out of date.
    match app().active_task_category {
        Some(tasks::TaskCategory::Build) => app().status.set_analysis_status(anyos_std::i18n::t("Building")),
        Some(tasks::TaskCategory::Run) => app().status.set_analysis_status(anyos_std::i18n::t("The program runs")),
        _ => {}
    }
    if s.build_timer_id == 0 {
        s.build_timer_id = anyui::set_timer(100, poll_build_output);
    }
}

pub fn stop_build_timer() {
    let s = app();
    if s.build_timer_id != 0 {
        anyui::kill_timer(s.build_timer_id);
        s.build_timer_id = 0;
    }
}

fn poll_build_output() {
    let s = app();
    if let Some(ref mut proc) = s.build_process {
        let mut buf = [0u8; 16384];
        let mut used = 0;
        while used < buf.len() {
            let Some(n) = proc.poll_output(&mut buf[used..]) else {
                break;
            };
            used += n;
        }
        if used > 0 {
            let visible = proc.output_filter.filter(&mut buf[..used]);
            let mut text = String::from_utf8_lossy(&buf[..visible]).into_owned();
            if let Some(session) = &mut s.debug.session {
                session.filter(&mut text);
            }
            // The exit code follows below, without the name of the launcher.
            if text.contains("lxe run: ") {
                text = text
                    .split_inclusive('\n')
                    .filter(|l| !(l.starts_with("[ERROR]") && l.contains("lxe run: ") && l.contains(" exited with status ")))
                    .collect();
            }
            logic::commands::program_wrote(&text);
            s.build_output_buffer.push_str(&text);
            if proc.windows {
                text = proc.launcher.filter(&text);
            }
            s.output.append(&text);
            logic::testing::output(&text);
        }
        // Checking completion closes the pipe. A full buffer can mean more
        // output remains, so resume at the next tick before reaping the job.
        if used == buf.len() {
            return;
        }
        if let Some(exit_code) = proc.check_finished() {
            let exit_code = if proc.windows && exit_code == 0 {
                logic::workspace::windows_status(&s.build_output_buffer).unwrap_or_else(|| {
                    s.output
                        .append_line("[WXE] Missing Windows process status.");
                    1
                })
            } else {
                exit_code
            };
            let msg = anyos_std::i18n::tf("The program ended with code {}", &[&exit_code]);
            s.output.append(&format!("\n[{}]\n", msg));

            // Parse diagnostics
            let driver_test = s.active_task_category == Some(tasks::TaskCategory::Test)
                && s.current_project.as_ref().is_some_and(|p| p.driver.is_some());
            if driver_test || s.active_task_category == Some(tasks::TaskCategory::Run) {
                s.diagnostics.parse_run(&s.build_output_buffer);
            } else {
                s.diagnostics.parse_output(&s.build_output_buffer);
            }
            let tested = s.testing.has_results();
            if tested {
                // The test view tells more than "1 target failed".
                s.diagnostics.diagnostics.retain(|d| d.has_location());
            }
            if let Some(project) = s.current_project.as_ref() {
                s.diagnostics.resolve_paths(&project.root, path::exists);
            }
            s.problems_panel.update(&s.diagnostics);
            logic::commands::refresh_editor_diagnostics();

            if exit_code != 0 && !tested && s.diagnostics.error_count() > 0 {
                s.output.show_problems();
            }

            if s.active_task_category == Some(tasks::TaskCategory::Run) && !s.debug.active() {
                s.status.set_analysis_status(&anyos_std::i18n::tf("The program ended with code {}", &[&exit_code]));
            }
            if s.active_task_category == Some(tasks::TaskCategory::Build) {
                s.status.set_analysis_status(anyos_std::i18n::t(if exit_code == 0 { "Build succeeded" } else { "Build failed" }));
            }
            logic::debugging::exited(exit_code);
            logic::profiling::ended();
            if driver_test || s.active_task_category == Some(tasks::TaskCategory::Run) {
                logic::crash_report::ended(&s.build_output_buffer);
            }

            s.build_process = None;
            // The build may have made programs to run.
            let programs_built = exit_code == 0
                && s.active_task_category == Some(tasks::TaskCategory::Build)
                && s.current_project
                    .as_ref()
                    .is_some_and(|p| p.project_type != project::ProjectType::Cargo && logic::subsystem::managed(p));
            s.active_task_category = None;
            stop_build_timer();
            if programs_built {
                logic::commands::refresh_project_metadata();
            }
            logic::commands::update_status();
            if !logic::testing::step_ended(exit_code) {
                logic::commands::build_finished(exit_code == 0);
            }
        }
    } else {
        stop_build_timer();
    }
}

// ════════════════════════════════════════════════════════════════
//  Live analysis timer
// ════════════════════════════════════════════════════════════════

pub fn start_live_check_timer() {
    let s = app();
    if s.live_check.timer_id == 0 {
        s.live_check.timer_id = anyui::set_timer(250, poll_live_check);
    }
}

pub fn stop_live_check_timer() {
    let s = app();
    if s.live_check.timer_id != 0 {
        anyui::kill_timer(s.live_check.timer_id);
        s.live_check.timer_id = 0;
    }
}

fn poll_live_check() {
    logic::commands::poll_live_check();
}

// ════════════════════════════════════════════════════════════════
//  Git timer (called from events.rs)
// ════════════════════════════════════════════════════════════════

/// The timer has to notice quickly when a command has ended.
const GIT_TICK: u32 = 200;
/// Ticks between looking for changes made elsewhere, with and without the view.
const GIT_SHOWN: u32 = 25;
const GIT_HIDDEN: u32 = 150;

/// Starts a Git command in the repository of the project.
pub fn run_git(op: git::GitOp, args: &str) -> bool {
    let s = app();
    if s.git_process.is_some() || !s.git_state.is_repo {
        return false;
    }
    start_git(op, git::GitProcess::run(&s.config.git_path, &s.git_state.root, args))
}

pub fn start_git(op: git::GitOp, process: Option<git::GitProcess>) -> bool {
    let s = app();
    s.git_process = process;
    s.git_running_in = s.git_state.root.clone();
    s.git_pending_op = Some(op);
    if s.git_timer_id == 0 {
        s.git_timer_id = anyui::set_timer(GIT_TICK, poll_git);
    }
    s.git_process.is_some()
}

/// Runs a request of the user now, or after the command that is running. Only
/// the latest one waits.
pub fn when_git_is_free(request: fn()) {
    let s = app();
    if s.git_process.is_some() {
        s.git_next = Some(request);
    } else {
        request();
    }
}

pub fn trigger_git_refresh() {
    app().git_idle = 0;
    run_git(git::GitOp::Branch, "branch --show-current");
}

fn poll_git() {
    let s = app();
    let Some(process) = &mut s.git_process else {
        s.git_idle += 1;
        let pause = if s.sidebar_view == 1 { GIT_SHOWN } else { GIT_HIDDEN };
        if s.git_idle >= pause {
            trigger_git_refresh();
        }
        return;
    };
    process.poll();
    let Some(code) = process.check_finished() else { return };
    let data = core::mem::take(&mut process.output);
    s.git_process = None;
    if s.git_running_in != s.git_state.root {
        s.git_pending_op = None;
        s.git_comparison = None;
        trigger_git_refresh();
    } else if s.git_pending_op == Some(git::GitOp::Contents) {
        s.git_pending_op = None;
        logic::source_control::version_arrived(&data, code == 0);
    } else {
        finish_git(code, String::from_utf8_lossy(&data).into_owned());
    }
    // A refresh is a chain of commands, which has started the next one.
    let s = app();
    if s.git_process.is_none() {
        if let Some(request) = s.git_next.take() {
            request();
        }
    }
}

fn finish_git(code: u32, output: String) {
    let s = app();
    let op = s.git_pending_op.take().unwrap_or(git::GitOp::Status);
    let mut failed = code != 0;
    if logic::git_sign_in::ended(op, &output, failed) {
        return;
    }
    if op == git::GitOp::RemoveWorktree {
        failed = !logic::worktrees::removed(failed);
    }
    match op {
        git::GitOp::Branch => {
            s.git_state.branch = if failed || output.starts_with("fatal:") { String::new() } else { git::parse_branch(&output) };
            s.status.set_branch(&s.git_state.branch);
            run_git(git::GitOp::Status, git::status_command(&s.git_state.root));
        }
        git::GitOp::Status => {
            s.git_state.error = if failed { String::from(output.trim()) } else { String::new() };
            let files = if failed { Vec::new() } else { git::parse_status(&output) };
            if files != s.git_state.changed_files {
                s.git_state.changed_files = files;
                logic::line_history::forget();
                logic::line_changes::forget();
            }
            s.git_state.waiting = git::waiting(&s.git_state.root);
            s.activity_bar.set_git_change_count(s.git_state.changed_files.len());
            logic::source_control::reload_changed_files();
            logic::source_control::show_conflicts();
            if core::mem::take(&mut s.git_pulled) {
                logic::source_control::open_conflict();
            }
            if failed || !run_git(git::GitOp::Timeline, "log --graph --decorate --oneline -n 32") {
                s.git_panel.update(&s.git_state);
            }
        }
        git::GitOp::Timeline => {
            // There is no history before the first commit.
            if !failed {
                let timeline = git::parse_timeline(&output);
                if timeline != s.git_state.timeline {
                    s.git_state.timeline = timeline;
                    logic::line_history::forget();
                logic::line_changes::forget();
                }
            }
            s.git_panel.update(&s.git_state);
        }
        git::GitOp::Contents => {}
        git::GitOp::Worktrees => logic::worktrees::listed(&output, failed),
        git::GitOp::WorktreesToRemove => logic::worktrees::listed_to_remove(&output, failed),
        git::GitOp::WorktreeBranches => logic::worktrees::choose_branch(&output, failed),
        git::GitOp::AddWorktree if !failed => logic::worktrees::added(),
        git::GitOp::RemoveWorktree if failed && logic::worktrees::not_removed(&output) => {}
        git::GitOp::Commits => ui::commits_window::commits_arrived(&output, failed),
        git::GitOp::Differences => ui::commits_window::differences_arrived(&output, failed),
        git::GitOp::Branches => logic::source_control::choose_branch(&output, failed),
        git::GitOp::BranchesToMerge => logic::joins::listed(&output, failed),
        git::GitOp::Join => {
            if failed && git::author_missing(&output) {
                ui::events::ask_for_author(op);
            } else {
                logic::joins::ended(&output, failed);
            }
            if let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) {
                logic::commands::find_repository(&root);
            }
            ui::commits_window::refresh();
        }
        git::GitOp::LastText => logic::line_changes::arrived(&output, failed),
        git::GitOp::StagedText => logic::stage_lines::arrived(&output, failed),
        git::GitOp::Blame => logic::line_history::arrived(&output, failed),
        git::GitOp::Show => logic::line_history::commit_arrived(&output, failed),
        git::GitOp::LastCommit => logic::source_control::change_commit(&output, failed),
        git::GitOp::Aside => logic::source_control::choose_aside(&output, failed),
        git::GitOp::Amend | git::GitOp::SetAside | git::GitOp::BringBack | git::GitOp::Init | git::GitOp::Add | git::GitOp::Files | git::GitOp::StageLines | git::GitOp::Commit | git::GitOp::Push | git::GitOp::Pull | git::GitOp::Switch | git::GitOp::AddWorktree | git::GitOp::RemoveWorktree | git::GitOp::Submodules => {
            if failed && git::author_missing(&output) {
                ui::events::ask_for_author(op);
            } else if matches!(op, git::GitOp::Pull | git::GitOp::BringBack) && failed && output.contains("CONFLICT") {
                s.git_pulled = true;
                s.status.set_analysis_status(anyos_std::i18n::t("Some files have conflicts to solve"));
            } else if op == git::GitOp::Switch && failed {
                logic::source_control::not_switched(&output);
            } else if failed || matches!(op, git::GitOp::Push | git::GitOp::Pull | git::GitOp::Submodules) {
                s.output.show_output();
                s.output.append(&git::readable(&output));
                s.output.append_line(anyos_std::i18n::t(if failed { "Git could not do this." } else { "Git is done." }));
            }
            if !failed {
                // What was said about an earlier attempt no longer holds.
                s.status.set_analysis_status("");
            }
            if op == git::GitOp::StageLines && !failed {
                logic::stage_lines::done();
            }
            if op == git::GitOp::SetAside && !failed {
                logic::source_control::was_set_aside(&output);
            }
            if op == git::GitOp::AddWorktree {
                logic::worktrees::not_added();
            }
            if op == git::GitOp::RemoveWorktree && !failed {
                s.status.set_analysis_status(anyos_std::i18n::t("Worktree removed"));
            }
            if op == git::GitOp::Commit && !failed {
                s.git_panel.commit_field.set_text("");
            }
            if let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) {
                logic::commands::find_repository(&root);
            }
        }
    }
}
