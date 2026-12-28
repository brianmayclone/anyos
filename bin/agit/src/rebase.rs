//! `rebase`: puts the own commits on top of another one.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Commit, Object, Oid, Repository};

use crate::repo_util;
use crate::merge::{
    MergeFile, collect_merge_paths, find_merge_file, merge_fast_forward_or_explain, read_commit,
    set_merge_file, tree_files_flat, write_files_tree,
};

pub(crate) fn cmd_rebase(args: &anyos_std::args::ParsedArgs) {
    if args.pos_count < 2 {
        anyos_std::println!("usage: git rebase <upstream>");
        return;
    }

    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let upstream_name = args.positional[1];
    let upstream = match repo_util::resolve_rev(&repo, upstream_name) {
        Some(oid) => oid,
        None => {
            anyos_std::println!("fatal: invalid upstream '{}'", upstream_name);
            return;
        }
    };

    let head = match repo.head() {
        Ok(oid) => oid,
        Err(_) => {
            anyos_std::println!("fatal: no commits yet");
            return;
        }
    };

    if head == upstream {
        anyos_std::println!("Current branch is up to date.");
        return;
    }

    match libgit::merge::is_ancestor(&repo, &head, &upstream) {
        Ok(true) => {
            anyos_std::println!("Fast-forwarding to {}", upstream.short());
            merge_fast_forward_or_explain(&repo, &upstream);
        }
        Ok(false) => match libgit::merge::is_ancestor(&repo, &upstream, &head) {
            Ok(true) => anyos_std::println!("Current branch is up to date."),
            _ => rebase_linear(&repo, &head, &upstream),
        },
        Err(e) => anyos_std::println!("fatal: {}", e),
    }
}

fn rebase_linear(repo: &Repository, head: &Oid, upstream: &Oid) {
    let base = match libgit::merge::merge_base(repo, head, upstream) {
        Ok(Some(oid)) => oid,
        _ => {
            anyos_std::println!("fatal: refusing to rebase unrelated histories");
            return;
        }
    };

    let commits = match collect_rebase_commits(repo, head, &base) {
        Ok(commits) => commits,
        Err(message) => {
            anyos_std::println!("fatal: {}", message);
            return;
        }
    };

    if commits.is_empty() {
        merge_fast_forward_or_explain(repo, upstream);
        return;
    }

    let upstream_commit = match read_commit(repo, upstream) {
        Some(commit) => commit,
        None => {
            anyos_std::println!("fatal: invalid upstream");
            return;
        }
    };

    let mut current_oid = *upstream;
    let mut current_files = tree_files_flat(repo, &upstream_commit.tree);

    for old_oid in &commits {
        let old_commit = match read_commit(repo, old_oid) {
            Some(commit) => commit,
            None => {
                anyos_std::println!("fatal: invalid commit {}", old_oid.short());
                return;
            }
        };
        let parent_oid = match old_commit.parents.first() {
            Some(oid) => *oid,
            None => {
                anyos_std::println!("fatal: cannot rebase root commit {}", old_oid.short());
                return;
            }
        };
        let parent_commit = match read_commit(repo, &parent_oid) {
            Some(commit) => commit,
            None => {
                anyos_std::println!("fatal: invalid parent {}", parent_oid.short());
                return;
            }
        };

        let parent_files = tree_files_flat(repo, &parent_commit.tree);
        let old_files = tree_files_flat(repo, &old_commit.tree);
        let rebased_files = match apply_commit_delta(&current_files, &parent_files, &old_files) {
            Ok(files) => files,
            Err(conflicts) => {
                anyos_std::println!("error: could not apply {}", old_oid.short());
                for path in &conflicts {
                    anyos_std::println!("CONFLICT: {}", path);
                }
                return;
            }
        };

        let tree_oid = match write_files_tree(repo, &rebased_files) {
            Some(oid) => oid,
            None => return,
        };
        let (_, email) = repo_util::get_user_info(repo);
        let timestamp = repo_util::get_timestamp();
        let committer = format!("agit <{}> {} +0000", email, timestamp);
        let new_commit = Commit {
            tree: tree_oid,
            parents: alloc::vec![current_oid],
            author: old_commit.author,
            committer,
            message: old_commit.message,
        };
        current_oid = match repo.write_object(&Object::commit(new_commit.serialize())) {
            Ok(oid) => oid,
            Err(e) => {
                anyos_std::println!("fatal: {}", e);
                return;
            }
        };
        current_files = rebased_files;
        anyos_std::println!("Applied {}", old_oid.short());
    }

    match repo.current_branch() {
        Ok(Some(branch)) => {
            let _ = libgit::refs::update_ref(repo, &format!("refs/heads/{}", branch), &current_oid);
        }
        _ => {
            let _ = libgit::refs::detach_head(repo, &current_oid);
        }
    }
    match libgit::checkout::checkout_head(repo) {
        Ok(_) => anyos_std::println!("Successfully rebased onto {}", upstream.short()),
        Err(e) => anyos_std::println!("warning: checkout failed: {}", e),
    }
}

fn collect_rebase_commits(
    repo: &Repository,
    head: &Oid,
    base: &Oid,
) -> Result<Vec<Oid>, &'static str> {
    let mut commits = Vec::new();
    let mut current = *head;
    while current != *base {
        let commit = read_commit(repo, &current).ok_or("invalid commit in rebase chain")?;
        if commit.parents.len() != 1 {
            return Err("can only rebase linear single-parent commits");
        }
        commits.push(current);
        current = commit.parents[0];
    }
    commits.reverse();
    Ok(commits)
}

fn apply_commit_delta(
    current_files: &[MergeFile],
    parent_files: &[MergeFile],
    commit_files: &[MergeFile],
) -> Result<Vec<MergeFile>, Vec<String>> {
    let mut paths = Vec::new();
    collect_merge_paths(&mut paths, parent_files);
    collect_merge_paths(&mut paths, commit_files);

    let mut result = current_files.to_vec();
    let mut conflicts = Vec::new();
    for path in &paths {
        let parent_file = find_merge_file(parent_files, path);
        let commit_file = find_merge_file(commit_files, path);
        if parent_file == commit_file {
            continue;
        }

        let current_file = find_merge_file(current_files, path);
        if current_file != parent_file && current_file != commit_file {
            conflicts.push(path.clone());
            continue;
        }

        set_merge_file(&mut result, path, commit_file.cloned());
    }

    if conflicts.is_empty() {
        Ok(result)
    } else {
        Err(conflicts)
    }
}
