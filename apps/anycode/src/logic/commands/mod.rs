//! What the menus, buttons and shortcuts of the Studio do. Each function is one
//! action of the user, and each file holds the actions for one task.
mod assistant;
mod create;
mod edit;
mod files;
mod forms;
mod packages;
mod problems;
mod run;
mod save;
mod session;

pub use assistant::*;
pub use create::*;
pub use edit::*;
pub use files::*;
pub use forms::*;
pub use packages::*;
pub use problems::*;
pub use run::*;
pub use save::*;
pub use session::*;

use crate::app;
use crate::logic::{debugging, language, project, side_editor, tasks};
use crate::ui::notebook_view;
use crate::util::path;

pub fn about() {
    libanyui_client::MessageBox::show(
        libanyui_client::MessageBoxType::Info,
        anyos_std::i18n::t("anyOS Studio\n\nDevelop and debug apps for anyOS with the editor, visual designer, terminal and Git tools."),
        Some("OK"),
    );
}

pub fn open_settings() {
    crate::ui::settings_dialog::show();
}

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
        let filename = path::basename(&f.path);
        s.status.set_filename(filename);
        if crate::ui::database_view::of_file(&f.path).is_some() {
            s.status.set_page(true);
            s.status.set_language("SQLite");
        } else if notebook_view::of_file(&f.path).is_some() {
            s.status.set_page(true);
            s.status.set_language("Python");
        } else {
            let (line, column) = side_editor::active_text().map_or((0, 0), |e| e.cursor());
            s.status.set_cursor(line, column);
            let lang = language::language_for_filename(filename);
            s.status.set_language(lang.id.display_name());
        }
        s.editor_view.set_breadcrumb(in_project(&f.path));
        s.editor_view.offer_design(s.file_mgr.active, &f.path);
    } else {
        s.status.set_filename("");
        s.status.set_language("Plain Text");
        s.editor_view.set_breadcrumb("");
        s.form_editor.leave();
        s.inspector_panel.show_file("");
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
            || s.current_project.as_ref().is_some_and(|p| super::debugger::runs_node(p) || super::debugger::runs_python(p))
            || (s.task_mgr.tasks.is_empty() && can_use_legacy_build_fallback(s)));
    let has_tests = has_project
        && (super::testing::possible() || s.task_mgr
            .tasks
            .iter()
            .any(|task| task.category == tasks::TaskCategory::Test));
    let debugging = s.debug.active();
    let can_step = s.debug.stopped();

    let supported = debugging::possible();
    let configurable = debugging::configurable();
    let project = s.current_project.as_ref();
    let dotnet = project.is_some_and(|p| p.dotnet.is_some());
    let windows = dotnet && !project.is_some_and(super::debugger::runs_dotnet);
    let buildable = dotnet
        || project.is_some_and(|p| p.project_type != project::ProjectType::Generic)
        || !s.task_mgr.tasks.is_empty();
    // A Makefile or a script decides by itself, except for those of our templates.
    let profiles = !windows
        && project.is_some_and(|p| {
            use super::project::ProjectType::{Java, Make, NodeJS, Python};
            p.dotnet.is_some() || p.kernel || p.app.is_some() || p.driver.is_some() || !matches!(p.project_type, Java | Make | NodeJS | Python)
        });
    s.status.show_target(
        has_project && buildable && !debugging,
        configurable && !windows,
        profiles,
        !process_running,
    );
    let (notebook, computing) = notebook_view::active().map_or((false, false), |view| (true, view.busy()));
    s.title_bar.show(
        &s.main_window(),
        &crate::ui::title_bar::State {
            workspace: has_project,
            project: has_project && buildable,
            can_build: has_build && !process_running,
            can_run: (has_run || notebook) && !process_running,
            can_debug: supported,
            running: process_running || computing,
            page: (process_running || debugging) && s.web.address().is_some(),
            debugging: debugging.then_some(can_step),
        },
    );
    s.fit_workspace();
    s.run_panel.btn_debug.set_visible(supported);
    s.run_panel.btn_target.set_visible(configurable);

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
