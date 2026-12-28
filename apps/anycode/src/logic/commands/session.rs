//! Opening a project, its index, and what is open the next time.
use alloc::string::String;
use alloc::vec;
use anyos_std::i18n::{t, tf};

use crate::app;
use crate::logic::{assist, debugging, git, kernel_project, language, live_analysis, project, symbols};
use crate::util::path;
use super::{
    auto_restore_node_packages_on_open, open_file, refresh_inspector_for_file,
    refresh_run_config_selector, repair_node_generated_files_on_open, schedule_live_check,
    update_status,
};

/// Begins next to the open project or where new projects are.
pub(super) fn choose_project(file: bool) -> Option<String> {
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
        crate::logic::rescue::clear();
        app().config.save_layout();
        libanyui_client::quit();
    });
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
            git::ignore_own_file(&found);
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

pub fn show_recent_projects() {
    let s = app();
    s.command_palette
        .show_recent_projects(&s.config.recent_projects);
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

    app().status.set_analysis_status(t("Indexing workspace..."));
    index_symbols(&root);
}

/// Looks for names in the project, a little at a time.
pub fn index_symbols(root: &str) {
    static mut TIMER: u32 = 0;
    let stop = || unsafe {
        if TIMER != 0 {
            crate::anyui::kill_timer(TIMER);
            TIMER = 0;
        }
    };
    stop();
    app().symbol_index.begin(root);
    let timer = crate::anyui::set_timer(15, move || {
        let index = &mut app().symbol_index;
        if !index.go_on(8) {
            stop();
            let count = index.count();
            if count > 0 {
                app().status.set_analysis_status(&tf("{} symbols found", &[&count]));
            }
        }
    });
    unsafe { TIMER = timer };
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
    crate::logic::rescue::clear();
    crate::logic::text_view::forget();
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
        .set_title(&anyos_std::i18n::tf("{}  —  anyOS Studio", &[&(proj.name)]));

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
    index_symbols(&workspace_root);
    s.config.last_project = entry.clone();
    s.config.push_recent_project(&entry);
    s.config.save_workspace();
    update_status();
    auto_restore_node_packages_on_open();

    if should_restore_session {
        restore_session();
    }
    crate::logic::rescue::restore();

    let s = app();
    if s.file_mgr.count() == 0 {
        s.welcome.show();
    }
    crate::logic::assist::attend_project();
    crate::logic::testing::changed();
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

    let s = app();
    for index in 0..s.file_mgr.count() {
        if s.config.session_pinned.contains(&s.file_mgr.files[index].path) {
            crate::logic::tabs::toggle_pin(index);
        }
    }

    if !active_file.is_empty() {
        let s = app();
        if let Some(idx) = s.file_mgr.find_open(&active_file) {
            s.file_mgr.set_active(idx);
            s.editor_view.set_active(idx);
            s.editor_view
                .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
            refresh_inspector_for_file(&active_file);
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
    s.config.session_pinned.clear();
    for file in &s.file_mgr.files {
        if !file.is_untitled && path::exists(&file.path) {
            s.config.session_files.push(file.path.clone());
            if file.pinned {
                s.config.session_pinned.push(file.path.clone());
            }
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

pub(super) fn ensure_split_visible() {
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

    crate::logic::webviews::ended();
    s.places = crate::logic::places::Places::new();
    s.editor_view.set_ways(false, false);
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
    s.side_editor_view.set_breadcrumb("");
    s.side_active = false;
    s.symbol_index.clear();
    s.solution = None;
    s.active_task_category = None;
    debugging::cancel();
    crate::logic::profiling::forget();
    crate::logic::testing::forget();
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
