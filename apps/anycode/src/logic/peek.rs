//! Shows a definition below the caret, without leaving the file.
use super::lsp::{Location, Position, Request};
use super::{assist, commands, intellisense, side_editor};
use crate::app;
use alloc::string::String;
use anyos_std::i18n::t;

#[derive(Default)]
pub struct Peek {
    /// The file and place with the question, until it is answered.
    asked: Option<(String, Position)>,
    /// What the card shows.
    shown: Option<(String, Position)>,
}

pub fn ask() {
    side_editor::lead();
    hide();
    let s = app();
    let index = s.file_mgr.active;
    let Some(file) = s.file_mgr.active_file().filter(|_| s.editor_view.is_text_editor(index)) else { return };
    let path = file.path.clone();
    let (line, column) = s.editor_view.get_cursor(index);
    if assist::request(Request::Definition) {
        s.peek.asked = Some((path, Position { line, column }));
        return;
    }
    let text = assist::editor_text(index).unwrap_or_default();
    let word = intellisense::word_at_cursor(&text, line, column);
    match intellisense::best_symbol_for_word(&path, &word, &s.symbol_index) {
        Some(symbol) => show(&symbol.file_path.clone(), Position { line: symbol.line, column: 0 }),
        None => s.status.set_analysis_status(t("Nothing found")),
    }
}

/// Takes the answer if this was the question. Otherwise it is a jump.
pub fn answered(path: &str, position: Position, found: Option<&Location>) -> bool {
    let asked = app().peek.asked.take();
    if asked.is_none_or(|(file, at)| file != path || at != position) {
        return false;
    }
    if let Some(found) = found {
        show(&found.path, found.range.start);
    }
    found.is_some()
}

fn show(file: &str, at: Position) {
    let s = app();
    // An open file may have changes that are not saved.
    let open = s.file_mgr.find_open(file).and_then(assist::editor_text);
    let Some(text) = open.or_else(|| super::file_manager::read_file(file).and_then(|b| String::from_utf8(b).ok())) else {
        s.status.set_analysis_status(t("Nothing found"));
        return;
    };
    let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) else { return };
    s.editor_view.definition.show(editor, &s.editor_view.panel, &s.config, file, &text, at);
    s.peek.shown = Some((String::from(file), at));
}

pub fn is_open() -> bool {
    app().peek.shown.is_some()
}

pub fn hide() {
    let s = app();
    s.peek.asked = None;
    if s.peek.shown.take().is_some() {
        s.editor_view.definition.hide();
        if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
            editor.focus();
        }
    }
}

/// Goes to what the card shows.
pub fn open() {
    let shown = app().peek.shown.clone();
    hide();
    if let Some((file, at)) = shown {
        commands::note_place();
        assist::open_at(&file, at);
    }
}
