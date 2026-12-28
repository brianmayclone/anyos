//! Shows above the text who changed the line at the cursor last.
use super::blame::{Blame, Commit};
use super::git::{self, GitOp};
use super::{assist, commands, file_manager};
use crate::app;
use crate::util::path;
use alloc::format;
use anyos_std::i18n::{self, t, tf};
use anyos_std::timezone::DateTime;
use anyos_std::String;

/// The file whose lines are known.
#[derive(Default)]
pub struct Known {
    path: String,
    stamp: Option<(u32, u32)>,
    /// Of the text it was compared with.
    version: Option<u32>,
    blame: Blame,
    shown: Option<String>,
}

/// The name of an open file within the repository. Arguments for Linux
/// programs cannot contain spaces.
pub fn name_in_repository(file: &str) -> Option<&str> {
    let state = &app().git_state;
    let name = file.strip_prefix(state.root.as_str())?.strip_prefix('/')?;
    (state.is_repo && !name.contains(char::is_whitespace)).then_some(name)
}

/// Called again and again while files are open.
pub fn follow() {
    let s = app();
    let index = s.file_mgr.active;
    let file = s.file_mgr.active_file().filter(|f| !f.is_untitled && s.editor_view.is_text_editor(index));
    let Some((file, name)) = file.and_then(|f| Some((f, name_in_repository(&f.path)?))) else {
        return show(None);
    };
    let known = &mut s.line_history;
    if known.path != file.path || known.stamp != file.stamp {
        // The last answer does not fit, but it is not worth a flicker.
        if known.path != file.path {
            show(None);
        }
        if s.git_process.is_none() && git::handles_files(&s.git_state.root) {
            crate::run_git(GitOp::Blame, &format!("blame --porcelain -- {name}"));
            let known = &mut app().line_history;
            *known = Known { path: file.path.clone(), stamp: file.stamp, shown: known.shown.take(), ..Default::default() };
        }
        return;
    }
    if known.blame.is_empty() {
        return show(None);
    }
    if known.version != Some(file.version) {
        known.version = Some(file.version);
        known.blame.compare(&assist::editor_text(index).unwrap_or_default());
    }
    let line = s.editor_view.get_cursor(index).0 as usize;
    show(app().line_history.blame.commit(line));
}

/// Git has answered. It fails for files that it does not know.
pub fn arrived(output: &str, bad: bool) {
    app().line_history.blame = if bad { Blame::default() } else { Blame::parse(output) };
    app().line_history.version = None;
    follow();
}

/// The history has changed, the lines are asked for again.
pub fn forget() {
    app().line_history.path.clear();
}

fn show(commit: Option<&Commit>) {
    let s = app();
    let id = commit.map(|c| c.id.clone());
    if s.line_history.shown == id && id.is_none() {
        return;
    }
    let texts = commit.map(|c| {
        let time = DateTime::from_seconds(c.time);
        let short = format!("{}, {}: {}", c.author, i18n::date(&time), c.summary);
        let long = format!("{}\n{}, {}\n{}", c.summary, c.author, i18n::date_time(&time), t("Click to see the whole commit"));
        (short, long)
    });
    s.editor_view.show_line_history(texts.as_ref().map(|(a, b)| (a.as_str(), b.as_str())), s.line_history.shown != id);
    s.line_history.shown = id;
}

/// Opens the commit of the line with all its changes.
pub fn open_commit() {
    if app().line_history.shown.is_none() {
        return app().status.set_analysis_status(t("This line is in no commit yet"));
    }
    crate::when_git_is_free(|| {
        if let Some(id) = app().line_history.shown.clone() {
            app().git_argument = id.clone();
            crate::run_git(GitOp::Show, &format!("show --stat --patch {id}"));
        }
    });
}

pub fn commit_arrived(output: &str, bad: bool) {
    let s = app();
    let id = core::mem::take(&mut s.git_argument);
    let Some(folder) = super::temp_folder::ask() else { return };
    let file = path::join(&folder, &format!("{}.diff", id.get(..8).unwrap_or("commit")));
    if bad || !file_manager::write_file(&file, output.as_bytes()) {
        return s.status.set_analysis_status(t("Git could not do this."));
    }
    commands::open_file(&file);
    commands::update_status();
    s.status.set_analysis_status(&tf("Commit {}", &[&id.get(..8).unwrap_or("")]));
}
