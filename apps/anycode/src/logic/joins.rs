//! Merging branches, and applying or reverting single commits.
use alloc::string::String;
use anyos_std::i18n::{t, tf};

use super::branches;
use super::git::{self, GitOp};
use super::join::{self, Join, Outcome};
use super::{commands, source_control};
use crate::app;
use crate::ui::commits_window;
use crate::ui::pick_dialog::{self, Row};

fn say(text: &str) {
    app().status.set_analysis_status(text);
}

/// Lists the branches to merge.
pub fn choose() {
    crate::when_git_is_free(|| {
        if !crate::run_git(GitOp::BranchesToMerge, branches::LIST) {
            say(t("Git could not do this."));
        }
    });
}

pub fn listed(output: &str, bad: bool) {
    let mut list = branches::parse(output);
    list.retain(|b| !b.current);
    if bad || list.is_empty() {
        return say(t(if bad { "Git could not do this." } else { "There is no other branch" }));
    }
    let rows = list.iter().map(|b| Row { label: b.name.clone(), detail: b.date.clone(), picked: false }).collect();
    pick_dialog::show(&tf("Merge Into {}", &[&app().git_state.branch]), rows, false, move |chosen| {
        if let Some(branch) = chosen.and_then(|c| list.get(*c.first()?)) {
            begin(Join::Merge, &branch.name, false);
        }
    });
}

pub fn begin(join: Join, what: &str, joins: bool) {
    if git::waiting(&app().git_state.root).is_some() {
        return say(t("Finish or cancel what has begun first"));
    }
    run(join.command(what, joins));
}

fn run(command: String) {
    // Git works with the files on the disk.
    if commands::save_project_files() {
        app().git_join = command;
        crate::when_git_is_free(start);
    }
}

fn start() {
    if !crate::run_git(GitOp::Join, &app().git_join) {
        say(t("Git could not do this."));
    }
}

/// Once more, now that Git knows who the author is.
pub fn again() {
    if git::waiting(&app().git_state.root).is_some() {
        app().git_join = "commit -q --no-edit".into();
    }
    start();
}

/// Git has answered.
pub fn ended(output: &str, failed: bool) {
    let s = app();
    let outcome = join::outcome(output, failed);
    if !matches!(outcome, Outcome::Done | Outcome::Nothing) {
        // It goes on in the main window.
        commits_window::close();
    }
    match outcome {
        Outcome::Done => say(""),
        Outcome::Nothing => {
            let text = t("Nothing to change, everything is here already");
            say(text);
            commits_window::say(text);
            // Git waits for an answer about a commit without changes.
            if let Some(join) = git::waiting(&s.git_state.root) {
                run(join.abort().into());
            }
        }
        Outcome::Conflicts => {
            s.git_pulled = true;
            say(t("Some files have conflicts to solve"));
        }
        Outcome::InTheWay | Outcome::Failed => {
            s.output.clear();
            s.output.show_output();
            if outcome == Outcome::InTheWay {
                s.output.append_line(t("Changes in these files would be lost."));
                s.output.append_line(t("Commit them or set them aside first."));
            }
            s.output.append(&git::readable(output));
            s.output.append_line(t("Git could not do this."));
        }
    }
}

/// Asks before the work on conflicts is lost.
pub fn ask_to_abort() {
    if git::waiting(&app().git_state.root).is_none() {
        return crate::when_git_is_free(crate::trigger_git_refresh);
    }
    crate::ui::confirm_dialog::show(
        t("Git"),
        t("Go back to the state before?"),
        t("The conflicts you have solved are lost."),
        t("Go Back"),
        || {
            if let Some(join) = git::waiting(&app().git_state.root) {
                run(join.abort().into());
            }
        },
    );
}

/// A new branch that starts at a commit.
pub fn branch_from(commit: &str) {
    source_control::new_branch(Some(commit.into()));
}
