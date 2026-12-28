//! What the Git view and the bar above the editor do with single files.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client::Widget;

use super::assist;
use super::branches;
use super::commands;
use super::side_editor;
use super::conflicts::{self, Choice};
use super::file_manager;
use super::git::{self, ChangedFile, FileStatus, GitOp, GitProcess};
use crate::app;
use crate::ui::pick_dialog::Row;
use crate::ui::{confirm_dialog, file_actions};
use crate::util::path;

const DIFF: &str = "/Applications/Diff.app/Diff";
/// More does not reach a program.
const LONGEST_ARGUMENTS: usize = 250;

/// Two versions of a file on their way to the diff program.
pub struct Comparison {
    /// Contents that Git still has to provide, and where they go.
    wanted: Vec<(String, String)>,
    left: String,
    right: String,
    labels: [String; 2],
}

fn full_path(file: &ChangedFile) -> String {
    path::join(&app().git_state.root, &file.path)
}

fn chosen() -> Option<ChangedFile> {
    app().git_panel.chosen().cloned()
}

fn failed() {
    app().status.set_analysis_status(t("Git could not do this."));
}

fn run(command: &str, file: &ChangedFile) {
    let s = app();
    let process = GitProcess::for_file(&s.config.git_path, &s.git_state.root, command, &file.path);
    if !crate::start_git(GitOp::Files, process) {
        failed();
    }
}

pub fn open() {
    if let Some(file) = chosen() {
        let new_folder = file.path.ends_with('/');
        let file = full_path(&file);
        if path::is_directory(&file) && !new_folder {
            say_own_repository();
        } else if path::exists(&file) && !new_folder {
            commands::open_file(&file);
            commands::update_status();
        }
    }
}

fn say_own_repository() {
    app().status.set_analysis_status(t("This is a repository of its own. Open its folder to see its changes."));
}

/// Stages a file, or takes it back.
pub fn stage() {
    crate::when_git_is_free(|| {
        if let Some(file) = chosen() {
            run(if file.staged { "reset -q" } else { "add -A" }, &file);
        }
    });
}

pub fn discard() {
    let Some(file) = chosen().filter(|f| !f.staged && f.status != FileStatus::Conflicted) else { return };
    if path::is_directory(&full_path(&file)) && !file.path.ends_with('/') {
        return say_own_repository();
    }
    let name = String::from(path::basename(file.path.trim_end_matches('/')));
    if file.status == FileStatus::Untracked {
        let target = full_path(&file);
        return file_actions::ask_to_delete(String::from(target.trim_end_matches('/')));
    }
    confirm_dialog::show(
        t("Discard Changes"),
        &tf("Discard the changes in {}?", &[&name]),
        t("What is not staged will be lost."),
        t("Discard"),
        move || {
            app().git_wanted = Some(file.clone());
            crate::when_git_is_free(|| {
                let Some(file) = app().git_wanted.take() else { return };
                run("restore --worktree", &file);
            });
        },
    );
}

// ── Comparing ──────────────────────────────────────────────────

pub fn compare() {
    let Some(file) = chosen().filter(|f| !f.path.ends_with('/')) else { return };
    let folder = full_path(&file);
    if path::is_directory(&folder) {
        // The changes of a submodule are in its own repository.
        return super::commands::open_workspace(&folder, true);
    }
    if file.before.is_empty() && file.after.is_empty() {
        // A new file has nothing to compare with.
        return open();
    }
    let labels = if file.staged { ["Committed", "Staged"] } else { ["Before", "Now"] };
    compare_versions(&file, !file.staged, labels.map(|l| t(l).into()));
}

/// Shows the contents before and after a change. The later ones may be in the
/// file itself.
pub fn compare_versions(file: &ChangedFile, in_file: bool, labels: [String; 2]) {
    // A submodule is there as a folder.
    if path::is_directory(&full_path(file)) {
        return say_own_repository();
    }
    let s = app();
    let Some(folder) = super::temp_folder::ask() else { return };
    let mut wanted = Vec::new();
    let mut version = |id: &str| {
        let short = id.get(..7).unwrap_or("none");
        let target = format!("{folder}/{short}-{}", path::basename(&file.path));
        wanted.push((String::from(id), target.clone()));
        target
    };
    let left = version(&file.before);
    let working = full_path(file);
    let right = if !in_file || !path::exists(&working) { version(&file.after) } else { working };
    s.git_comparison = Some(Comparison { wanted, left, right, labels });
    crate::when_git_is_free(next_version);
}

