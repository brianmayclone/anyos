//! `apkg install` — install one or more packages with dependency resolution.

use crate::db::InstalledPackage;
use crate::{archive, config, db, index, resolve};
use alloc::format;
use alloc::string::String;
use anyos_std::{fs, println, process};

/// Execute `apkg install <names>`.
pub fn run(names: &[&str], yes: bool) {
    if names.is_empty() {
        println!("Usage: apkg install <package> [package...]");
        return;
    }

    let idx = match index::Index::load() {
        Some(i) => i,
        None => {
            println!("apkg: no package index found. Run 'apkg update' first.");
            return;
        }
    };

    let mut database = db::Database::load();

    // Resolve dependencies
    let plan = match resolve::resolve(names, &idx, &database) {
        Ok(p) => p,
        Err(e) => {
            println!("apkg: {}", e);
            return;
        }
    };

    if plan.is_empty() {
        println!("All requested packages are already installed and up to date.");
        return;
    }

    // Show install plan
    println!("The following packages will be installed:");
    let mut total_download: u64 = 0;
    let mut total_installed: u64 = 0;
    for item in &plan {
        if let Some(pkg) = idx.find(&item.name) {
            let auto_str = if item.auto { " [dependency]" } else { "" };
            println!(
                "  {}-{} ({}){}",
                pkg.name,
                pkg.version_str,
                format_size(pkg.size),
                auto_str
            );
            total_download += pkg.size;
            total_installed += pkg.size_installed;
        }
    }
    println!("Total download size: {}", format_size(total_download));
    println!("Total installed size: {}", format_size(total_installed));

    // Confirm
    if !yes {
        println!("Proceed? [Y/n] ");
        let mut buf = [0u8; 16];
        let n = fs::read(0, &mut buf);
        if n > 0 && n != u32::MAX {
            let answer = core::str::from_utf8(&buf[..n as usize])
                .unwrap_or("y")
                .trim();
            if answer == "n" || answer == "N" || answer == "no" {
                println!("Aborted.");
                return;
            }
        }
    }

    let mirrors = config::read_mirrors();
    if mirrors.is_empty() {
        println!("apkg: no mirrors configured");
        return;
    }

    let mut installed_count = 0u32;
    let mut failed = false;

    for item in &plan {
        let pkg = match idx.find(&item.name) {
            Some(p) => p,
            None => continue,
        };

        println!("Installing {}...", pkg.name);

        let files = match archive::install(pkg, &mirrors) {
            Ok(files) => files,
            Err(why) => {
                println!("apkg: {} was not installed: {}", pkg.name, why);
                failed = true;
                break;
            }
        };

        // Record in database
        let depends: alloc::vec::Vec<String> = pkg.depends.clone();
        database.add(InstalledPackage {
            name: String::from(&pkg.name),
            version: String::from(&pkg.version_str),
            files,
            depends,
            pkg_type: String::from(&pkg.pkg_type),
            auto: item.auto,
        });

        installed_count += 1;
    }

    if installed_count > 0 && !database.save() {
        println!("apkg: the list of installed packages could not be saved");
        failed = true;
    }
    println!("{} package(s) installed.", installed_count);
    if failed {
        process::exit(1);
    }
}

/// Format a byte size into a human-readable string.
fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!(
            "{}.{} MiB",
            bytes / (1024 * 1024),
            (bytes % (1024 * 1024)) * 10 / (1024 * 1024)
        )
    } else if bytes >= 1024 {
        format!("{}.{} KiB", bytes / 1024, (bytes % 1024) * 10 / 1024)
    } else {
        format!("{} B", bytes)
    }
}
