//! Removes Debian packages that LXE installed, see removal.rs for the choice.
use super::{confirm_continue, daemon, finish_install, ensure_rootfs_layout};
use crate::{
    config::LxeConfig,
    desktop,
    index::PackageLookup,
    model::PackageInfo,
    package::{self, field_value, marker_field, parse_depends},
    removal::{self, Installed},
    rootfs::{linux_path_in_rootfs, path_exists_no_follow, path_is_symlink, write_bytes_atomic},
};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};
use anyos_std::{fs, println};

type Result<T> = core::result::Result<T, &'static str>;

// Not in apt's own list: our dpkg records name no dependencies, so
// "apt autoremove" would take libraries that are in use.
fn auto_file(config: &LxeConfig) -> String {
    format!("{}/auto-packages", config.db)
}

fn auto_packages(config: &LxeConfig) -> BTreeSet<String> {
    let text = fs::read_to_string(&auto_file(config)).unwrap_or_default();
    text.lines().filter(|line| !line.is_empty()).map(String::from).collect()
}

fn save_auto(config: &LxeConfig, names: &BTreeSet<String>) -> bool {
    let mut text = String::new();
    for name in names {
        text.push_str(name);
        text.push('\n');
    }
    write_bytes_atomic(&auto_file(config), text.as_bytes())
}

/// Call before an installation. Packages count as dependencies unless they
/// are asked for by name, now or later.
pub(super) fn note_install(config: &LxeConfig, new: &[&PackageInfo], requested: &[String]) {
    let old = auto_packages(config);
    let mut names = old.clone();
    // A name that only another package provides says nothing about that one.
    let clear = requested.iter().all(|name| {
        new.iter().any(|info| info.package == *name)
            || path_exists_no_follow(&package::installed_package_path(config, name, &config.rootfs))
    });
    if clear {
        names.extend(new.iter().map(|info| info.package.clone()));
    }
    for name in requested {
        names.remove(name);
    }
    if names != old && !save_auto(config, &names) {
        println!("lxe apt: could not record which packages are dependencies");
    }
}

/// All installed packages, and the names of those that LXE installed.
fn installed(config: &LxeConfig) -> Result<(Vec<Installed>, BTreeSet<String>)> {
    // Only the list says what a package provides under another name.
    let mut progress = package::InstallProgress::new(false, 0, "");
    let index = crate::apt_index::load_or_fetch(config, &mut progress)
        .ok_or("the package list is missing and could not be downloaded")?;
    let lookup = PackageLookup::new(&config.apt_arch, &index);
    let auto = auto_packages(config);
    let names = |raw: Option<String>| parse_depends(&raw.unwrap_or_default());
    let mut own = BTreeSet::new();
    let mut all = Vec::new();
    let folder = package::installed_db_dir(config, &config.rootfs);
    for entry in fs::read_dir(&folder).map_err(|_| "could not read the installed packages")? {
        if matches!(entry.name.as_str(), "." | "..") {
            continue;
        }
        let text = fs::read_to_string(&format!("{folder}/{}", entry.name))
            .map_err(|_| "could not read the installed packages")?;
        let Some(name) = marker_field(&text, "Package") else {
            continue;
        };
        let mut needs = parse_depends(marker_field(&text, "Depends").unwrap_or(""));
        needs.extend(parse_depends(marker_field(&text, "Pre-Depends").unwrap_or("")));
        let provides = lookup
            .find(name)
            .filter(|para| field_value(para, b"Package").as_deref() == Some(name))
            .map(|para| names(field_value(para, b"Provides")))
            .unwrap_or_default();
        own.insert(String::from(name));
        all.push(Installed {
            name: name.into(),
            needs,
            provides: provides.into_iter().flatten().collect(),
            auto: auto.contains(name),
        });
    }
    // Packages that dpkg installed in the Linux environment also need others.
    let status = fs::read_to_string(&linux_path_in_rootfs(&config.rootfs, "/var/lib/dpkg/status"))
        .map_err(|_| "could not read the installed packages")?;
    for para in status.split("\n\n").filter(|para| !package::dpkg_status_record_is_lxe(para)) {
        let raw = para.as_bytes();
        let Some(name) = field_value(raw, b"Package").filter(|name| !own.contains(name)) else {
            continue;
        };
        let mut needs = names(field_value(raw, b"Depends"));
        needs.extend(names(field_value(raw, b"Pre-Depends")));
        let provides = names(field_value(raw, b"Provides")).into_iter().flatten().collect();
        all.push(Installed { name, needs, provides, auto: false });
    }
    Ok((all, own))
}

