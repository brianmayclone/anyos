//! `merge`: joins two lines of work, file by file. The files of a commit as a
//! list are used by `rebase` as well.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Commit, Index, Object, ObjectType, Oid, Repository};
use libgit::index::IndexEntry;
use libgit::tree::parse_tree;

use crate::repo_util;

pub(crate) fn cmd_merge(args: &anyos_std::args::ParsedArgs) {
    if args.pos_count < 2 {
        anyos_std::println!("usage: git merge <commit>");
        return;
    }

    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let target_name = args.positional[1];
    let target = match repo_util::resolve_rev(&repo, target_name) {
        Some(oid) => oid,
        None => {
            anyos_std::println!("fatal: not something we can merge: {}", target_name);
            return;
        }
    };

    let before = repo.head().ok();
    match libgit::merge::fast_forward(&repo, &target) {
        Ok(libgit::merge::MergeResult::FastForward(oid)) => {
            print_fast_forward_checkout(&repo, before, oid);
        }
        Ok(libgit::merge::MergeResult::UpToDate) => {
            anyos_std::println!("Already up to date.");
        }
        Ok(libgit::merge::MergeResult::Conflict(paths)) => {
            anyos_std::println!("Automatic merge failed.");
            for path in &paths {
                anyos_std::println!("CONFLICT: {}", path);
            }
        }
        Ok(libgit::merge::MergeResult::MergeCommit(_)) => {}
        Err(_) => merge_three_way(&repo, &target),
    }
}

pub(crate) fn merge_fast_forward_or_explain(repo: &Repository, target: &Oid) {
    let before = repo.head().ok();
    match libgit::merge::fast_forward(repo, target) {
        Ok(libgit::merge::MergeResult::FastForward(oid)) => {
            print_fast_forward_checkout(repo, before, oid);
        }
        Ok(libgit::merge::MergeResult::UpToDate) => {
            anyos_std::println!("Already up to date.");
        }
        Ok(libgit::merge::MergeResult::Conflict(paths)) => {
            anyos_std::println!("Automatic merge failed.");
            for path in &paths {
                anyos_std::println!("CONFLICT: {}", path);
            }
        }
        Ok(libgit::merge::MergeResult::MergeCommit(_)) => {}
        Err(_) => {
            anyos_std::println!("fatal: non-fast-forward merge is not implemented yet");
        }
    }
}