/// Fetches the next version, or shows both.
fn next_version() {
    let s = app();
    loop {
        let Some(comparison) = &mut s.git_comparison else { return };
        let Some((id, target)) = comparison.wanted.last().cloned() else { break };
        if !id.is_empty() {
            crate::run_git(GitOp::Contents, &format!("cat-file blob {id}"));
            return;
        }
        comparison.wanted.pop();
        if !file_manager::write_file(&target, b"") {
            s.git_comparison = None;
            return failed();
        }
    }
    if let Some(done) = s.git_comparison.take() {
        show_difference(&done.left, &done.right, [&done.labels[0], &done.labels[1]]);
    }
}

/// Opens two files side by side.
pub fn show_difference(left: &str, right: &str, labels: [&str; 2]) {
    let s = app();
    let files = format!("\"{left}\" \"{right}\"");
    let labelled = format!("--ll \"{}\" --lr \"{}\" {files}", labels[0], labels[1]);
    let arguments = if labelled.len() + DIFF.len() < LONGEST_ARGUMENTS { labelled } else { files };
    let tid = anyos_std::process::spawn(DIFF, &format!("{DIFF} {arguments}"));
    if tid == u32::MAX {
        s.status.set_analysis_status(t("The files cannot be compared"));
    } else {
        // It stays open when anyOS Studio ends.
        anyos_std::process::detach(tid);
    }
}

/// Git has answered with a version.
pub fn version_arrived(data: &[u8], good: bool) {
    let s = app();
    let wanted = s.git_comparison.as_mut().and_then(|c| c.wanted.pop());
    let Some((_, target)) = wanted else { return };
    if !good || !file_manager::write_file(&target, data) {
        s.git_comparison = None;
        return failed();
    }
    next_version();
}

// ── Branches ───────────────────────────────────────────────────

/// Shows the branches to choose from.
pub fn branches() {
    if !git::handles_files(&app().git_state.root) {
        return app().status.set_analysis_status(t("Open a project with a repository in the Linux environment"));
    }
    crate::when_git_is_free(|| {
        if !crate::run_git(GitOp::Branches, branches::LIST) {
            failed();
        }
    });
}

/// Git has listed the branches.
pub fn choose_branch(output: &str, bad: bool) {
    if bad {
        return failed();
    }
    let list = branches::parse(output);
    let new = Row { label: t("New Branch...").into(), detail: String::new(), picked: false };
    let rows = list.iter().map(|b| Row { label: b.name.clone(), detail: b.date.clone(), picked: b.current });
    let rows = core::iter::once(new).chain(rows).collect();
    crate::ui::pick_dialog::show(t("Branches"), rows, false, move |chosen| {
        match chosen.and_then(|c| c.first().copied()) {
            Some(0) => new_branch(None),
            Some(row) => {
                if let Some(branch) = list.get(row - 1).filter(|b| !b.current) {
                    switch(branches::command(branch));
                }
            }
            None => {}
        }
    });
}

/// Asks for the name. The branch starts at this commit, else at the current
/// one.
pub fn new_branch(from: Option<String>) {
    let start = from.as_deref().map_or(app().git_state.branch.as_str(), super::commits::short);
    let text = crate::ui::input_dialog::Text {
        title: t("New Branch"),
        label: &tf("Name. It starts from {}.", &[&start]),
        value: "",
        accept: t("Create"),
    };
    crate::ui::input_dialog::show(text, move |typed| match branches::name(typed) {
        Some(name) => switch(format!("switch -c {name} {}", from.as_deref().unwrap_or("")).trim_end().into()),
        None => app().status.set_analysis_status(t("Git does not take this name for a branch")),
    });
}

fn switch(command: String) {
    // Git compares the files on the disk with the other branch.
    if !commands::save_project_files() {
        return;
    }
    app().git_switch = command;
    crate::when_git_is_free(|| {
        let command = core::mem::take(&mut app().git_switch);
        if !crate::run_git(GitOp::Switch, &command) {
            failed();
        }
    });
}

/// Git stays on the branch, mostly because of changes that are not committed.
pub fn not_switched(output: &str) {
    let s = app();
    s.output.clear();
    s.output.show_output();
    if output.contains("would be overwritten") {
        s.output.append_line(t("These changes would be lost on the other branch. Commit them or set them aside first."));
    }
    s.output.append(&git::readable(output));
    s.output.append_line(t("Git could not do this."));
}

// ── The last commit, and changes for later ─────────────────────

