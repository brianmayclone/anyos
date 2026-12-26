//! Opens, creates and removes worktrees, and loads submodules.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use super::git::{self, GitOp};
use super::worktree_list::{self, Worktree};
use super::{branches, commands};
use crate::app;
use crate::ui::pick_dialog::{self, Row};
use crate::util::path;

/// As Git has listed them last.
static mut KNOWN: Vec<Worktree> = Vec::new();

fn known() -> &'static mut Vec<Worktree> {
    unsafe { &mut *core::ptr::addr_of_mut!(KNOWN) }
}

fn say(text: &str) {
    app().status.set_analysis_status(text);
}

fn ask(op: GitOp, command: &str) {
    if !crate::run_git(op, command) {
        say(t("Git could not do this."));
    }
}

/// Lists the worktrees to open one.
pub fn choose() {
    if !git::handles_files(&app().git_state.root) {
        return say(t("Open a project with a repository in the Linux environment"));
    }
    crate::when_git_is_free(|| ask(GitOp::Worktrees, worktree_list::LIST));
}

fn row(worktree: &Worktree) -> Row {
    let branch = if worktree.branch.is_empty() { t("No branch") } else { &worktree.branch };
    Row {
        label: branch.into(),
        detail: path::basename(&worktree.folder).into(),
        picked: worktree.folder == app().git_state.root,
    }
}

pub fn listed(output: &str, bad: bool) {
    if bad {
        return say(t("Git could not do this."));
    }
    *known() = worktree_list::parse(output);
    let new = Row { label: t("New Worktree...").into(), detail: String::new(), picked: false };
    let rows = core::iter::once(new).chain(known().iter().map(row)).collect();
    pick_dialog::show(t("Worktrees"), rows, false, |chosen| match chosen.and_then(|c| c.first().copied()) {
        Some(0) => crate::when_git_is_free(|| ask(GitOp::WorktreeBranches, branches::LIST)),
        Some(at) => {
            if let Some(worktree) = known().get(at - 1).filter(|w| w.folder != app().git_state.root) {
                commands::open_workspace(&worktree.folder, true);
            }
        }
        None => {}
    });
}

/// Git has listed the branches for a new worktree. One that another worktree
/// is on can't be used twice.
pub fn choose_branch(output: &str, bad: bool) {
    if bad {
        return say(t("Git could not do this."));
    }
    let mut list = branches::parse(output);
    list.retain(|b| !known().iter().any(|w| w.branch == b.name));
    let new = Row { label: t("New Branch...").into(), detail: String::new(), picked: false };
    let rows = list.iter().map(|b| Row { label: b.name.clone(), detail: b.date.clone(), picked: false });
    let rows = core::iter::once(new).chain(rows).collect();
    pick_dialog::show(t("New Worktree"), rows, false, move |chosen| match chosen.and_then(|c| c.first().copied()) {
        Some(0) => new_branch(),
        Some(at) => {
            if let Some(branch) = list.get(at - 1) {
                add(&branch.name, Some(branch));
            }
        }
        None => {}
    });
}

fn new_branch() {
    let text = crate::ui::input_dialog::Text {
        title: t("New Worktree"),
        label: &tf("Name of the branch. It starts from {}.", &[&app().git_state.branch]),
        value: "",
        accept: t("Create"),
    };
    crate::ui::input_dialog::show(text, |typed| match branches::name(typed) {
        Some(name) => add(&name, None),
        None => say(t("Git does not take this name for a branch")),
    });
}

fn add(name: &str, branch: Option<&branches::Branch>) {
    let Some(main) = known().iter().find(|w| w.main) else { return };
    let here = branch.filter(|b| b.remote).and_then(|_| name.split_once('/')).map_or(name, |n| n.1);
    let folder = worktree_list::folder(&main.folder, here, path::exists);
    // The user of the Linux environment may not create folders everywhere.
    anyos_std::fs::mkdir(&folder);
    let s = app();
    s.git_switch = worktree_list::add(&folder, name, branch);
    s.git_argument = folder;
    crate::when_git_is_free(|| {
        let command = core::mem::take(&mut app().git_switch);
        ask(GitOp::AddWorktree, &command);
    });
}

/// Deletes the folder of the last command if it is empty. The user of the
/// Linux environment may not do so everywhere.
fn delete_empty() -> bool {
    let folder = &app().git_argument;
    let empty = anyos_std::fs::read_dir(folder).is_ok_and(|mut all| !all.any(|e| !matches!(e.name.as_str(), "." | "..")));
    empty && anyos_std::fs::unlink(folder) == 0
}

/// Git could not fill the new folder.
pub fn not_added() {
    delete_empty();
}

/// Whether the worktree is gone, even if Git had to leave the empty folder.
pub fn removed(failed: bool) -> bool {
    if failed && !delete_empty() {
        return false;
    }
    let s = app();
    s.config.recent_projects.retain(|p| !p.starts_with(&s.git_argument) || p[s.git_argument.len()..].starts_with(|c| c != '/'));
    s.config.save_workspace();
    commands::update_status();
    true
}

/// The new folder is there and opens.
pub fn added() {
    let folder = core::mem::take(&mut app().git_argument);
    commands::open_workspace(&folder, true);
}

pub fn choose_to_remove() {
    crate::when_git_is_free(|| ask(GitOp::WorktreesToRemove, worktree_list::LIST));
}

pub fn listed_to_remove(output: &str, bad: bool) {
    if bad {
        return say(t("Git could not do this."));
    }
    let mut list = worktree_list::parse(output);
    list.retain(|w| !w.main && w.folder != app().git_state.root);
    if list.is_empty() {
        return say(t("There is no other worktree to remove"));
    }
    let rows = list.iter().map(row).collect();
    pick_dialog::show(t("Remove Worktree"), rows, false, move |chosen| {
        if let Some(worktree) = chosen.and_then(|c| list.get(*c.first()?)) {
            app().git_argument = worktree.folder.clone();
            crate::when_git_is_free(|| remove(false));
        }
    });
}

fn remove(anyway: bool) {
    let folder = &app().git_argument;
    let folder = folder.strip_prefix(super::workspace::LINUX).unwrap_or(folder);
    ask(GitOp::RemoveWorktree, &format!("worktree remove {}{folder}", if anyway { "--force " } else { "" }));
}

/// Git keeps a folder that has changes. True if this was the reason, then the
/// user is asked.
pub fn not_removed(output: &str) -> bool {
    if !output.contains("contains modified or untracked files") {
        return false;
    }
    let folder = app().git_argument.clone();
    crate::ui::confirm_dialog::show(
        t("Remove Worktree"),
        t("Remove it with its changes?"),
        &tf("What is not committed in {} will be lost. The branch stays.", &[&path::basename(&folder)]),
        t("Remove"),
        move || {
            app().git_argument = folder.clone();
            crate::when_git_is_free(|| remove(true));
        },
    );
    true
}

/// Whether the project brings other repositories along.
pub fn has_submodules() -> bool {
    path::exists(&path::join(&app().git_state.root, ".gitmodules"))
}

pub fn load_submodules() {
    crate::when_git_is_free(|| {
        const COMMAND: &str = "submodule update --init --recursive";
        if super::git_sign_in::run(GitOp::Submodules, COMMAND) {
            app().output.clear();
            app().output.append_line(&format!("$ git {COMMAND}"));
        }
    });
}
