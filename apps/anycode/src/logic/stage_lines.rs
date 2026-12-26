//! Takes a single change of a file into the next commit, or out of it.
use alloc::{format, string::String};
use anyos_std::i18n::t;

use super::git::{GitOp, GitProcess};
use super::line_diff::{compare, follow, lines, Change};
use super::{assist, line_changes, line_history, line_patch, side_editor};
use crate::app;

/// The file while Git is asked for its staged text, and then what is done.
#[derive(Default)]
pub struct StageLines {
    path: String,
    /// The change leaves the next commit.
    out: bool,
}

fn say(text: &str) {
    app().status.set_analysis_status(t(text));
}

/// Stages the change at the caret. One that is staged already is taken out.
pub fn toggle() {
    side_editor::lead();
    let s = app();
    let index = s.file_mgr.active;
    let file = s.file_mgr.active_file().filter(|f| !f.is_untitled && s.editor_view.is_text_editor(index));
    let Some(path) = file.filter(|f| line_history::name_in_repository(&f.path).is_some()).map(|f| f.path.clone()) else {
        return say("Only whole files can be staged here");
    };
    s.stage_lines = StageLines { path, out: false };
    crate::when_git_is_free(|| {
        let path = &app().stage_lines.path;
        if let Some(name) = line_history::name_in_repository(path) {
            // The text as the next commit would have it.
            crate::run_git(GitOp::StagedText, &format!("show :{name}"));
        }
    });
}

/// Git has answered with the staged text.
pub fn arrived(staged: &str, failed: bool) {
    let s = app();
    let path = core::mem::take(&mut s.stage_lines).path;
    let index = s.file_mgr.active;
    if s.file_mgr.active_file().is_none_or(|f| f.path != path) {
        return;
    }
    let (Some(name), Some(editor)) = (line_history::name_in_repository(&path), s.editor_view.editor_widget(index)) else { return };
    // Letters that are no text would not come back as they were.
    if failed || staged.contains('\u{FFFD}') {
        return say("Only whole files can be staged here");
    }
    let old = lines(staged);
    let now = lines(&assist::editor_text(index).unwrap_or_default());
    let line = editor.cursor().0 as usize;
    let open = compare(&old, &now);
    let open = line_changes::at_line(&open, line).and_then(|c| line_patch::patch(name, staged, c, &now[c.new.clone()]));
    s.stage_lines.out = open.is_none();
    let patch = open.or_else(|| {
        let last = line_changes::last_text(&path)?;
        // The caret stands in the text of the editor, the change in the staged one.
        let line = follow(&now, &old, &compare(&now, &old), line);
        let changes = compare(last, &old);
        let change = line_changes::at_line(&changes, line)?;
        let back = Change { old: change.new.clone(), new: change.old.clone() };
        line_patch::patch(name, staged, &back, &last[change.old.clone()])
    });
    let Some(patch) = patch else { return say("There is no change at the cursor") };
    let root = s.git_state.root.clone();
    if !crate::start_git(GitOp::StageLines, GitProcess::stage_patch(&s.config.git_path, &root, &patch)) {
        say("Git could not do this.");
    }
}

/// The change is staged, or is no longer.
pub fn done() {
    say(if app().stage_lines.out { "The change is no longer staged" } else { "Change staged" });
}