/// What is needed less often.
pub fn more() {
    if !git::handles_files(&app().git_state.root) {
        return app().status.set_analysis_status(t("Open a project with a repository in the Linux environment"));
    }
    let mut actions: Vec<(&str, fn())> = Vec::from([
        ("Commits...", (|| crate::ui::commits_window::show("")) as fn()),
        ("Merge Branch...", super::joins::choose),
        ("Change Last Commit...", ask_last_commit),
        ("Set Changes Aside", set_aside),
        ("Set Staged Changes Aside", set_staged_aside),
        ("Bring Changes Back...", ask_aside),
        ("Worktrees...", super::worktrees::choose),
        ("Remove Worktree...", super::worktrees::choose_to_remove),
    ]);
    if super::worktrees::has_submodules() {
        actions.push(("Load Submodules", super::worktrees::load_submodules));
    }
    if app().git_state.staged_count() == 0 {
        actions.retain(|a| a.0 != "Set Staged Changes Aside");
    }
    let rows = actions.iter().map(|a| Row { label: t(a.0).into(), detail: String::new(), picked: false }).collect();
    crate::ui::pick_dialog::show(t("Git"), rows, false, move |chosen| {
        if let Some(action) = chosen.and_then(|c| actions.get(*c.first()?)) {
            (action.1)();
        }
    });
}

pub fn ask_last_commit() {
    crate::when_git_is_free(|| {
        // Nothing for a commit that another repository has as well.
        if !crate::run_git(GitOp::LastCommit, "log -1 --format=%B HEAD --not --remotes") {
            failed();
        }
    });
}

/// Git has named the message of the last commit.
pub fn change_commit(output: &str, bad: bool) {
    let say = |text| app().status.set_analysis_status(text);
    if bad {
        return say(t("There is no commit yet"));
    }
    let message = output.trim();
    if message.is_empty() {
        return say(t("The last commit is already published"));
    }
    let (first, rest) = message.split_once('\n').unwrap_or((message, ""));
    let rest = String::from(rest);
    let text = crate::ui::input_dialog::Text {
        title: t("Change Last Commit"),
        label: t("Message. Staged changes are added to the commit."),
        value: first,
        accept: t("Change"),
    };
    crate::ui::input_dialog::show(text, move |typed| {
        if typed.trim().is_empty() {
            return app().status.set_analysis_status(t("Describe the change first"));
        }
        app().git_argument = format!("{}\n{rest}", typed.trim());
        crate::when_git_is_free(amend);
    });
}

pub fn amend() {
    let s = app();
    let process = GitProcess::amend(&s.config.git_path, &s.git_state.root, &s.git_argument);
    if !crate::start_git(GitOp::Amend, process) {
        failed();
    }
}

/// Puts all changes away. The files are as in the last commit then.
pub fn set_aside() {
    put_aside("stash push --include-untracked");
}

/// Only what is staged. The other changes stay.
fn set_staged_aside() {
    put_aside("stash push --staged");
}

fn put_aside(command: &str) {
    if commands::save_project_files() {
        app().git_argument = command.into();
        crate::when_git_is_free(set_aside_now);
    }
}

pub fn set_aside_now() {
    if !crate::run_git(GitOp::SetAside, &app().git_argument) {
        failed();
    }
}

pub fn was_set_aside(output: &str) {
    app().status.set_analysis_status(if output.contains("No local changes") {
        t("There are no changes to set aside")
    } else {
        t("Set aside")
    });
}

pub fn ask_aside() {
    crate::when_git_is_free(|| {
        if !crate::run_git(GitOp::Aside, "stash list --format=%gd%x09%ct%x09%gs") {
            failed();
        }
    });
}

/// Git has listed what was set aside.
pub fn choose_aside(output: &str, bad: bool) {
    if bad {
        return failed();
    }
    let list = super::blame::set_aside(output);
    if list.is_empty() {
        return app().status.set_analysis_status(t("No changes were set aside"));
    }
    let rows = list
        .iter()
        .map(|(_, label, seconds)| {
            let time = anyos_std::timezone::local(*seconds);
            Row { label: label.clone(), detail: anyos_std::i18n::date_time(&time), picked: false }
        })
        .collect();
    crate::ui::pick_dialog::show(t("Bring Changes Back"), rows, false, move |chosen| {
        let Some((id, ..)) = chosen.and_then(|c| list.get(*c.first()?)) else { return };
        if !commands::save_project_files() {
            return;
        }
        app().git_argument = format!("stash pop {id}");
        crate::when_git_is_free(|| {
            let command = core::mem::take(&mut app().git_argument);
            if !crate::run_git(GitOp::BringBack, &command) {
                failed();
            }
        });
    });
}

