//! Brings a file into its usual form with the help of the language server.
use alloc::vec::Vec;
use anyos_std::i18n::t;

use super::lsp::{Action, Context, FileEdit, Position, Range, Request};
use super::{assist, commands, editorconfig, lsp};
use crate::app;

/// How the file is indented: by its rules, by what it has, or as usual.
fn indent(file: &str) -> (u32, bool) {
    let rules = editorconfig::of_file(file);
    let text = assist::editor_text(app().file_mgr.active).unwrap_or_default();
    (rules.width(app().config.tab_width), rules.tabs.unwrap_or_else(|| has_tabs(&text)))
}

/// Most lines of the text that are indented begin with a tab.
fn has_tabs(text: &str) -> bool {
    let begins = |c| text.lines().filter(|l| l.starts_with(c)).count();
    begins('\t') > begins(' ')
}

fn ask_format() -> bool {
    assist::ask(false, |client, file, at| {
        client.indent = indent(file);
        client.request(Request::Format, file, at)
    })
}

pub fn format() {
    if !ask_format() {
        assist::no_server();
    }
}

pub fn organize_imports() {
    if !assist::ask(false, |client, file, _| client.imports(file, whole())) {
        assist::no_server();
    }
}

fn whole() -> Range {
    let s = app();
    let last = s.editor_view.editor_widget(s.file_mgr.active).map_or(0, |e| e.line_count().saturating_sub(1));
    Range { start: Position::default(), end: Position { line: last, column: 0 } }
}

/// The answer to `organize_imports`.
pub fn imports_arrived(client: &mut lsp::Client, context: &Context, list: Vec<Action>) -> Vec<FileEdit> {
    match list.into_iter().next() {
        Some(action) => client.choose(context, action),
        None => {
            app().status.set_analysis_status(t("The imports are in order"));
            Vec::new()
        }
    }
}

/// The user has saved a file. It is safe on the disk already, its form follows.
pub fn saved(index: usize) {
    let s = app();
    s.assist.formats = None;
    if !s.config.format_on_save || index != s.file_mgr.active {
        return;
    }
    let Some(file) = s.file_mgr.files.get(index).filter(|f| !f.modified).map(|f| f.path.clone()) else { return };
    if ask_format() {
        app().assist.formats = Some(file);
    }
}

/// The text has its form now. Saves it if it was formatted because of that.
pub fn formatted(file: &str) {
    if app().assist.formats.take().is_some_and(|f| f == file) {
        if let Some(index) = app().file_mgr.find_open(file) {
            commands::save_formatted(index);
        }
    }
}

/// Nothing comes of the formatting. True if the user did not ask for it.
pub fn gave_up() -> bool {
    app().assist.formats.take().is_some()
}
