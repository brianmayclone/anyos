//! Brings a file into its usual form with the help of the language server.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};

use super::lsp::{Action, Context, FileEdit, Position, Range, Request};
use super::language_server::Kind;
use super::{assist, commands, editorconfig, file_manager, lsp};
use crate::app;
use crate::ui::{confirm_dialog, notice::{self, Level}};
use crate::util::path;

/// How the file is indented: by its rules, by what it has, or as usual.
fn indent(file: &str) -> (u32, bool) {
    let rules = editorconfig::of_file(file);
    let text = assist::editor_text(app().file_mgr.active).unwrap_or_default();
    let (step, tabs) = editorconfig::found_in(&text);
    (rules.width(step.unwrap_or(app().config.tab_width)), rules.tabs.unwrap_or(tabs))
}

fn ask_format() -> bool {
    assist::ask(false, |client, file, at| {
        client.indent = indent(file);
        client.request(Request::Format, file, at)
    })
}

pub fn format() {
    let Some(file) = app().file_mgr.active_file().map(|f| f.path.clone()) else { return };
    if let Some(folder) = without_rules(&file) {
        let detail = rules_text();
        return confirm_dialog::ask(t("Format Document"), t("Create rules for C and C++?"), &detail, t("Create"), move || {
            if create_rules(&folder) {
                ask_format();
            }
        });
    }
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
    if let Some(folder) = without_rules(&file) {
        // Once is enough for a project.
        if s.assist.asked_rules.as_ref() != Some(&folder) {
            s.assist.asked_rules = Some(folder.clone());
            let text = rules_text();
            notice::show("format-rules", Level::Info, t("Create rules for C and C++?"), &text, &[t("Create")], move |choice| {
                if choice.is_some() && create_rules(&folder) {
                    saved(app().file_mgr.active);
                }
            });
        }
        return;
    }
    if ask_format() {
        app().assist.formats = Some(file);
    }
}

const RULES: &str = ".clang-format";

/// The project of a C or C++ file for that nobody has said how it looks. The
/// formatter would then use two blanks and break lines, whatever is there.
fn without_rules(file: &str) -> Option<String> {
    if Kind::for_file(file) != Some(Kind::Clangd) {
        return None;
    }
    let mut folder = path::parent(file);
    loop {
        if [RULES, "_clang-format"].iter().any(|n| path::exists(&path::join(folder, n))) {
            return None;
        }
        let above = path::parent(folder);
        if above == folder || above.is_empty() {
            break;
        }
        folder = above;
    }
    let project = app().current_project.as_ref().map(|p| p.root.as_str());
    Some(String::from(project.filter(|r| file.starts_with(*r)).unwrap_or(path::parent(file))))
}

fn rules_text() -> String {
    tf("The project does not say yet how its code looks. The file {} will hold the rules.", &[&RULES])
}

fn rules(width: u32, tabs: bool) -> String {
    let tab = if tabs { "ForIndentation" } else { "Never" };
    format!(
        "BasedOnStyle: LLVM\nIndentWidth: {width}\nTabWidth: {width}\nUseTab: {tab}\n\
         AccessModifierOffset: -{width}\nColumnLimit: 0\n"
    )
}

/// Writes down how the open file looks already.
fn create_rules(folder: &str) -> bool {
    let Some(file) = app().file_mgr.active_file().map(|f| f.path.clone()) else { return false };
    let (width, tabs) = indent(&file);
    let done = file_manager::write_file(&path::join(folder, RULES), rules(width, tabs).as_bytes());
    if !done {
        app().status.set_analysis_status(&tf("{} cannot be changed", &[&RULES]));
    }
    done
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
