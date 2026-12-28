//! Starts a repository: `init` makes an empty one, `clone` fetches one from a
//! server.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libgit::{Oid, Repository};

pub(crate) fn cmd_init(args: &anyos_std::args::ParsedArgs) {
    let path = args.pos(1).unwrap_or(".");
    match Repository::init(path) {
        Ok(repo) => {
            anyos_std::println!(
                "Initialized empty Git repository in {}",
                repo.gitdir.display()
            );
        }
        Err(e) => anyos_std::println!("fatal: {}", e),
    }
}

pub(crate) fn cmd_clone(args: &anyos_std::args::ParsedArgs) {
    if args.pos_count < 2 {
        anyos_std::println!("usage: git clone <url> [<directory>]");
        return;
    }

    let url_str = args.positional[1];

    // Determine target directory from URL
    let target_dir = if args.pos_count >= 3 {
        String::from(args.positional[2])
    } else {
        // Extract repo name from URL
        let name = url_str.trim_end_matches('/').trim_end_matches(".git");
        let name = name.rsplit('/').next().unwrap_or("repo");
        String::from(name)
    };

    anyos_std::println!("Cloning into '{}'...", target_dir);

    let url = match libgit::remote::GitUrl::parse(url_str) {
        Some(u) => u,
        None => {
            anyos_std::println!("fatal: invalid URL: {}", url_str);
            return;
        }
    };

    // Step 1: Discover refs
    let (remote_refs, caps) = match libgit::transport::discover_refs(&url, "git-upload-pack") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    if remote_refs.is_empty() {
        anyos_std::println!("warning: remote has no refs");
    }

    // Step 2: Initialize local repository
    let repo = match Repository::init(&target_dir) {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    // Step 3: Add remote
    if let Err(e) = libgit::remote::add_remote(&repo, "origin", url_str) {
        anyos_std::println!("warning: failed to add remote: {}", e);
    }

    // Step 4: Determine which refs to fetch (all heads + HEAD)
    let wants: Vec<Oid> = remote_refs
        .iter()
        .filter(|r| r.name.starts_with("refs/heads/") || r.name == "HEAD")
        .map(|r| r.oid)
        .collect();

    if wants.is_empty() {
        anyos_std::println!("warning: no branches to fetch");
        return;
    }

    // Deduplicate wants
    let mut unique_wants = Vec::new();
    for w in &wants {
        if !unique_wants.contains(w) {
            unique_wants.push(*w);
        }
    }

    // Step 5+6: Stream pack data directly into repository (no buffering)
    match libgit::transport::fetch_pack_streamed_with_caps(&url, &unique_wants, &[], &repo, &caps) {
        Ok(_n) => {}
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    }

    // Step 7: Update remote refs
    for rref in &remote_refs {
        if rref.name.starts_with("refs/heads/") {
            let local_ref = rref.name.replace("refs/heads/", "refs/remotes/origin/");
            let _ = libgit::refs::update_ref(&repo, &local_ref, &rref.oid);
        }
    }

    // Step 8: Determine HEAD branch and checkout. Some hosts advertise stale
    // HEAD symrefs, so try sensible branch candidates before giving up.
    let mut checkout_candidates: Vec<String> = Vec::new();
    checkout_candidates.push(String::from("refs/heads/main"));
    if let Some(head_ref) = caps.symref_head.as_deref() {
        if head_ref.starts_with("refs/heads/")
            && !checkout_candidates
                .iter()
                .any(|candidate| candidate == head_ref)
        {
            checkout_candidates.push(String::from(head_ref));
        }
    }
    if !checkout_candidates
        .iter()
        .any(|candidate| candidate == "refs/heads/master")
    {
        checkout_candidates.push(String::from("refs/heads/master"));
    }
    for rref in &remote_refs {
        if rref.name.starts_with("refs/heads/")
            && !checkout_candidates
                .iter()
                .any(|candidate| candidate == &rref.name)
        {
            checkout_candidates.push(rref.name.clone());
        }
    }

    let mut checkout_done = false;
    let mut last_checkout_error: Option<libgit::repo::Error> = None;
    for head_ref in checkout_candidates {
        let Some(oid) = remote_refs
            .iter()
            .find(|r| r.name == head_ref)
            .map(|r| r.oid)
        else {
            continue;
        };
        let head_branch = head_ref.strip_prefix("refs/heads/").unwrap_or("main");
        let local_branch_ref = format!("refs/heads/{}", head_branch);
        let _ = libgit::refs::update_ref(&repo, &local_branch_ref, &oid);
        let _ = libgit::refs::update_head(&repo, head_branch);

        match libgit::checkout::checkout_head(&repo) {
            Ok(n) => {
                anyos_std::println!("Resolving deltas, checking out files ({})...", n);
                checkout_done = true;
                break;
            }
            Err(e) => {
                last_checkout_error = Some(e);
            }
        }
    }

    if !checkout_done {
        if let Some(e) = last_checkout_error {
            anyos_std::println!("warning: checkout failed: {}", e);
        } else {
            anyos_std::println!("warning: checkout failed: no branch refs advertised");
        }
    }

    anyos_std::println!("done.");
}
