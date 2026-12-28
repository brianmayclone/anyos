//! `stash`: puts changes aside and brings them back.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Index, Object, Repository};
use libgit::ignore::GitIgnore;

use crate::status;

pub(crate) fn cmd_stash(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let subcmd = args.pos(1).unwrap_or("push");
    match subcmd {
        "push" | "save" => stash_push(&repo, args),
        "list" => stash_list(&repo),
        "apply" => stash_apply(&repo, args.pos(2), false),
        "pop" => stash_apply(&repo, args.pos(2), true),
        "clear" => stash_clear(&repo),
        _ => anyos_std::println!("error: unknown stash subcommand: {}", subcmd),
    }
}

#[derive(Clone)]
struct StashEntry {
    path: String,
    data: Option<Vec<u8>>,
    remove_after_reset: bool,
}

fn stash_push(repo: &Repository, args: &anyos_std::args::ParsedArgs) {
    let include_untracked = args.has(b'u');
    let message = stash_message(args);
    let index = Index::read(repo).unwrap_or_else(|_| Index::new());
    let head_tree = status::head_tree_flat(repo);
    let mut entries = Vec::new();

    for entry in &index.entries {
        let head_oid = head_tree
            .iter()
            .find(|(name, _)| name == &entry.name)
            .map(|(_, oid)| *oid);
        let path = repo.workdir_path(&entry.name);
        match std::fs::read(&path) {
            Ok(data) => {
                let work_oid = Object::blob(data.clone()).id();
                if head_oid != Some(work_oid) || head_oid != Some(entry.oid) {
                    entries.push(StashEntry {
                        path: entry.name.clone(),
                        data: Some(data),
                        remove_after_reset: head_oid.is_none(),
                    });
                }
            }
            Err(_) => {
                if head_oid.is_some() || head_oid != Some(entry.oid) {
                    entries.push(StashEntry {
                        path: entry.name.clone(),
                        data: None,
                        remove_after_reset: false,
                    });
                }
            }
        }
    }

    if include_untracked {
        let gitignore = GitIgnore::load(repo).with_defaults();
        let mut untracked = Vec::new();
        status::collect_untracked(repo, &index, ".", &mut untracked, &gitignore);
        for path in &untracked {
            if let Ok(data) = std::fs::read(repo.workdir_path(path)) {
                entries.push(StashEntry {
                    path: path.clone(),
                    data: Some(data),
                    remove_after_reset: true,
                });
            }
        }
    }

    if entries.is_empty() {
        anyos_std::println!("No local changes to save");
        return;
    }

    let stash_dir = next_stash_dir(repo);
    if let Err(e) = std::fs::create_dir_all(stash_dir.join("files")) {
        anyos_std::println!("fatal: failed to create stash: {}", e);
        return;
    }

    let _ = std::fs::write(stash_dir.join("message"), message.as_bytes());
    let index_path = repo.gitdir.join("index");
    if index_path.exists() {
        let _ = std::fs::copy(&index_path, stash_dir.join("index"));
    }

    let mut deleted = String::new();
    let mut remove_after_reset = String::new();
    for entry in &entries {
        if !is_safe_repo_path(&entry.path) {
            continue;
        }
        if entry.remove_after_reset {
            remove_after_reset.push_str(&entry.path);
            remove_after_reset.push('\n');
        }
        match &entry.data {
            Some(data) => {
                let file_path = stash_dir.join("files").join(&entry.path);
                if let Some(parent) = file_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(file_path, data);
            }
            None => {
                deleted.push_str(&entry.path);
                deleted.push('\n');
            }
        }
    }
    let _ = std::fs::write(stash_dir.join("deleted"), deleted.as_bytes());
    let _ = std::fs::write(
        stash_dir.join("remove-after-reset"),
        remove_after_reset.as_bytes(),
    );

    if let Err(e) = libgit::checkout::checkout_head(repo) {
        anyos_std::println!("warning: failed to reset working tree: {}", e);
    }
    remove_paths(repo, &remove_after_reset);

    anyos_std::println!("Saved working directory and index state: {}", message);
}

