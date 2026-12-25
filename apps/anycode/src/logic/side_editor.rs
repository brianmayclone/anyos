//! The editor beside the main one. A file that is open in both is one
//! document: each view takes over what is written in the other one, and the
//! tab of the main editor saves it.

use super::file_manager;
use super::{databases, debugging, notebooks};
use crate::app;
use anyos_std::String;
use libanyui_client as ui;

/// Files with a view of their own only show their text here.
pub fn can_write(path: &str) -> bool {
    !databases::is_database(path) && !notebooks::is_notebook(path)
}

/// The editor beside, if the user works in it.
fn front() -> Option<usize> {
    let s = app();
    let index = s.side_file_mgr.active;
    (s.side_active && s.split_visible && index < s.side_file_mgr.count()).then_some(index)
}

/// The text the user works in, in one of the two editors.
pub fn active_text() -> Option<&'static ui::TextEditor> {
    let s = app();
    match front() {
        Some(index) => s.side_editor_view.editor_widget(index),
        None => s.editor_view.editor_widget(s.file_mgr.active),
    }
}

pub fn active_file() -> Option<&'static file_manager::OpenFileData> {
    let s = app();
    match front() {
        Some(index) => s.side_file_mgr.files.get(index),
        None => s.file_mgr.active_file(),
    }
}

/// The main tab with what the user works on. None if the file beside has
/// none, then there is nothing to save either.
pub fn active_tab() -> Option<usize> {
    let s = app();
    match front() {
        Some(index) => s.file_mgr.find_open(&s.side_file_mgr.files[index].path),
        None => Some(s.file_mgr.active),
    }
}

/// Definitions, renaming and the like work in the main editor. It goes to the
/// place of the editor beside first.
pub fn lead() {
    let Some(editor) = front().and_then(|index| app().side_editor_view.editor_widget(index)) else { return };
    let Some(path) = active_file().map(|file| file.path.clone()) else { return };
    let (line, column) = editor.cursor();
    super::assist::open_at(&path, super::lsp::Position { line, column });
}

/// A command has changed the text of one of the two editors.
pub fn changed(editor: &ui::TextEditor) {
    let id = ui::Widget::id(editor);
    if app().side_editor_view.index_of(id).is_some() {
        edited(id);
    } else {
        crate::ui::events::text_edited(id);
    }
}

/// Something was written in the editor beside.
pub fn edited(editor_id: u32) {
    let s = app();
    let Some(index) = s.side_editor_view.index_of(editor_id) else { return };
    let path = s.side_file_mgr.files[index].path.clone();
    let Some(text) = s.side_editor_view.editor_widget(index).and_then(|e| e.text_bytes()) else { return };
    let tab = s.file_mgr.find_open(&path).unwrap_or_else(|| open_behind(&path));
    let Some(main) = app().editor_view.editor_widget(tab) else { return };
    if main.follow_text(&text) {
        crate::ui::events::text_edited(ui::Widget::id(main));
    }
}

/// Opens the file in the main editor without showing it.
fn open_behind(path: &str) -> usize {
    let s = app();
    let content = file_manager::read_file(path);
    let index = s.file_mgr.add_file(path);
    s.editor_view.create_editor(path, content.as_deref(), &s.config);
    debugging::opened(index);
    // The new tab must not take the keys.
    s.editor_view.show_tab(s.file_mgr.active);
    s.editor_view.update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    super::commands::update_status();
    index
}

/// Shows beside what the main editor or else the disk has of the file.
pub fn follow(path: &str) {
    let s = app();
    let Some(index) = s.side_file_mgr.find_open(path) else { return };
    let tab = s.file_mgr.find_open(path);
    if let Some(editor) = s.side_editor_view.editor_widget(index) {
        let text = match tab.and_then(|tab| s.editor_view.editor_widget(tab)) {
            Some(main) => main.text_bytes(),
            None => file_manager::read_file(path),
        };
        if let Some(text) = text {
            editor.follow_text(&text);
        }
    }
    let modified = tab.is_some_and(|tab| s.file_mgr.files[tab].modified);
    let file = &mut s.side_file_mgr.files[index];
    file.stamp = file_manager::stamp(path);
    if file.modified != modified {
        file.modified = modified;
        show_labels();
    }
}

/// Files that another program changed.
pub fn reload() {
    for index in 0..app().side_file_mgr.count() {
        let file = &app().side_file_mgr.files[index];
        let now = file_manager::stamp(&file.path);
        if now.is_some() && now != file.stamp {
            let path = file.path.clone();
            follow(&path);
        }
    }
}

pub fn renamed(rename: impl Fn(&str) -> Option<String>) {
    for file in &mut app().side_file_mgr.files {
        if let Some(path) = rename(&file.path) {
            file.path = path;
        }
    }
    show_labels();
}

pub fn show_labels() {
    let s = app();
    s.side_editor_view.update_tab_labels(&s.side_file_mgr.tab_labels(), s.side_file_mgr.active);
}
