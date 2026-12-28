//! Files and tabs: open, show beside each other, close, and follow changes in the folder.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::app;
use crate::logic::{debugging, file_manager, side_editor};
use crate::ui::notebook_view;
use crate::util::path;
use super::{
    choose_project, ensure_split_visible, is_valid_storyboard_name, note_place, open_workspace,
    persist_session, refresh_editor_diagnostics, refresh_inspector_for_file, refresh_symbols,
    save_tab, schedule_live_check, update_status,
};

pub fn new_text_file() {
    let s = app();
    // Only a name: the text is not written before the user chooses a place.
    let folder = crate::logic::temp_folder::get().or_else(anyos_std::user_dirs::home).unwrap_or_default();
    let (_idx, ref p) = s.file_mgr.add_untitled(&folder);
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
        if crate::logic::workspace::manifest(path::basename(&file)) && path::exists(&file) {
            open_workspace(&file, false);
        } else {
            app()
                .status
                .set_analysis_status("Choose a Cargo, CMake, Make, Node.js or .NET project file.");
        }
    }
}

pub fn open_file(file_path: &str) {
    if crate::logic::profiling::open_file(file_path) || debugging::open_crash(file_path) {
        return;
    }

    note_place();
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
    // A database is read piece by piece.
    let content = if crate::logic::databases::is_database(file_path) { Some(Vec::new()) } else { file_manager::read_file(file_path) };
    let Some(content) = content else {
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

pub fn show_new_notebook_dialog() {
    let Some(root) = app().current_project.as_ref().map(|project| project.root.clone()) else { return };
    let free = |name: &String| !path::exists(&format!("{}/{}.ipynb", root, name));
    let default_name = core::iter::once(String::from("notebook"))
        .chain((2..).map(|n| format!("notebook{}", n)))
        .find(free)
        .unwrap_or_default();
    crate::ui::input_dialog::show(
        crate::ui::input_dialog::Text {
            title: anyos_std::i18n::t("New Notebook"),
            label: anyos_std::i18n::t("Notebook name"),
            value: &default_name,
            accept: anyos_std::i18n::t("Create"),
        },
        |name| create_notebook_named(name),
    );
}

fn create_notebook_named(name: &str) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    let name = name.trim().trim_end_matches(".ipynb");
    if !is_valid_storyboard_name(name) {
        s.status.set_analysis_status(anyos_std::i18n::t("The name contains characters that a file name cannot have"));
        return;
    }
    let file = format!("{}/{}.ipynb", project.root, name);
    if path::exists(&file) {
        s.status.set_analysis_status(anyos_std::i18n::t("A file with this name exists already"));
        return;
    }
    if anyos_std::fs::write_bytes(&file, crate::logic::notebook::Notebook::new().write().as_bytes()).is_err() {
        s.status.set_analysis_status(anyos_std::i18n::t("The file could not be created"));
        return;
    }
    s.sidebar.populate_project(project, &s.task_mgr);
    open_file(&file);
}

pub fn show_new_database_dialog() {
    let Some(root) = app().current_project.as_ref().map(|project| project.root.clone()) else { return };
    let default_name = core::iter::once(String::from("data"))
        .chain((2..).map(|n| format!("data{}", n)))
        .find(|name| !path::exists(&format!("{}/{}.db", root, name)))
        .unwrap_or_default();
    crate::ui::input_dialog::show(
        crate::ui::input_dialog::Text {
            title: t("New Database"),
            label: t("Database name"),
            value: &default_name,
            accept: t("Create"),
        },
        |name| create_database_named(name),
    );
}

fn create_database_named(name: &str) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    let name = name.trim().trim_end_matches(".db");
    let file = format!("{}/{}.db", project.root, name);
    let problem = if !is_valid_storyboard_name(name) {
        Some("The name contains characters that a file name cannot have")
    } else if path::exists(&file) {
        Some("A file with this name exists already")
    } else if anyos_std::fs::write_bytes(&file, b"").is_err() {
        // SQLite fills an empty file with the first table.
        Some("The file could not be created")
    } else {
        None
    };
    if let Some(problem) = problem {
        s.status.set_analysis_status(t(problem));
        return;
    }
    s.sidebar.populate_project(project, &s.task_mgr);
    open_file(&file);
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
        .create_editor(file_path, content.as_deref(), &s.config);
    // It can have changes that are not saved yet.
    side_editor::follow(file_path);
    show_side_tab(idx);
    refresh_editor_diagnostics();
    debugging::refresh_marks();
    crate::logic::testing::refresh_lines();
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
    crate::logic::assist::hide_offer();
    crate::logic::peek::hide();
    s.editor_view.set_active(index);
    crate::logic::assist::attend(index);
    update_status();
    refresh_symbols();
    if let Some(path) = s.file_mgr.files.get(index).map(|file| file.path.clone()) {
        refresh_inspector_for_file(&path);
    }
}

