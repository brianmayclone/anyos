//! Names for commits: `branch`, `checkout` and `tag`.

use alloc::format;
use alloc::string::String;
use libgit::{Oid, Repository};

use crate::cli;
use crate::repo_util::checkout_failed;

pub(crate) fn cmd_branch(args: &anyos_std::args::ParsedArgs, tokens: &[String]) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    if cli::has_long_option(tokens, "--show-current") {
        if let Ok(Some(branch)) = repo.current_branch() {
            anyos_std::println!("{}", branch);
        }
        return;
    }

    if args.pos_count < 2 {
        let current = repo.current_branch().ok().flatten();
        if let Ok(branches) = repo.branches() {
            for branch in branches {
                let prefix = if current.as_deref() == Some(&branch) {
                    "\x1b[32m* "
                } else {
                    "  "
                };
                let suffix = if current.as_deref() == Some(&branch) {
                    "\x1b[0m"
                } else {
                    ""
                };
                anyos_std::println!("{}{}{}", prefix, branch, suffix);
            }
        }
    } else {
        let name = args.positional[1];
        let head_oid = match repo.head() {
            Ok(oid) => oid,
            Err(_) => {
                anyos_std::println!("fatal: not a valid object name: 'HEAD'");
                return;
            }
        };
        let _ = libgit::refs::update_ref(&repo, &format!("refs/heads/{}", name), &head_oid);
    }
}

pub(crate) fn cmd_checkout(args: &anyos_std::args::ParsedArgs) {
    if args.pos_count < 2 {
        anyos_std::println!("usage: git checkout <branch>");
        return;
    }

    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let target = args.positional[1];
    let create = args.has(b'b');

    if create {
        // Create and switch
        let head_oid = match repo.head() {
            Ok(oid) => oid,
            Err(_) => {
                anyos_std::println!("fatal: not a valid object name: 'HEAD'");
                return;
            }
        };
        let _ = libgit::refs::update_ref(&repo, &format!("refs/heads/{}", target), &head_oid);
        let _ = libgit::refs::update_head(&repo, target);
        anyos_std::println!("Switched to a new branch '{}'", target);
        return;
    }

    // Check if target is a branch
    let branch_ref = format!("refs/heads/{}", target);
    if libgit::refs::resolve_ref(&repo, &branch_ref).is_ok() {
        let _ = libgit::refs::update_head(&repo, target);
        match libgit::checkout::checkout_head(&repo) {
            Ok(n) => anyos_std::println!("Switched to branch '{}' ({} files)", target, n),
            Err(e) => checkout_failed(&e),
        }
    } else if let Some(oid) = Oid::from_hex(target) {
        // Detached HEAD
        let _ = libgit::refs::detach_head(&repo, &oid);
        anyos_std::println!("Note: switching to '{}'.", &target[..7.min(target.len())]);
        anyos_std::println!("You are in 'detached HEAD' state.");
    } else {
        anyos_std::println!(
            "error: pathspec '{}' did not match any branch or commit",
            target
        );
    }
}

pub(crate) fn cmd_tag(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    if args.pos_count < 2 {
        // List tags
        let tags_dir = repo.gitdir.join("refs/tags");
        if let Ok(entries) = std::fs::read_dir(&tags_dir) {
            for entry in entries {
                if let Ok(entry) = entry {
                    if let Some(name) = entry.file_name().to_str() {
                        anyos_std::println!("{}", name);
                    }
                }
            }
        }
    } else {
        // Create lightweight tag
        let tag_name = args.positional[1];
        let oid = match repo.head() {
            Ok(o) => o,
            Err(_) => {
                anyos_std::println!("fatal: no commits");
                return;
            }
        };
        let tag_ref = format!("refs/tags/{}", tag_name);
        if let Err(e) = libgit::refs::update_ref(&repo, &tag_ref, &oid) {
            anyos_std::println!("fatal: {}", e);
        }
    }
}
