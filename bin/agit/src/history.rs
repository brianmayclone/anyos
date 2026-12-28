//! Shows what was stored: `log`, `diff` and `show`.

use alloc::string::String;
use libgit::{Commit, Index, Object, ObjectType, Repository};
use libgit::tree::parse_tree;

use crate::{cli, repo_util, status};

pub(crate) fn cmd_log(args: &anyos_std::args::ParsedArgs, tokens: &[String]) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let max_count = args.opt_u32(b'n', 20) as usize;
    let oneline = cli::has_long_option(tokens, "--oneline");

    let mut oid = match repo.head() {
        Ok(oid) => oid,
        Err(_) => {
            anyos_std::println!("fatal: your current branch does not have any commits yet");
            return;
        }
    };

    for _ in 0..max_count {
        let obj = match repo.read_object(&oid) {
            Ok(o) => o,
            Err(_) => break,
        };
        if obj.obj_type != ObjectType::Commit {
            break;
        }
        let commit = match Commit::parse(&obj.data) {
            Some(c) => c,
            None => break,
        };

        if oneline {
            let subject = commit.message.lines().next().unwrap_or("");
            anyos_std::println!("{} {}", &oid.to_hex()[..7], subject);
        } else {
            anyos_std::println!("\x1b[33mcommit {}\x1b[0m", oid.to_hex());
            anyos_std::println!("Author: {}", commit.author);
            anyos_std::println!();
            for line in commit.message.lines() {
                anyos_std::println!("    {}", line);
            }
            anyos_std::println!();
        }

        if let Some(parent) = commit.parents.first() {
            oid = *parent;
        } else {
            break;
        }
    }
}

pub(crate) fn cmd_diff(tokens: &[String]) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let index = Index::read(&repo).unwrap_or_else(|_| Index::new());
    let cached =
        cli::has_long_option(tokens, "--cached") || cli::has_long_option(tokens, "--staged");

    if cached {
        let head_tree = status::head_tree_flat(&repo);

        for entry in &index.entries {
            let old_data = head_tree
                .iter()
                .find(|(name, _)| name == &entry.name)
                .and_then(|(_, oid)| repo.read_object(oid).ok())
                .map(|obj| obj.data)
                .unwrap_or_default();
            let new_data = match repo.read_object(&entry.oid) {
                Ok(obj) => obj.data,
                Err(_) => continue,
            };
            if old_data == new_data {
                continue;
            }
            print_text_diff(&entry.name, &old_data, &new_data);
        }

        for (name, oid) in &head_tree {
            if index.find(name).is_none() {
                let old_data = match repo.read_object(oid) {
                    Ok(obj) => obj.data,
                    Err(_) => continue,
                };
                print_text_diff(name, &old_data, &[]);
            }
        }
        return;
    }

    for entry in &index.entries {
        let full_path = repo.workdir_path(&entry.name);
        let workdir_data = match std::fs::read(&full_path) {
            Ok(d) => d,
            Err(_) => {
                let index_data = match repo.read_object(&entry.oid) {
                    Ok(o) => o.data,
                    Err(_) => continue,
                };
                print_text_diff(&entry.name, &index_data, &[]);
                continue;
            }
        };
        let workdir_obj = Object::blob(workdir_data.clone());
        if workdir_obj.id() == entry.oid {
            continue;
        }

        let index_data = match repo.read_object(&entry.oid) {
            Ok(o) => o.data,
            Err(_) => continue,
        };
        print_text_diff(&entry.name, &index_data, &workdir_data);
    }
}

fn print_text_diff(path: &str, old_data: &[u8], new_data: &[u8]) {
    let old_text = core::str::from_utf8(old_data).unwrap_or("");
    let new_text = core::str::from_utf8(new_data).unwrap_or("");
    let hunks = libgit::diff::unified_diff(old_text, new_text, 3);
    if !hunks.is_empty() {
        anyos_std::print!("{}", libgit::diff::format_diff(path, &hunks));
    }
}

pub(crate) fn cmd_show(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let rev = args.pos(1).unwrap_or("HEAD");
    let oid = repo_util::resolve_rev(&repo, rev);

    let oid = match oid {
        Some(o) => o,
        None => {
            anyos_std::println!("fatal: bad object {}", rev);
            return;
        }
    };

    let obj = match repo.read_object(&oid) {
        Ok(o) => o,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    match obj.obj_type {
        ObjectType::Commit => {
            let commit = match Commit::parse(&obj.data) {
                Some(c) => c,
                None => return,
            };
            anyos_std::println!("\x1b[33mcommit {}\x1b[0m", oid.to_hex());
            anyos_std::println!("Author: {}", commit.author);
            anyos_std::println!();
            for line in commit.message.lines() {
                anyos_std::println!("    {}", line);
            }
        }
        ObjectType::Blob => {
            if let Ok(text) = core::str::from_utf8(&obj.data) {
                anyos_std::print!("{}", text);
            } else {
                anyos_std::println!("(binary data, {} bytes)", obj.data.len());
            }
        }
        ObjectType::Tree => {
            let entries = parse_tree(&obj.data);
            for entry in &entries {
                anyos_std::println!(
                    "{:06o} {} {}\t{}",
                    entry.mode,
                    if entry.is_tree() { "tree" } else { "blob" },
                    entry.oid.short(),
                    entry.name
                );
            }
        }
        ObjectType::Tag => {
            if let Ok(text) = core::str::from_utf8(&obj.data) {
                anyos_std::print!("{}", text);
            }
        }
    }
}
