//! What the next commit contains: `add`, `rm` and `reset`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Commit, Index, Object, Repository};
use libgit::ignore::GitIgnore;
use libgit::index::IndexEntry;

pub(crate) fn cmd_add(args: &anyos_std::args::ParsedArgs) {
    // -A takes over every change, files that were deleted too.
    let all = args.has(b'A');
    if args.pos_count < 2 && !all {
        anyos_std::println!("usage: git add [-A] <file>...");
        return;
    }

    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let gitignore = GitIgnore::load(&repo).with_defaults();
    let mut index = Index::read(&repo).unwrap_or_else(|_| Index::new());

    if all && args.pos_count < 2 {
        let gone = |entry: &&IndexEntry| !repo.workdir_path(&entry.name).exists();
        let gone: Vec<String> = index.entries.iter().filter(gone).map(|entry| entry.name.clone()).collect();
        gone.iter().for_each(|path| index.remove(path));
        add_directory(&repo, &mut index, ".", &gitignore);
    }
    for i in 1..args.pos_count {
        let path = args.positional[i];
        if path == "." {
            add_directory(&repo, &mut index, ".", &gitignore);
        } else {
            let full_path = repo.workdir_path(path);
            let is_dir = std::fs::metadata(&full_path)
                .map(|m| m.is_dir())
                .unwrap_or(false);
            if is_dir {
                let rel = path.trim_end_matches('/');
                add_directory(&repo, &mut index, rel, &gitignore);
            } else {
                add_file(&repo, &mut index, path);
            }
        }
    }

    if let Err(e) = index.write(&repo) {
        anyos_std::println!("fatal: failed to write index: {}", e);
    }
}

fn add_file(repo: &Repository, index: &mut Index, path: &str) {
    let full_path = repo.workdir_path(path);
    let data = match std::fs::read(&full_path) {
        Ok(d) => d,
        Err(_) => {
            // File was deleted — remove from index
            index.remove(path);
            return;
        }
    };

    let obj = Object::blob(data.clone());
    match repo.write_object(&obj) {
        Ok(oid) => {
            let mode = if is_executable(&full_path) {
                0o100755
            } else {
                0o100644
            };
            let entry = IndexEntry::new(path, oid, mode, data.len() as u32);
            index.add(entry);
        }
        Err(e) => anyos_std::println!("error: {}", e),
    }
}

fn add_directory(repo: &Repository, index: &mut Index, dir: &str, gitignore: &GitIgnore) {
    let full_path = repo.workdir_path(dir);
    if let Ok(entries) = std::fs::read_dir(&full_path) {
        for entry in entries {
            if let Ok(entry) = entry {
                let name = match entry.file_name().to_str() {
                    Some(n) => String::from(n),
                    None => continue,
                };

                let rel_path = if dir == "." {
                    name.clone()
                } else {
                    format!("{}/{}", dir, name)
                };

                let ft = match entry.file_type() {
                    Ok(ft) => ft,
                    Err(_) => continue,
                };

                if gitignore.is_ignored(&rel_path, ft.is_dir()) {
                    continue;
                }

                if ft.is_dir() {
                    add_directory(repo, index, &rel_path, gitignore);
                } else if ft.is_file() {
                    add_file(repo, index, &rel_path);
                }
            }
        }
    }
}

fn is_executable(_path: &std::path::Path) -> bool {
    // anyOS doesn't have Unix-style executable bits in the same way
    false
}

pub(crate) fn cmd_rm(args: &anyos_std::args::ParsedArgs) {
    if args.pos_count < 2 {
        anyos_std::println!("usage: git rm <file>...");
        return;
    }

    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let mut index = Index::read(&repo).unwrap_or_else(|_| Index::new());

    for i in 1..args.pos_count {
        let path = args.positional[i];
        index.remove(path);
        let full_path = repo.workdir_path(path);
        let _ = std::fs::remove_file(&full_path);
        anyos_std::println!("rm '{}'", path);
    }

    let _ = index.write(&repo);
}

pub(crate) fn cmd_reset(_args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    // Simple reset: rebuild index from HEAD tree
    let head_oid = match repo.head() {
        Ok(o) => o,
        Err(_) => {
            anyos_std::println!("fatal: no HEAD");
            return;
        }
    };

    let commit_obj = match repo.read_object(&head_oid) {
        Ok(o) => o,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let commit = match Commit::parse(&commit_obj.data) {
        Some(c) => c,
        None => {
            anyos_std::println!("fatal: invalid commit");
            return;
        }
    };

    match libgit::checkout::build_index_from_tree(&repo, &commit.tree) {
        Ok(index) => {
            if let Err(e) = index.write(&repo) {
                anyos_std::println!("fatal: {}", e);
            } else {
                anyos_std::println!("Unstaged changes after reset:");
            }
        }
        Err(e) => anyos_std::println!("fatal: {}", e),
    }
}
