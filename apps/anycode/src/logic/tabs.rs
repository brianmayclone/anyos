//! Pinned tabs, and closing several tabs at once.
use alloc::string::String;

use super::commands;
use super::file_manager::OpenFileData;
use crate::app;
use crate::ui::unsaved_dialog;

#[derive(Clone)]
pub enum Which {
    All,
    /// All but the one with this path.
    Others(String),
    Saved,
}

impl Which {
    /// Pinned tabs always stay.
    fn has(&self, file: &OpenFileData) -> bool {
        !file.pinned
            && match self {
                Self::All => true,
                Self::Others(path) => file.path != *path,
                Self::Saved => !file.modified,
            }
    }
}

pub fn toggle_pin(index: usize) {
    let s = app();
    if index >= s.file_mgr.count() {
        return;
    }
    let to = s.file_mgr.toggle_pin(index);
    s.editor_view.move_editor(index, to);
    s.editor_view.update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    commands::persist_session();
}

/// The button at the end of a tab. It closes, or takes the pin away.
pub fn end_button(index: usize) {
    if app().file_mgr.files.get(index).is_some_and(|f| f.pinned) {
        toggle_pin(index);
    } else {
        commands::close_tab(index);
    }
}

pub fn others() -> Option<Which> {
    app().file_mgr.active_file().map(|f| Which::Others(f.path.clone()))
}

/// Closes one after the other and asks for each unsaved text. Cancel ends it.
pub fn close(which: Which) {
    // Those without a question first.
    while let Some(index) = app().file_mgr.files.iter().rposition(|f| which.has(f) && !f.modified) {
        commands::close_confirmed(index);
    }
    let Some(index) = app().file_mgr.files.iter().position(|f| which.has(f)) else {
        // The one that stays comes to the front.
        if let Which::Others(path) = &which {
            if let Some(index) = app().file_mgr.find_open(path) {
                commands::activate_tab(index);
            }
        }
        return;
    };
    commands::activate_tab(index);
    unsaved_dialog::before(Some(index), move || {
        commands::close_confirmed(index);
        close(which.clone());
    });
}

/// An entry of the context menu of a tab.
pub fn menu(item: u32) {
    let s = app();
    let Some(index) = s.editor_view.tab_bar.pressed_tab().filter(|i| *i < s.file_mgr.count()) else { return };
    let path = s.file_mgr.files[index].path.clone();
    match item {
        0 => commands::close_tab(index),
        1 => close(Which::Others(path)),
        2 => close(Which::Saved),
        3 => close(Which::All),
        5 => toggle_pin(index),
        6 => {
            libanyui_client::clipboard_set(&path);
        }
        _ => {}
    }
}
