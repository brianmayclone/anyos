//! Saving the texts of the editor, with the steps before and after.
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use crate::app;
use crate::logic::{debugging, editorconfig, file_manager, side_editor};
use crate::ui::notebook_view;
use crate::util::path;
use crate::AppState;
use super::{
    apply_editor_config, close_confirmed, open_file, refresh_explorer, schedule_live_check,
    update_status,
};

pub fn save() {
    // A file beside that nobody changed is not open here.
    if let Some(tab) = side_editor::active_tab() {
        save_tab(tab);
    }
}

pub fn save_tab(active: usize) {
    let s = app();
    if active >= s.file_mgr.count() {
        return;
    }
    save_index(s, active, true);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    update_status();
    s.git_idle = u32::MAX / 2;
    schedule_live_check(active);
    crate::logic::tidy::saved(active);
}

/// Saves what the formatter made of a file that was saved just before.
pub fn save_formatted(index: usize) {
    let s = app();
    save_index(s, index, true);
    s.editor_view.update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    update_status();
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
    if crate::logic::webviews::title(&file.path).is_some() {
        if !crate::logic::webviews::save_as(&file.path) {
            s.status.set_analysis_status(t("This tab cannot be saved."));
        }
        return;
    }
    if file.is_untitled {
        return save();
    }
    if notebook_view::of_file(&file.path).is_some() {
        let old = file.path.clone();
        ask_new_path(&old.clone(), move |to| {
            let s = app();
            let Some(index) = s.file_mgr.find_open(&old) else { return };
            if !notebook_view::of_file(&old).is_some_and(|view| view.write(to)) {
                s.status.set_analysis_status(t("Unable to save file"));
                return;
            }
            close_confirmed(index);
            open_file(to);
            refresh_explorer();
        });
        return;
    }
    if !s.editor_view.is_text_editor(index) {
        s.status.set_analysis_status(t("This tab cannot be saved."));
        return;
    }
    let old = file.path.clone();
    ask_new_path(&old.clone(), move |to| {
        let s = app();
        let Some(index) = s.file_mgr.find_open(&old) else { return };
        let Some(text) = text_to_write(s, index, to, true) else { return };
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
pub fn save_project_files() -> bool {
    let s = app();
    let mut saved = true;
    for index in 0..s.file_mgr.count() {
        let changed = |f: &crate::logic::file_manager::OpenFileData| f.modified && !f.is_untitled;
        if s.file_mgr.files[index].modified && crate::logic::webviews::title(&s.file_mgr.files[index].path).is_some() {
            save_index(s, index, true);
        }
        if changed(&s.file_mgr.files[index]) {
            save_index(s, index, true);
            saved &= !changed(&s.file_mgr.files[index]);
        }
    }
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    saved
}

fn save_all_files(s: &mut AppState) {
    for i in 0..s.file_mgr.count() {
        if s.file_mgr.files[i].modified {
            save_index(s, i, true);
        }
    }
}

/// Saves an open file. False if that did not work.
pub fn save_path(file: &str) -> bool {
    let s = app();
    let Some(index) = s.file_mgr.find_open(file) else {
        return false;
    };
    save_index(s, index, true);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    s.file_mgr.files.get(index).is_some_and(|f| !f.modified)
}

fn editor_text(s: &mut AppState, index: usize) -> Option<Vec<u8>> {
    let text = s.editor_view.editor_widget(index).map(|editor| editor.text_bytes());
    if let Some(None) = text {
        s.status.set_analysis_status(t("Not enough memory to save this file"));
    }
    text?
}

/// The text of an editor as the project wants it in this file. What that
/// changes shows in the editor too.
fn text_to_write(s: &mut AppState, index: usize, file: &str, tidy: bool) -> Option<Vec<u8>> {
    let mut text = editor_text(s, index)?;
    let rules = editorconfig::of_file(file);
    if tidy {
        let tidied = rules.tidied(&text);
        if let Some(editor) = s.editor_view.editor_widget(index).filter(|_| tidied != text) {
            editor.follow_text(&tidied);
            crate::ui::events::text_edited(libanyui_client::Widget::id(editor));
            text = tidied;
        }
    }
    let usual = file_manager::read_file(file).map_or(editorconfig::Ending::Lf, |old| editorconfig::ending(&old));
    Some(rules.ended(text, usual))
}

/// Without `tidy`, blanks that were just written stay.
fn save_index(s: &mut AppState, index: usize, tidy: bool) {
    if let Some(page) = s.file_mgr.files.get(index).filter(|f| crate::logic::webviews::title(&f.path).is_some()) {
        return crate::logic::webviews::save(&page.path);
    }
    if let Some(view) = s.file_mgr.files.get(index).and_then(|f| notebook_view::of_file(&f.path)) {
        if view.write(&s.file_mgr.files[index].path) {
            s.file_mgr.mark_saved(index);
        } else {
            s.status.set_analysis_status(t("Unable to save file"));
        }
        return;
    }
    if !s.editor_view.is_text_editor(index) {
        s.status.set_analysis_status(match s.file_mgr.files.get(index).is_some_and(|f| crate::logic::databases::is_database(&f.path)) {
            true => t("Changes to a database are saved at once"),
            false => t("There is nothing to save here"),
        });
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
    let Some(text) = text_to_write(s, index, &path, tidy) else { return };
    if file_manager::write_file(&path, &text) {
        if s.file_mgr.files[index].is_untitled {
            let old = s.file_mgr.files[index].path.clone();
            side_editor::renamed(|name| (name == old).then(|| path.clone()));
        }
        s.file_mgr.files[index].is_untitled = false;
        s.file_mgr.files[index].path = path;
        s.file_mgr.mark_saved(index);
        if let Some(file) = s.file_mgr.files.get(index) {
            debugging::text_saved(&file.path);
            crate::logic::testing::saved(&file.path);
        }
        crate::logic::assist::saved(index);
        if path::basename(&app().file_mgr.files[index].path) == editorconfig::NAME {
            apply_editor_config();
        }
        side_editor::follow(&app().file_mgr.files[index].path.clone());
    } else {
        s.status.set_analysis_status("Unable to save file");
    }
}

/// Follows up on a change in a notebook.
pub fn notebook_changed(file: &str, save: bool) {
    let s = app();
    let Some(index) = s.file_mgr.find_open(file) else { return };
    let first = !s.file_mgr.files[index].modified;
    s.file_mgr.mark_modified(index);
    if first {
        s.editor_view
            .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    }
    if save {
        autosave_editor(index);
    }
}

pub fn autosave_editor(index: usize) {
    let s = app();
    if !s.config.auto_save || index >= s.file_mgr.count() || s.file_mgr.files[index].is_untitled {
        return;
    }
    save_index(s, index, false);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
}
