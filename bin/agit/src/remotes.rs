//! Works with other computers: `remote`, `fetch`, `pull` and `push`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Oid, Repository};

use crate::repo_util::checkout_failed;

pub(crate) fn cmd_remote(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let subcmd = args.pos(1).unwrap_or("");

    match subcmd {
        "" => {
            // List remotes
            let verbose = args.has(b'v');
            if let Ok(remotes) = libgit::remote::list_remotes(&repo) {
                for r in &remotes {
                    if verbose {
                        anyos_std::println!("{}\t{} (fetch)", r.name, r.url);
                        anyos_std::println!("{}\t{} (push)", r.name, r.url);
                    } else {
                        anyos_std::println!("{}", r.name);
                    }
                }
            }
        }
        "add" => {
            if args.pos_count < 4 {
                anyos_std::println!("usage: git remote add <name> <url>");
                return;
            }
            let name = args.positional[2];
            let url = args.positional[3];
            if let Err(e) = libgit::remote::add_remote(&repo, name, url) {
                anyos_std::println!("fatal: {}", e);
            }
        }
        "remove" | "rm" => {
            if args.pos_count < 3 {
                anyos_std::println!("usage: git remote remove <name>");
                return;
            }
            if let Err(e) = libgit::remote::remove_remote(&repo, args.positional[2]) {
                anyos_std::println!("fatal: {}", e);
            }
        }
        "set-url" => {
            if args.pos_count < 4 {
                anyos_std::println!("usage: git remote set-url <name> <url>");
                return;
            }
            if let Err(e) = libgit::remote::set_url(&repo, args.positional[2], args.positional[3]) {
                anyos_std::println!("fatal: {}", e);
            }
        }
        _ => anyos_std::println!("error: unknown subcommand: {}", subcmd),
    }
}

pub(crate) fn cmd_fetch(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let remote_name = args.pos(1).unwrap_or("origin");
    let remote = match libgit::remote::get_remote(&repo, remote_name) {
        Ok(r) => r,
        Err(_) => {
            anyos_std::println!(
                "fatal: '{}' does not appear to be a git repository",
                remote_name
            );
            return;
        }
    };

    let url = match libgit::remote::GitUrl::parse(&remote.url) {
        Some(u) => u,
        None => {
            anyos_std::println!("fatal: invalid URL: {}", remote.url);
            return;
        }
    };

    anyos_std::println!("From {}", remote.url);

    // Discover remote refs
    let (remote_refs, caps) = match libgit::transport::discover_refs(&url, "git-upload-pack") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    // Determine what we need (refs we don't have or that changed)
    let mut wants = Vec::new();
    let mut haves = Vec::new();

    for rref in &remote_refs {
        if rref.name.starts_with("refs/heads/") {
            let local_ref = rref
                .name
                .replace("refs/heads/", &format!("refs/remotes/{}/", remote_name));
            let local_oid = libgit::refs::resolve_ref(&repo, &local_ref).ok();

            if local_oid.as_ref() != Some(&rref.oid) {
                wants.push(rref.oid);
                if let Some(oid) = local_oid {
                    haves.push(oid);
                }
            }
        }
    }

    if wants.is_empty() {
        anyos_std::println!("Already up to date.");
        return;
    }

    // Stream pack directly into repository
    match libgit::transport::fetch_pack_streamed_with_caps(&url, &wants, &haves, &repo, &caps) {
        Ok(_n) => {}
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    }

    // Update remote-tracking refs
    for rref in &remote_refs {
        if rref.name.starts_with("refs/heads/") {
            let branch = rref.name.strip_prefix("refs/heads/").unwrap();
            let local_ref = format!("refs/remotes/{}/{}", remote_name, branch);
            let _ = libgit::refs::update_ref(&repo, &local_ref, &rref.oid);
            anyos_std::println!(" * [updated]   {} -> {}/{}", branch, remote_name, branch);
        }
    }
}

