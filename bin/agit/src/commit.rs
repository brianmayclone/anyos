//! `commit`: stores the prepared files with a message.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Commit, Index, Object, Repository};

use crate::repo_util;

pub(crate) fn cmd_commit(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let message = match args.opt(b'm') {
        Some(m) => String::from(m),
        None => {
            anyos_std::println!("error: switch 'm' requires a value");
            return;
        }
    };

    let index = match Index::read(&repo) {
        Ok(idx) => idx,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    if index.entries.is_empty() {
        anyos_std::println!("nothing to commit");
        return;
    }

    // Build recursive tree from index
    let tree_oid = match repo.write_tree_recursive(&index) {
        Ok(oid) => oid,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let parents = match repo.head() {
        Ok(oid) => alloc::vec![oid],
        Err(_) => Vec::new(),
    };

    let (name, email) = repo_util::get_user_info(&repo);
    if email == repo_util::NO_EMAIL {
        anyos_std::println!("fatal: Please tell me who you are: enter name and email under [user] in .git/config");
        anyos_std::process::exit(128);
    }
    let timestamp = repo_util::get_timestamp();
    let author_line = format!("{} <{}> {} +0000", name, email, timestamp);

    let commit = Commit {
        tree: tree_oid,
        parents,
        author: author_line.clone(),
        committer: author_line,
        message: message.clone(),
    };

    let obj = Object::commit(commit.serialize());
    let commit_oid = match repo.write_object(&obj) {
        Ok(oid) => oid,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    // Update ref
    match repo.current_branch() {
        Ok(Some(branch)) => {
            let _ = libgit::refs::update_ref(&repo, &format!("refs/heads/{}", branch), &commit_oid);
        }
        _ => {
            let _ = libgit::refs::detach_head(&repo, &commit_oid);
        }
    }

    let is_root = commit.parents.is_empty();
    let branch = repo
        .current_branch()
        .ok()
        .flatten()
        .unwrap_or_else(|| String::from("HEAD"));
    let file_count = index.entries.len();

    anyos_std::println!(
        "[{} {}] {}",
        if is_root {
            format!("{} (root-commit)", branch)
        } else {
            branch
        },
        commit_oid.short(),
        message,
    );
    anyos_std::println!(
        " {} file{} changed",
        file_count,
        if file_count != 1 { "s" } else { "" }
    );
}
