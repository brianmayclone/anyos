//! `status`: what differs from the last commit.

use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Index, Object, Repository};
use libgit::ignore::GitIgnore;

use crate::{cli, status};

pub(crate) fn cmd_status(tokens: &[String]) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    if cli::has_long_option(tokens, "--porcelain") || cli::has_long_option(tokens, "--porcelain=v1")
    {
        status::print_porcelain(&repo);
        return;
    }

    match repo.current_branch() {
        Ok(Some(branch)) => anyos_std::println!("On branch {}", branch),
        Ok(None) => anyos_std::println!("HEAD detached"),
        Err(_) => anyos_std::println!("On branch (unknown)"),
    }

    let index = match Index::read(&repo) {
        Ok(index) => index,
        Err(e) => {
            anyos_std::println!("fatal: failed to read index: {}", e);
            return;
        }
    };
    let head_tree = status::head_tree_flat(&repo);
    let gitignore = GitIgnore::load(&repo).with_defaults();

    let mut staged_new: Vec<String> = Vec::new();
    let mut staged_modified: Vec<String> = Vec::new();
    let mut staged_deleted: Vec<String> = Vec::new();

    for entry in &index.entries {
        match head_tree.iter().find(|(n, _)| n == &entry.name) {
            Some((_, oid)) if *oid != entry.oid => staged_modified.push(entry.name.clone()),
            None => staged_new.push(entry.name.clone()),
            _ => {}
        }
    }
    for (name, _) in &head_tree {
        if index.find(name).is_none() {
            staged_deleted.push(name.clone());
        }
    }

    if !staged_new.is_empty() || !staged_modified.is_empty() || !staged_deleted.is_empty() {
        anyos_std::println!("\nChanges to be committed:");
        anyos_std::println!("  (use \"git reset HEAD <file>...\" to unstage)");
        for f in &staged_new {
            anyos_std::println!("\tnew file:   {}", f);
        }
        for f in &staged_modified {
            anyos_std::println!("\tmodified:   {}", f);
        }
        for f in &staged_deleted {
            anyos_std::println!("\tdeleted:    {}", f);
        }
    }

    let mut modified: Vec<String> = Vec::new();
    let mut deleted: Vec<String> = Vec::new();
    for entry in &index.entries {
        let full_path = repo.workdir_path(&entry.name);
        if let Ok(data) = std::fs::read(&full_path) {
            let obj = Object::blob(data);
            if obj.id() != entry.oid {
                modified.push(entry.name.clone());
            }
        } else {
            deleted.push(entry.name.clone());
        }
    }

    if !modified.is_empty() || !deleted.is_empty() {
        anyos_std::println!("\nChanges not staged for commit:");
        anyos_std::println!("  (use \"git add <file>...\" to update what will be committed)");
        for f in &modified {
            anyos_std::println!("\tmodified:   {}", f);
        }
        for f in &deleted {
            anyos_std::println!("\tdeleted:    {}", f);
        }
    }

    let mut untracked: Vec<String> = Vec::new();
    status::collect_untracked(&repo, &index, ".", &mut untracked, &gitignore);
    if !untracked.is_empty() {
        anyos_std::println!("\nUntracked files:");
        anyos_std::println!("  (use \"git add <file>...\" to include in what will be committed)");
        for f in &untracked {
            anyos_std::println!("\t{}", f);
        }
    }

    if staged_new.is_empty()
        && staged_modified.is_empty()
        && staged_deleted.is_empty()
        && modified.is_empty()
        && deleted.is_empty()
        && untracked.is_empty()
    {
        anyos_std::println!("\nnothing to commit, working tree clean");
    }
}
