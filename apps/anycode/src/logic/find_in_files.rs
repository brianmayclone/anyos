//! Searches and replaces in all files of the project without holding up the window.
use super::lsp::{FileEdit, Position, Range, TextEdit};
use super::search::{self, Search};
use super::assist;
use crate::{anyui, app};
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use anyos_std::sys::uptime_ms;

/// Time for the search in each turn of the timer.
const SLICE: u32 = 12;
/// Results found so far appear this often.
const SHOW: u32 = 400;

#[derive(Default)]
pub struct Finder {
    search: Option<Search>,
    timer: u32,
    shown: u32,
}

/// Files above this size are data rather than text.
const LARGEST: u32 = 2 * 1024 * 1024;

/// Folders and files. Links are left out as they may lead in circles.
fn list(folder: &str) -> Vec<(String, bool)> {
    let Ok(entries) = anyos_std::fs::read_dir(folder) else { return Vec::new() };
    entries
        .filter(|e| !e.is_symlink && e.name != "." && e.name != "..")
        .filter(|e| e.is_dir() || (e.is_file() && e.size <= LARGEST as u64))
        .map(|e| (e.name.clone(), e.is_dir()))
        .collect()
}

/// None for anything but text.
fn read(file: &str) -> Option<String> {
    if let Some(text) = edited(file) {
        return Some(text);
    }
    let data = anyos_std::fs::read_to_vec(file).ok()?;
    if data.iter().take(512).any(|b| *b == 0) {
        return None;
    }
    String::from_utf8(data).ok()
}

/// The text of a file that is open and not saved.
fn edited(file: &str) -> Option<String> {
    let index = app().file_mgr.find_open(file)?;
    app().file_mgr.files[index].modified.then(|| assist::editor_text(index)).flatten()
}

pub fn start() {
    stop();
    let s = app();
    s.search_panel.clear();
    let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) else {
        s.search_panel.set_status(t("Open a project first"));
        return;
    };
    s.finder.search = Search::new(&root, &s.search_panel.get_query(), s.search_panel.flags());
    if s.finder.search.is_some() {
        s.search_panel.set_status(t("Searching..."));
        s.finder.shown = uptime_ms();
        s.finder.timer = anyui::set_timer(15, turn);
    } else if !s.search_panel.get_query().is_empty() {
        s.search_panel.set_status(t("Invalid expression"));
    }
}

/// Ends a running search. Its results can no longer be replaced.
pub fn stop() {
    let finder = &mut app().finder;
    if finder.timer != 0 {
        anyui::kill_timer(finder.timer);
        finder.timer = 0;
    }
    finder.search = None;
    app().search_panel.allow_replacing(false);
}

fn turn() {
    let s = app();
    let Some(search) = &mut s.finder.search else { return };
    let begin = uptime_ms();
    let before = search.results.len();
    let mut more = true;
    while more && uptime_ms().wrapping_sub(begin) < SLICE {
        more = search.step(list, read);
    }
    if more {
        if search.results.len() > before && begin.wrapping_sub(s.finder.shown) > SHOW {
            s.finder.shown = begin;
            s.search_panel.show_results(&search.results, t("Searching..."));
        }
        return;
    }
    anyui::kill_timer(s.finder.timer);
    s.finder.timer = 0;
    let status = match search.file_names().len() {
        0 => String::from(t("No matches")),
        _ if search.full => tf("Only the first {} lines are shown", &[&search::LIMIT]),
        1 => tf("{} found in one file", &[&search.matches]),
        files => tf("{} results in {} files", &[&search.matches, &files]),
    };
    s.search_panel.show_results(&search.results, &status);
    s.search_panel.allow_replacing(!search.results.is_empty() && !search.full);
}

/// Asks and then replaces all results.
pub fn replace_all() {
    let s = app();
    let Some(search) = s.finder.search.as_ref().filter(|x| s.finder.timer == 0 && !x.full) else { return };
    let new = s.search_panel.get_replace_text();
    let files = search.file_names();
    let question = match &files[..] {
        [file] => tf("Replace all matches in {}?", &[&crate::util::path::basename(file)]),
        _ => tf("Replace {} matches in {} files?", &[&search.matches, &files.len()]),
    };
    crate::ui::confirm_dialog::show(
        t("Replace in Files"),
        &question,
        t("Files that are not open change for good."),
        t("Replace"),
        move || {
            let Some(search) = &app().finder.search else { return };
            // The files may have changed since the search.
            let edits: Vec<FileEdit> = files.iter().filter_map(|file| edits(search, file, &new)).collect();
            assist::apply(&edits);
            start();
        },
    );
}

fn edits(search: &Search, file: &str, new: &str) -> Option<FileEdit> {
    let text = read(file)?;
    let at = |line, column| Position { line, column };
    let edits = search.edits(&text, new).into_iter().map(|(line, start, end, text)| TextEdit {
        range: Range { start: at(line, start), end: at(line, end) },
        text,
    });
    Some(FileEdit { path: String::from(file), edits: edits.collect(), columns: super::lsp::Columns::Bytes })
}
