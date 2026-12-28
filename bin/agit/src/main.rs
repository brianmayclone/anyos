//! Version control: reads the command and calls the module that carries it out.

#![cfg_attr(not(feature = "host"), no_std)]
#![cfg_attr(not(feature = "host"), no_main)]

#[cfg(feature = "host")]
extern crate alloc;
extern crate std;

mod branches;
mod cli;
mod commit;
mod config;
mod history;
mod init_clone;
mod merge;
mod plumbing;
mod rebase;
mod remotes;
mod repo_util;
mod show_status;
mod staging;
mod stash;
mod status;

use crate::branches::{cmd_branch, cmd_checkout, cmd_tag};
use crate::commit::cmd_commit;
use crate::config::cmd_config;
use crate::history::{cmd_diff, cmd_log, cmd_show};
use crate::init_clone::{cmd_clone, cmd_init};
use crate::merge::cmd_merge;
use crate::plumbing::{cmd_cat_file, cmd_hash_object, cmd_rev_parse};
use crate::rebase::cmd_rebase;
use crate::remotes::{cmd_fetch, cmd_pull, cmd_push, cmd_remote};
use crate::show_status::cmd_status;
use crate::staging::{cmd_add, cmd_reset, cmd_rm};
use crate::stash::cmd_stash;

#[cfg(not(feature = "host"))]
anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let raw_args = cli::normalize_raw_args(raw);
    let tokens = anyos_std::args::tokenize(&raw_args);
    let args = anyos_std::args::parse(&raw_args, b"mn");

    // -v flag enables verbose output
    if args.has(b'v') {
        libgit::pack::set_verbose(true);
    }

    if args.pos_count == 0 {
        print_usage();
        return;
    }

    let cmd = args.positional[0];

    match cmd {
        "init" => cmd_init(&args),
        "clone" => cmd_clone(&args),
        "add" => cmd_add(&args),
        "status" => cmd_status(&tokens),
        "commit" => cmd_commit(&args),
        "log" => cmd_log(&args, &tokens),
        "diff" => cmd_diff(&tokens),
        "branch" => cmd_branch(&args, &tokens),
        "checkout" => cmd_checkout(&args),
        "merge" => cmd_merge(&args),
        "rebase" => cmd_rebase(&args),
        "stash" => cmd_stash(&args),
        "remote" => cmd_remote(&args),
        "fetch" => cmd_fetch(&args),
        "pull" => cmd_pull(&args),
        "push" => cmd_push(&args),
        "config" => cmd_config(&args),
        "tag" => cmd_tag(&args),
        "rm" => cmd_rm(&args),
        "reset" => cmd_reset(&args),
        "show" => cmd_show(&args),
        "rev-parse" => cmd_rev_parse(&args),
        "hash-object" => cmd_hash_object(&args),
        "cat-file" => cmd_cat_file(&tokens),
        _ => anyos_std::println!("git: '{}' is not a git command. See 'git --help'.", cmd),
    }
}

fn print_usage() {
    anyos_std::println!("usage: git <command> [<args>]");
    anyos_std::println!();
    anyos_std::println!("Repository commands:");
    anyos_std::println!("   init          Create an empty Git repository");
    anyos_std::println!("   clone         Clone a repository");
    anyos_std::println!();
    anyos_std::println!("Working tree commands:");
    anyos_std::println!("   add           Add file contents to the index");
    anyos_std::println!("   rm            Remove files from the working tree and index");
    anyos_std::println!("   status        Show the working tree status");
    anyos_std::println!("   diff          Show changes between commits, index, and working tree");
    anyos_std::println!("   checkout      Switch branches or restore working tree files");
    anyos_std::println!("   merge         Join histories (fast-forward supported)");
    anyos_std::println!("   rebase        Reapply commits on top of another base");
    anyos_std::println!("   stash         Save and restore working tree changes");
    anyos_std::println!("   reset         Reset current HEAD to the specified state");
    anyos_std::println!();
    anyos_std::println!("History commands:");
    anyos_std::println!("   commit        Record changes to the repository");
    anyos_std::println!("   log           Show commit logs");
    anyos_std::println!("   show          Show a commit");
    anyos_std::println!("   tag           Create, list, or delete tags");
    anyos_std::println!();
    anyos_std::println!("Branch commands:");
    anyos_std::println!("   branch        List, create, or delete branches");
    anyos_std::println!();
    anyos_std::println!("Remote commands:");
    anyos_std::println!("   remote        Manage remote repositories");
    anyos_std::println!("   fetch         Download objects and refs from a remote");
    anyos_std::println!("   pull          Fetch and integrate with local branch");
    anyos_std::println!("   push          Update remote refs and objects");
    anyos_std::println!();
    anyos_std::println!("Low-level commands:");
    anyos_std::println!("   config        Get and set repository or global options");
    anyos_std::println!("   rev-parse     Parse revision identifiers");
    anyos_std::println!("   hash-object   Compute object ID from a file");
    anyos_std::println!("   cat-file      Show object content, type, or size");
}
