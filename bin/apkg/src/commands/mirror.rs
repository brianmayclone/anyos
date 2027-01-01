//! `apkg mirror` — manage the mirror URL list.

use crate::config;
use anyos_std::println;

/// Execute `apkg mirror <subcommand> [args]`.
pub fn run(subcmd: &str, arg: &str) {
    match subcmd {
        "list" => list(),
        "add" => change(arg, true),
        "remove" => change(arg, false),
        _ => {
            println!("Usage: apkg mirror <list|add|remove> [url]");
        }
    }
}

/// List all configured mirrors.
fn list() {
    let mirrors = config::read_mirrors();
    if mirrors.is_empty() {
        println!("No mirrors configured.");
        println!("  use 'apkg mirror add <url>' to add a mirror");
        return;
    }

    println!("Configured mirrors:");
    for (i, url) in mirrors.iter().enumerate() {
        println!("  {}. {}", i + 1, url);
    }
}

fn change(url: &str, add: bool) {
    match config::change_mirror(url, add) {
        Ok(true) if add => println!("Mirror added: {}", url),
        Ok(true) => println!("Mirror removed: {}", url),
        Ok(false) if add => println!("Mirror already configured: {}", url),
        Ok(false) => println!("Mirror not found: {}", url),
        Err(message) => {
            println!("apkg: {}", message);
            anyos_std::process::exit(1);
        }
    }
}
