//! Marks the lines of open files that differ from the last commit.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client::{TextEditor, Widget};

use super::git::{self, GitOp};
use super::line_diff::{self, Change};
use super::{assist, commands, line_history, side_editor};
use crate::app;

/// Files whose last commit is remembered.
const KEPT: usize = 12;

struct Known {
    path: String,
    /// The history has moved on since Git was asked.
    old: bool,
    /// None if no commit has the file.
    lines: Option<Vec<String>>,
    /// The editor and the version of the text it was compared with.
    compared: Option<(u32, u32)>,
    changes: Vec<Change>,
}

#[derive(Default)]
pub struct LineChanges {
    known: Vec<Known>,
    /// Git was asked for this file.
    asked: String,
}

/// Called again and again while files are open.
pub fn follow() {
    let s = app();
    let index = s.file_mgr.active;
    let Some(file) = s.file_mgr.active_file().filter(|f| !f.is_untitled && s.editor_view.is_text_editor(index)) else { return };
    let Some(name) = line_history::name_in_repository(&file.path) else { return };
    let all = &mut s.line_changes;
    let at = all.known.iter().position(|k| k.path == file.path);
    if at.is_none_or(|i| all.known[i].old) && s.git_process.is_none() && git::handles_files(&s.git_state.root) {
        all.asked = file.path.clone();
        crate::run_git(GitOp::LastText, &format!("show HEAD:{name}"));
    }
    let Some(known) = at.map(|i| &mut app().line_changes.known[i]) else { return };
    let Some(editor) = s.editor_view.editor_widget(index) else { return };
    let now = Some((editor.id(), file.version));
    if known.compared == now {
        return;
    }
    known.compared = now;
    let text = assist::editor_text(index).unwrap_or_default();
    known.changes = known.lines.as_ref().map(|old| line_diff::compare(old, &line_diff::lines(&text))).unwrap_or_default();
    editor.set_changes(&marks(&known.changes, editor.line_count()));
}

/// Lines and their kind, see `TextEditor::set_changes`.
fn marks(changes: &[Change], count: u32) -> Vec<(u32, u32)> {
    let mut marks = Vec::new();
    for change in changes {
        if change.new.is_empty() {
            marks.push(((change.new.start as u32).min(count.saturating_sub(1)), 3));
            continue;
        }
        let kind = if change.old.is_empty() { 1 } else { 2 };
        marks.extend(change.new.clone().map(|line| (line as u32, kind)));
    }
    marks
}

/// Git has answered. It fails for files that no commit has.
pub fn arrived(output: &str, failed: bool) {
    let all = &mut app().line_changes;
    let path = core::mem::take(&mut all.asked);
    all.known.retain(|k| k.path != path);
    let lines = (!failed).then(|| line_diff::lines(output));
    all.known.insert(0, Known { path, old: false, lines, compared: None, changes: Vec::new() });
    all.known.truncate(KEPT);
    follow();
}

/// There is another last commit.
pub fn forget() {
    app().line_changes.known.iter_mut().for_each(|k| k.old = true);
}

fn here() -> Option<(&'static TextEditor, usize, Vec<Change>)> {
    side_editor::lead();
    follow();
    let s = app();
    let path = &s.file_mgr.active_file()?.path;
    let editor = s.editor_view.editor_widget(s.file_mgr.active)?;
    let changes = s.line_changes.known.iter().find(|k| k.path == *path)?.changes.clone();
    Some((editor, editor.cursor().0 as usize, changes)).filter(|h| !h.2.is_empty())
}

fn nothing() {
    app().status.set_analysis_status(t("This file is as in the last commit"));
}

/// Goes to the next change, or back. After the last it starts over.
pub fn go(back: bool) {
    let Some((editor, line, changes)) = here() else { return nothing() };
    let found = if back {
        changes.iter().rfind(|c| c.new.start < line && !c.new.contains(&line)).or(changes.last())
    } else {
        changes.iter().find(|c| c.new.start > line).or(changes.first())
    };
    let Some(change) = found else { return };
    let line = (change.new.start as u32).min(editor.line_count().saturating_sub(1));
    editor.ensure_line_visible(line);
    editor.set_cursor(line, 0);
    editor.focus();
    commands::update_status();
}

/// The change that a line of the new text belongs to. Lines that are gone
/// belong to those around them.
pub fn at_line(changes: &[Change], line: usize) -> Option<&Change> {
    let gone = |c: &&Change| c.new.is_empty() && (c.new.start == line || c.new.start == line + 1);
    changes.iter().find(|c| c.new.contains(&line)).or_else(|| changes.iter().find(gone))
}

/// The lines of a file in the last commit, if they are known.
pub fn last_text(path: &str) -> Option<&'static [String]> {
    app().line_changes.known.iter().find(|k| k.path == path)?.lines.as_deref()
}

/// Puts the lines of the last commit back at the caret. Undo brings the
/// change again.
pub fn take_back() {
    let Some((editor, line, changes)) = here() else { return nothing() };
    let Some(change) = at_line(&changes, line) else {
        return app().status.set_analysis_status(t("There is no change at the cursor"));
    };
    let s = app();
    let path = s.file_mgr.active_file().map(|f| f.path.clone()).unwrap_or_default();
    let Some(old) = s.line_changes.known.iter().find(|k| k.path == path).and_then(|k| k.lines.as_ref()) else { return };
    let now = line_diff::lines(&assist::editor_text(s.file_mgr.active).unwrap_or_default());
    let ((from, to), text) = restored(old, &now, change);
    editor.replace_range(from, to, &text);
    editor.set_cursor(change.new.start.min(editor.line_count().saturating_sub(1) as usize) as u32, 0);
    editor.focus();
    side_editor::changed(editor);
    follow();
}

type Place = (u32, u32);

/// What to replace, and by which text. Whole lines go with one of the line
/// breaks beside them.
fn restored(old: &[String], now: &[String], change: &Change) -> ((Place, Place), String) {
    let (new, was) = (&change.new, &old[change.old.clone()]);
    let mut text = was.join("\n");
    if new.end < now.len() {
        if !was.is_empty() {
            text.push('\n');
        }
        return (((new.start as u32, 0), (new.end as u32, 0)), text);
    }
    let end = (now.len() as u32 - 1, now.last().map_or(0, |l| l.len()) as u32);
    if new.start == 0 {
        return (((0, 0), end), text);
    }
    if !was.is_empty() {
        text.insert(0, '\n');
    }
    let before = new.start - 1;
    (((before as u32, now[before].len() as u32), end), text)
}