pub(crate) fn cmd_pull(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    // Fetch first
    cmd_fetch(args);

    // Determine upstream branch
    let remote_name = args.pos(1).unwrap_or("origin");
    let branch = if args.pos_count >= 3 {
        String::from(args.positional[2])
    } else {
        repo.current_branch()
            .ok()
            .flatten()
            .unwrap_or_else(|| String::from("main"))
    };
    let remote_ref = format!("refs/remotes/{}/{}", remote_name, branch);

    let remote_oid = match libgit::refs::resolve_ref(&repo, &remote_ref) {
        Ok(oid) => oid,
        Err(_) => {
            anyos_std::println!("fatal: no tracking information for current branch");
            return;
        }
    };

    // Fast-forward merge
    match libgit::merge::fast_forward(&repo, &remote_oid) {
        Ok(libgit::merge::MergeResult::FastForward(oid)) => {
            anyos_std::println!("Updating..{}", oid.short());
            anyos_std::println!("Fast-forward");
            match libgit::checkout::checkout_head(&repo) {
                Ok(n) => {
                    anyos_std::println!(" {} file{} changed", n, if n != 1 { "s" } else { "" })
                }
                Err(e) => checkout_failed(&e),
            }
        }
        Ok(libgit::merge::MergeResult::UpToDate) => {
            anyos_std::println!("Already up to date.");
        }
        Ok(libgit::merge::MergeResult::Conflict(_)) | Err(_) => {
            anyos_std::println!("error: merge not possible (fast-forward only)");
        }
        _ => {}
    }
}

pub(crate) fn cmd_push(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let remote_name = args.pos(1).unwrap_or("origin");
    let remote = match libgit::remote::get_remote(&repo, remote_name) {
        Ok(r) => r,
        Err(_) => {
            anyos_std::println!(
                "fatal: '{}' does not appear to be a git repository",
                remote_name
            );
            return;
        }
    };

    let url = match libgit::remote::GitUrl::parse(&remote.url) {
        Some(u) => u,
        None => {
            anyos_std::println!("fatal: invalid URL: {}", remote.url);
            return;
        }
    };

    let branch = if args.pos_count >= 3 {
        String::from(args.positional[2])
    } else {
        repo.current_branch()
            .ok()
            .flatten()
            .unwrap_or_else(|| String::from("main"))
    };

    let local_oid = match repo.head() {
        Ok(oid) => oid,
        Err(_) => {
            anyos_std::println!("fatal: no commits to push");
            return;
        }
    };

    // Get remote's current ref (if any)
    let remote_ref = format!("refs/heads/{}", branch);
    let (remote_refs, _) = match libgit::transport::discover_refs(&url, "git-receive-pack") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let old_oid = remote_refs
        .iter()
        .find(|r| r.name == remote_ref)
        .map(|r| r.oid)
        .unwrap_or(Oid::ZERO);

    if old_oid == local_oid {
        anyos_std::println!("Everything up-to-date");
        return;
    }

    anyos_std::println!("Enumerating objects...");

    // Collect objects to send
    let exclude: Vec<Oid> = remote_refs.iter().map(|r| r.oid).collect();
    let objects = match repo.collect_objects(&local_oid, &exclude) {
        Ok(o) => o,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    anyos_std::println!("Counting objects: {}, done.", objects.len());

    // Build pack
    let pack_data = libgit::pack::build_pack(&objects);

    // Push
    let updates = alloc::vec![(old_oid, local_oid, format!("refs/heads/{}", branch))];
    match libgit::transport::push_pack(&url, &updates, &pack_data) {
        Ok(response) => {
            if response.contains("unpack ok") || response.contains("000eunpack ok") {
                anyos_std::println!("To {}", remote.url);
                anyos_std::println!(
                    "   {}..{}  {} -> {}",
                    old_oid.short(),
                    local_oid.short(),
                    branch,
                    branch
                );
            } else {
                anyos_std::println!("remote: {}", response.trim());
            }
        }
        Err(e) => anyos_std::println!("fatal: {}", e),
    }
}