// ── Files changed by others ────────────────────────────────────

/// Loads open files again that Git or another program has changed. What the
/// user has typed stays.
pub fn reload_changed_files() {
    let s = app();
    for index in 0..s.file_mgr.count() {
        let file = &mut s.file_mgr.files[index];
        let stamp = file_manager::stamp(&file.path);
        if file.modified || file.is_untitled || stamp.is_none() || stamp == file.stamp {
            continue;
        }
        file.stamp = stamp;
        if super::designer::windows_forms::is_form_file(&file.path) {
            super::form_editor::is_current(&file.path);
        }
        let new = file_manager::read_file(&file.path).and_then(|data| String::from_utf8(data).ok());
        let (Some(new), Some(old)) = (new, assist::editor_text(index)) else { continue };
        let Some(editor) = s.editor_view.editor_widget(index).filter(|_| new != old) else { continue };
        let (row, column) = editor.cursor();
        editor.set_text(&new);
        editor.set_cursor(row, column);
        s.file_mgr.files[index].version += 1;
        commands::schedule_live_check(index);
    }
    side_editor::reload();
}

// ── Conflicts ──────────────────────────────────────────────────

/// Whether the file in the editor has or had conflicts of a merge.
fn conflicted() -> Option<(usize, ChangedFile)> {
    let s = app();
    let open = s.file_mgr.active_file()?;
    let file = s.git_state.changed_files.iter().find(|f| f.status == FileStatus::Conflicted && full_path(f) == open.path)?;
    Some((s.file_mgr.active, file.clone()))
}

/// Shows or hides the bar above the editor.
pub fn show_conflicts() {
    let s = app();
    let places = conflicted().map(|(index, _)| {
        let found = conflicts::find(&assist::editor_text(index).unwrap_or_default());
        let line = s.editor_view.get_cursor(index).0 as usize;
        (conflicts::at(&found, line), found.len())
    });
    s.editor_view.conflict_bar.show(places);
}

pub fn resolve(choice: Choice) {
    let s = app();
    let Some((index, _)) = conflicted() else { return };
    let Some(text) = assist::editor_text(index) else { return };
    let found = conflicts::find(&text);
    let line = s.editor_view.get_cursor(index).0 as usize;
    let Some(place) = conflicts::at(&found, line).map(|i| found[i]) else { return };
    let new = conflicts::resolve(&text, &place, choice);
    let Some(editor) = s.editor_view.editor_widget(index) else { return };
    editor.replace_range((place.start as u32, 0), (place.end as u32 + 1, 0), &new);
    editor.set_cursor(place.start as u32, 0);
    assist::changed(index);
    go_to_conflict(0);
}

/// To the place at the cursor, the one before (-1) or the next (1).
pub fn go_to_conflict(step: i32) {
    let s = app();
    let Some((index, _)) = conflicted() else { return };
    let found = conflicts::find(&assist::editor_text(index).unwrap_or_default());
    if let (Some(at), Some(editor)) = (
        conflicts::at(&found, s.editor_view.get_cursor(index).0 as usize),
        s.editor_view.editor_widget(index),
    ) {
        let next = (at as i32 + step).rem_euclid(found.len() as i32) as usize;
        let line = found[next].start as u32;
        editor.set_cursor(line, 0);
        editor.ensure_line_visible(line);
        editor.focus();
    }
    show_conflicts();
}

/// Shows both versions beside each other.
pub fn compare_conflicts() {
    if let Some((index, _)) = conflicted() {
        let line = app().editor_view.get_cursor(index).0 as usize;
        crate::ui::merge_window::show(index, line);
    }
}

/// Tells Git that the merge of this file is done.
pub fn finish_conflicts() {
    commands::save();
    crate::when_git_is_free(|| {
        if let Some((_, file)) = conflicted() {
            run("add -A", &file);
        }
    });
}

/// Opens the first file that a merge left with conflicts.
pub fn open_conflict() {
    let s = app();
    let file = s.git_state.changed_files.iter().find(|f| f.status == FileStatus::Conflicted).map(full_path);
    if let Some(file) = file.filter(|f| path::exists(f)) {
        commands::open_file(&file);
        commands::update_status();
        go_to_conflict(0);
    }
}

pub fn merging() -> bool {
    git::waiting(&app().git_state.root).is_some()
}
