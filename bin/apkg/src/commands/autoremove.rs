//! `apkg autoremove` — remove orphaned auto-installed dependencies.

use crate::db;
use anyos_std::{fs, println};

/// Execute `apkg autoremove`.
pub fn run(yes: bool) {
    let mut database = db::Database::load();
    let orphans: alloc::vec::Vec<alloc::string::String> = database
        .orphan_auto_packages()
        .iter()
        .map(|p| alloc::string::String::from(&p.name))
        .collect();

    if orphans.is_empty() {
        println!("No orphaned packages to remove.");
        return;
    }

    println!("The following auto-installed packages are no longer needed:");
    for name in &orphans {
        if let Some(pkg) = database.get(name) {
            println!("  {}-{}", pkg.name, pkg.version);
        }
    }

    if !yes && !super::confirmed() {
        println!("Aborted.");
        return;
    }

    let mut removed_count = 0u32;
    for name in &orphans {
        if let Some(pkg) = database.remove(name) {
            for file_path in &pkg.files {
                fs::unlink(file_path);
            }
            removed_count += 1;
        }
    }

    database.save();
    println!("{} package(s) removed.", removed_count);
}
