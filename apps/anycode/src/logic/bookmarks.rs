//! Lines that the user wants to come back to. They stay with their text.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;

use super::{assist, debugging, lsp, side_editor};
use crate::app;

#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub file: String,
    pub line: u32,
}

/// Most of all projects together.
const REMEMBERED: usize = 500;

/// Loads what belongs to the open project.
pub fn restore() {
    let s = app();
    s.bookmarks = s
        .config
        .bookmarks
        .iter()
        .filter(|text| debugging::in_project(text))
        .filter_map(|text| {
            let (file, line) = text.rsplit_once('\t')?;
            Some(Bookmark { file: String::from(file), line: line.parse().ok()? })
        })
        .collect();
}

fn changed() {
    let s = app();
    let own = s.bookmarks.iter().map(|b| format!("{}\t{}", b.file, b.line));
    let mut all: Vec<String> = s.config.bookmarks.iter().filter(|b| !debugging::in_project(b)).cloned().chain(own).collect();
    all.drain(..all.len().saturating_sub(REMEMBERED));
    s.config.bookmarks = all;
    s.config.save_workspace();
    debugging::refresh_marks();
}

/// The file and line with the caret.
fn here() -> Option<(String, u32)> {
    side_editor::lead();
    let s = app();
    let file = s.file_mgr.active_file().filter(|f| !f.is_untitled)?.path.clone();
    let (line, _) = s.editor_view.editor_widget(s.file_mgr.active)?.cursor();
    Some((file, line))
}

pub fn toggle() {
    let Some((file, line)) = here() else { return };
    let all = &mut app().bookmarks;
    let before = all.len();
    all.retain(|b| b.line != line || b.file != file);
    if all.len() == before {
        all.push(Bookmark { file, line });
        all.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    }
    changed();
}

/// Goes to the next one, or back. After the last it starts over.
pub fn go(back: bool) {
    let s = app();
    s.bookmarks.retain(|b| crate::util::path::exists(&b.file));
    let at = here().unwrap_or_default();
    match following(&s.bookmarks, (&at.0, at.1), back).cloned() {
        Some(b) => assist::open_at(&b.file, lsp::Position { line: b.line, column: 0 }),
        None => s.status.set_analysis_status(t("There are no bookmarks")),
    }
}

fn following<'a>(all: &'a [Bookmark], at: (&str, u32), back: bool) -> Option<&'a Bookmark> {
    let place = |b: &Bookmark| (b.file.as_str(), b.line).cmp(&at);
    if back {
        all.iter().rfind(|b| place(b).is_lt()).or(all.last())
    } else {
        all.iter().find(|b| place(b).is_gt()).or(all.first())
    }
}

pub fn remove_all() {
    app().bookmarks.clear();
    changed();
}

/// Lines came or went in the text, see `Breakpoint::moved`.
pub fn moved(file: &str, to: impl Fn(u32) -> u32) {
    let all = &mut app().bookmarks;
    let mut any = false;
    for b in all.iter_mut().filter(|b| b.file == file) {
        let line = to(b.line);
        any |= line != b.line;
        b.line = line;
    }
    if any {
        all.dedup();
        changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_starts_over() {
        let mark = |file: &str, line| Bookmark { file: file.into(), line };
        let all = [mark("/a", 3), mark("/a", 9), mark("/c", 1)];
        let next = |file, line| following(&all, (file, line), false).unwrap().clone();
        let last = |file, line| following(&all, (file, line), true).unwrap().clone();
        assert_eq!(next("/a", 3), all[1]);
        assert_eq!(next("/b", 0), all[2]);
        assert_eq!(next("/c", 1), all[0]);
        assert_eq!(last("/a", 9), all[0]);
        assert_eq!(last("/a", 3), all[2]);
        assert_eq!(following(&[], ("", 0), true), None);
    }
}