fn print_fast_forward_checkout(repo: &Repository, before: Option<Oid>, oid: Oid) {
    if let Some(old) = before {
        anyos_std::println!("Updating {}..{}", old.short(), oid.short());
    } else {
        anyos_std::println!("Updating {}", oid.short());
    }
    anyos_std::println!("Fast-forward");
    match libgit::checkout::checkout_head(repo) {
        Ok(n) => anyos_std::println!(" {} file{} changed", n, if n != 1 { "s" } else { "" }),
        Err(e) => anyos_std::println!("warning: checkout failed: {}", e),
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct MergeFile {
    path: String,
    oid: Oid,
    mode: u32,
}

fn merge_three_way(repo: &Repository, target: &Oid) {
    let head = match repo.head() {
        Ok(oid) => oid,
        Err(_) => {
            merge_fast_forward_or_explain(repo, target);
            return;
        }
    };

    let base = match libgit::merge::merge_base(repo, &head, target) {
        Ok(Some(oid)) => oid,
        _ => {
            anyos_std::println!("fatal: refusing to merge unrelated histories");
            return;
        }
    };

    let base_commit = match read_commit(repo, &base) {
        Some(c) => c,
        None => {
            anyos_std::println!("fatal: invalid merge base");
            return;
        }
    };
    let head_commit = match read_commit(repo, &head) {
        Some(c) => c,
        None => {
            anyos_std::println!("fatal: invalid HEAD");
            return;
        }
    };
    let target_commit = match read_commit(repo, target) {
        Some(c) => c,
        None => {
            anyos_std::println!("fatal: invalid merge target");
            return;
        }
    };

    let base_files = tree_files_flat(repo, &base_commit.tree);
    let head_files = tree_files_flat(repo, &head_commit.tree);
    let target_files = tree_files_flat(repo, &target_commit.tree);
    let mut paths = Vec::new();
    collect_merge_paths(&mut paths, &base_files);
    collect_merge_paths(&mut paths, &head_files);
    collect_merge_paths(&mut paths, &target_files);

    let mut merged = Vec::new();
    let mut conflicts = Vec::new();
    for path in &paths {
        let base_file = find_merge_file(&base_files, path);
        let head_file = find_merge_file(&head_files, path);
        let target_file = find_merge_file(&target_files, path);

        let selected = if head_file == target_file {
            head_file.cloned()
        } else if base_file == head_file {
            target_file.cloned()
        } else if base_file == target_file {
            head_file.cloned()
        } else {
            conflicts.push(path.clone());
            None
        };

        if let Some(file) = selected {
            merged.push(file);
        }
    }

    if !conflicts.is_empty() {
        anyos_std::println!("Automatic merge failed.");
        for path in &conflicts {
            anyos_std::println!("CONFLICT: {}", path);
        }
        return;
    }

    let mut index = Index::new();
    for file in &merged {
        let size = repo
            .read_object(&file.oid)
            .map(|obj| obj.data.len() as u32)
            .unwrap_or(0);
        index.add(IndexEntry::new(&file.path, file.oid, file.mode, size));
    }

    let tree_oid = match repo.write_tree_recursive(&index) {
        Ok(oid) => oid,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let (name, email) = repo_util::get_user_info(repo);
    let timestamp = repo_util::get_timestamp();
    let author_line = format!("{} <{}> {} +0000", name, email, timestamp);
    let message = format!("Merge commit '{}'", target.short());
    let commit = Commit {
        tree: tree_oid,
        parents: alloc::vec![head, *target],
        author: author_line.clone(),
        committer: author_line,
        message,
    };

    let commit_oid = match repo.write_object(&Object::commit(commit.serialize())) {
        Ok(oid) => oid,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    match repo.current_branch() {
        Ok(Some(branch)) => {
            let _ = libgit::refs::update_ref(repo, &format!("refs/heads/{}", branch), &commit_oid);
        }
        _ => {
            let _ = libgit::refs::detach_head(repo, &commit_oid);
        }
    }

    if let Err(e) = index.write(repo) {
        anyos_std::println!("warning: failed to write index: {}", e);
    }
    match libgit::checkout::checkout_head(repo) {
        Ok(_) => anyos_std::println!("Merge made by the 'simple' strategy."),
        Err(e) => anyos_std::println!("warning: checkout failed: {}", e),
    }
}

pub(crate) fn read_commit(repo: &Repository, oid: &Oid) -> Option<Commit> {
    let obj = repo.read_object(oid).ok()?;
    if obj.obj_type != ObjectType::Commit {
        return None;
    }
    Commit::parse(&obj.data)
}

pub(crate) fn tree_files_flat(repo: &Repository, tree_oid: &Oid) -> Vec<MergeFile> {
    let mut out = Vec::new();
    collect_tree_files(repo, tree_oid, "", &mut out);
    out
}

fn collect_tree_files(repo: &Repository, tree_oid: &Oid, prefix: &str, out: &mut Vec<MergeFile>) {
    let tree_obj = match repo.read_object(tree_oid) {
        Ok(o) => o,
        Err(_) => return,
    };
    for entry in parse_tree(&tree_obj.data) {
        let path = if prefix.is_empty() {
            entry.name.clone()
        } else {
            format!("{}/{}", prefix, entry.name)
        };
        if entry.is_tree() {
            collect_tree_files(repo, &entry.oid, &path, out);
        } else {
            out.push(MergeFile {
                path,
                oid: entry.oid,
                mode: entry.mode,
            });
        }
    }
}

pub(crate) fn collect_merge_paths(paths: &mut Vec<String>, files: &[MergeFile]) {
    for file in files {
        if !paths.iter().any(|path| path == &file.path) {
            paths.push(file.path.clone());
        }
    }
}

pub(crate) fn find_merge_file<'a>(files: &'a [MergeFile], path: &str) -> Option<&'a MergeFile> {
    files.iter().find(|file| file.path == path)
}

pub(crate) fn set_merge_file(files: &mut Vec<MergeFile>, path: &str, file: Option<MergeFile>) {
    files.retain(|entry| entry.path != path);
    if let Some(file) = file {
        files.push(file);
        files.sort_by(|a, b| a.path.cmp(&b.path));
    }
}

pub(crate) fn write_files_tree(repo: &Repository, files: &[MergeFile]) -> Option<Oid> {
    let mut index = Index::new();
    for file in files {
        let size = repo
            .read_object(&file.oid)
            .map(|obj| obj.data.len() as u32)
            .unwrap_or(0);
        index.add(IndexEntry::new(&file.path, file.oid, file.mode, size));
    }
    match repo.write_tree_recursive(&index) {
        Ok(oid) => Some(oid),
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            None
        }
    }
}