pub fn close_tab(index: usize) {
    if app().file_mgr.files.get(index).is_some_and(|f| f.modified) {
        // The user sees what the question is about.
        activate_tab(index);
    }
    crate::ui::unsaved_dialog::before(Some(index), move || close_confirmed(index));
}

/// Closes the tab in front and opens its file again, with another view.
pub(in crate::logic) fn reopen_active() {
    let index = app().file_mgr.active;
    let Some(path) = app().file_mgr.active_file().map(|file| file.path.clone()) else { return };
    if app().file_mgr.files[index].modified {
        save_tab(index);
    }
    let pinned = app().file_mgr.files[index].pinned;
    close_confirmed(index);
    open_file(&path);
    if let Some(index) = app().file_mgr.find_open(&path).filter(|_| pinned) {
        crate::logic::tabs::toggle_pin(index);
    }
}

pub(in crate::logic) fn close_confirmed(index: usize) {
    let s = app();
    if index >= s.file_mgr.count() {
        return;
    }
    let path = s.file_mgr.files[index].path.clone();
    crate::logic::text_view::closing(index);
    s.editor_view.remove_editor(index);
    let new_active = s.file_mgr.remove(index);
    crate::logic::webviews::tab_closed(&path);
    // Without it only the saved text is left.
    side_editor::follow(&path);
    if s.file_mgr.count() > 0 {
        s.editor_view.set_active(new_active);
        s.editor_view
            .update_tab_labels(&s.file_mgr.tab_labels(), new_active);
        if let Some(path) = s.file_mgr.files.get(new_active).map(|file| file.path.clone()) {
            refresh_inspector_for_file(&path);
        }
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

/// The path within the project, or the whole one of other files.
pub(super) fn in_project(path: &str) -> &str {
    let project = app().current_project.as_ref();
    project.and_then(|project| path.strip_prefix(project.root.as_str())).unwrap_or(path)
}

pub fn activate_side_tab(index: usize) {
    let s = app();
    let Some(file) = s.side_file_mgr.files.get(index) else { return };
    let name = crate::logic::webviews::title(&file.path).unwrap_or_else(|| in_project(&file.path));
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
        s.sidebar.renew(proj, &s.task_mgr);
    }
}

/// Shows files that programs have made or removed.
pub fn watch_explorer() {
    let s = app();
    let free = s.current_project.is_some() && s.sidebar.explorer_panel.get_size().0 > 0 && s.sidebar.search.get_text(&mut [0u8; 4]) == 0;
    if free && s.sidebar.outdated() {
        refresh_explorer();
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
        let notebook = notebook_view::of_file(&s.file_mgr.files[index].path);
        if s.editor_view.is_text_editor(index) {
            s.file_mgr.files[index].path = target;
        } else if let Some(view) = notebook.filter(|_| crate::logic::notebooks::is_notebook(&target)) {
            view.renamed(&target);
            s.file_mgr.files[index].path = target;
        } else {
            close_confirmed(index);
        }
    }
    side_editor::renamed(|path| moved_path(path, old, new));
    s.places.renamed(|path| moved_path(path, old, new));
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
    for index in (0..s.side_file_mgr.count()).rev() {
        let file = &s.side_file_mgr.files[index];
        if !file.modified && moved_path(&file.path, target, "").is_some() {
            close_side_tab(index);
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
    crate::logic::webviews::tab_closed(&path);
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
        s.side_editor_view.set_breadcrumb("");
    }
}

pub fn toggle_editor_split() {
    let s = app();
    s.split_visible = !s.split_visible;
    if s.split_visible {
        s.editor_groups_split.set_split_ratio(58);
        s.side_editor_view.panel.set_visible(true);
        if s.side_file_mgr.count() == 0 {
            open_active_file_to_side();
        }
    } else {
        s.editor_groups_split.set_split_ratio(100);
        s.side_editor_view.panel.set_visible(false);
        s.side_active = false;
        if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
            editor.focus();
        }
    }
}