fn parent(path: &str) -> &str {
    path.trim_start_matches('/').rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Leaves out the paths that a package other than `removed` lists as well.
pub(super) fn keep_shared(
    config: &LxeConfig,
    removed: &BTreeSet<&str>,
    paths: &mut Vec<String>,
) -> Result<()> {
    let folder = linux_path_in_rootfs(&config.rootfs, "/var/lib/dpkg/info");
    // Names that differ only in letter case are two files, if one of them has
    // a stored name. Otherwise they are the same file and stay, also when the
    // folder is written in another way, such as /bin and /usr/bin.
    let mut names = crate::case_names::CaseNames::load(&config.rootfs);
    let mut on_disk = |path: &str| {
        removal::same_file(&names.place(path.trim_start_matches('/'), false, |rel| {
            package::installed_payload_path_exists(&config.rootfs, rel)
        }))
    };
    let mut left: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in paths.drain(..) {
        left.entry(removal::same_file(&path)).or_default().push(path);
    }
    for entry in fs::read_dir(&folder).map_err(|_| "could not read the list of packages")? {
        let Some(name) = entry.name.strip_suffix(".list") else {
            continue;
        };
        if removed.contains(name.split(':').next().unwrap_or(name)) {
            continue;
        }
        let text = fs::read_to_string(&format!("{folder}/{}", entry.name))
            .map_err(|_| "could not read the list of packages")?;
        for line in text.lines() {
            if let Some(paths) = left.get_mut(&removal::same_file(line)) {
                let kept = on_disk(line);
                paths.retain(|path| parent(path) == parent(line) && on_disk(path) != kept);
            }
        }
    }
    paths.extend(left.into_values().flatten());
    Ok(())
}

/// Deletes files and links, then the folders that `owned` accepts if they
/// are empty. Never follows a link.
pub(super) fn delete(config: &LxeConfig, paths: &[String], owned: impl Fn(&str) -> bool) -> bool {
    let mut names = crate::case_names::CaseNames::load(&config.rootfs);
    let mut linked: BTreeMap<String, bool> = BTreeMap::new();
    let mut folders = BTreeSet::new();
    let mut ok = true;
    for rel in paths {
        let rel = names.place(rel, false, |rel| {
            package::installed_payload_path_exists(&config.rootfs, rel)
        });
        let mut outside = false;
        for (end, _) in rel.match_indices('/') {
            let folder = &rel[..end];
            let link = match linked.get(folder) {
                Some(link) => *link,
                None => {
                    let link = path_is_symlink(&format!("{}/{folder}", config.rootfs));
                    linked.insert(folder.into(), link);
                    link
                }
            };
            outside |= link;
            if !outside && owned(folder) {
                folders.insert(String::from(folder));
            }
        }
        let path = format!("{}/{rel}", config.rootfs);
        if outside || path.len() > 255 || !path_exists_no_follow(&path) {
            continue;
        }
        let mut stat = [0u32; 7];
        if !path_is_symlink(&path) && fs::stat(&path, &mut stat) == 0 && stat[0] == 1 {
            if owned(&rel) {
                folders.insert(rel);
            }
        } else if fs::unlink(&path) != 0 {
            println!("lxe: could not delete /{rel}");
            ok = false;
        }
    }
    let mut folders: Vec<String> = folders.into_iter().collect();
    folders.sort_unstable_by_key(|path| core::cmp::Reverse(path.len()));
    for rel in folders {
        let path = format!("{}/{rel}", config.rootfs);
        let empty = fs::read_dir(&path)
            .is_ok_and(|mut list| list.all(|e| matches!(e.name.as_str(), "." | "..")));
        if empty {
            let _ = fs::unlink(&path);
        }
    }
    ok
}

/// Settings in /etc and data in /var stay, as with "apt remove".
fn program_file(rel: &str) -> bool {
    matches!(rel.split('/').next(), Some("usr" | "bin" | "sbin" | "lib" | "lib64" | "opt"))
        && rel.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn marker(config: &LxeConfig, name: &str) -> String {
    fs::read_to_string(&package::installed_package_path(config, name, &config.rootfs))
        .unwrap_or_default()
}

pub(super) fn remove(config: &mut LxeConfig, targets: &[String], yes: bool) -> Result<()> {
    let first = targets.first().ok_or("missing package name")?;
    let _lease = daemon::acquire_write(config, "apt").map_err(|error| {
        println!("lxe apt: {}", error);
        "the Linux environment is not available"
    })?;
    ensure_rootfs_layout(config);
    let base = |name: &str| config.bootstrap_seed.iter().any(|seed| seed == name);
    if base(first) {
        return Err("This package belongs to the Linux base system.");
    }
    let (all, own) = installed(config)?;
    if !own.contains(first) {
        return Err("The app is not installed, or LXE did not install it.");
    }
    let wanted: Vec<&str> =
        targets.iter().map(String::as_str).filter(|name| own.contains(*name) && !base(name)).collect();
    let packages = removal::plan(&all, &wanted).map_err(|by| {
        println!("lxe apt: {} is still used by {}", first, by);
        "Another Linux app still needs this app."
    })?;
    println!("The following packages will be REMOVED:");
    for name in &packages {
        println!("  {}", name);
    }
    for name in wanted.iter().filter(|name| !packages.contains(*name)) {
        println!("{} stays, another package needs it.", name);
    }
    if !yes && !confirm_continue() {
        return Err("cancelled");
    }

    let mut paths: Vec<String> = Vec::new();
    for name in &packages {
        let text = marker(config, name);
        paths.extend(
            text.lines()
                .filter_map(|line| line.strip_prefix("Path: "))
                .filter(|rel| program_file(rel))
                .map(String::from),
        );
    }
    keep_shared(config, &packages, &mut paths)?;
    // Applications first: nobody should start one that is half removed.
    for rel in &paths {
        if let Some(id) = rel.strip_prefix("usr/share/applications/") {
            if id.ends_with(".desktop") && !id.contains('/') && !desktop::unpublish(config, id) {
                return Err("could not remove the application from Applications");
            }
        }
    }
    // Shared folders such as usr/lib stay, also if they become empty.
    if !delete(config, &paths, |rel| rel.starts_with("usr/") && rel.matches('/').count() >= 2) {
        return Err("some files could not be deleted, close all Linux apps and try again");
    }
    if !crate::alternatives::prune(&config.rootfs) {
        println!("lxe apt: could not update /etc/alternatives");
    }
    // The records go last, so that an interrupted removal can be repeated.
    for name in &packages {
        if !package::mark_removed(config, name, &config.rootfs) {
            return Err("could not update the list of packages");
        }
    }
    let mut auto = auto_packages(config);
    auto.retain(|name| !packages.contains(name.as_str()));
    let _ = save_auto(config, &auto);
    if !finish_install(config, true) {
        println!("lxe apt: could not refresh all caches");
    }
    println!("lxe apt: removed {} packages", packages.len());
    Ok(())
}