fn stash_message(args: &anyos_std::args::ParsedArgs) -> String {
    if let Some(message) = args.opt(b'm') {
        return String::from(message);
    }
    if args.pos(1) == Some("save") && args.pos_count > 2 {
        return String::from(args.positional[2]);
    }
    String::from("WIP on working tree")
}

fn stash_list(repo: &Repository) {
    let dirs = stash_dirs(repo);
    for (idx, dir) in dirs.iter().rev().enumerate() {
        let message = std::fs::read_to_string(dir.join("message"))
            .unwrap_or_else(|_| String::from("WIP on working tree"));
        anyos_std::println!("stash@{{{}}}: {}", idx, message.trim());
    }
}

fn stash_apply(repo: &Repository, spec: Option<&str>, pop: bool) {
    let stash_dir = match select_stash_dir(repo, spec) {
        Some(path) => path,
        None => {
            anyos_std::println!("No stash entries found.");
            return;
        }
    };

    let files_dir = stash_dir.join("files");
    if let Err(e) = restore_stash_files(repo, &files_dir, &files_dir) {
        anyos_std::println!("fatal: failed to restore stash: {}", e);
        return;
    }

    if let Ok(deleted) = std::fs::read_to_string(stash_dir.join("deleted")) {
        remove_paths(repo, &deleted);
    }

    let saved_index = stash_dir.join("index");
    if saved_index.exists() {
        let _ = std::fs::copy(saved_index, repo.gitdir.join("index"));
    }

    if pop {
        let _ = std::fs::remove_dir_all(&stash_dir);
        anyos_std::println!("Dropped stash.");
    }
}

fn stash_clear(repo: &Repository) {
    let root = repo.gitdir.join("agit-stash");
    let _ = std::fs::remove_dir_all(root);
}

fn next_stash_dir(repo: &Repository) -> std::path::PathBuf {
    let root = repo.gitdir.join("agit-stash");
    let _ = std::fs::create_dir_all(&root);
    let mut next = 0usize;
    for dir in stash_dirs(repo) {
        if let Some(name) = path_file_name(&dir) {
            if let Ok(n) = name.parse::<usize>() {
                next = next.max(n + 1);
            }
        }
    }
    root.join(format!("{:06}", next))
}

#[cfg(feature = "host")]
fn path_file_name(path: &std::path::Path) -> Option<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(String::from)
}

#[cfg(not(feature = "host"))]
fn path_file_name(path: &std::path::Path) -> Option<String> {
    path.file_name().map(String::from)
}

fn stash_dirs(repo: &Repository) -> Vec<std::path::PathBuf> {
    let root = repo.gitdir.join("agit-stash");
    let mut dirs = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            if entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                dirs.push(entry.path());
            }
        }
    }
    dirs.sort();
    dirs
}

fn select_stash_dir(repo: &Repository, spec: Option<&str>) -> Option<std::path::PathBuf> {
    let dirs = stash_dirs(repo);
    if dirs.is_empty() {
        return None;
    }
    let newest_index = match spec {
        Some(s) if s.starts_with("stash@{") && s.ends_with('}') => {
            s[7..s.len() - 1].parse::<usize>().unwrap_or(0)
        }
        Some(s) => s.parse::<usize>().unwrap_or(0),
        None => 0,
    };
    let reverse_index = dirs.len().checked_sub(1 + newest_index)?;
    dirs.get(reverse_index).cloned()
}

fn restore_stash_files(
    repo: &Repository,
    root: &std::path::Path,
    dir: &std::path::Path,
) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            restore_stash_files(repo, root, &path)?;
            continue;
        }
        let rel = match path.strip_prefix(root) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let target = repo.workdir.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&path, &target)?;
    }
    Ok(())
}

fn remove_paths(repo: &Repository, paths: &str) {
    for path in paths.lines() {
        if path.is_empty() || !is_safe_repo_path(path) {
            continue;
        }
        let _ = std::fs::remove_file(repo.workdir_path(path));
    }
}

fn is_safe_repo_path(path: &str) -> bool {
    let p = std::path::Path::new(path);
    !p.is_absolute()
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}
