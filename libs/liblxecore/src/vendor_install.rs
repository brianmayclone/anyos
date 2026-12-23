//! Install reviewed, large desktop packages without keeping their tarball,
//! decompressed contents and additional copies in the native process heap.
use super::{apt_install, daemon, ensure_rootfs_layout};
use crate::{
    config::LxeConfig,
    desktop,
    model::PackageInfo,
    package::{self, InstallProgress},
    rootfs::{
        copy_file, file_size, linux_path_in_rootfs, path_exists_no_follow, symlink_points_to,
    },
    vendor::{self, Package},
};
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use anyos_std::{
    fs::{self, Read, Write},
    println, process,
};
use libtls::crypto::sha256::Sha256;

type Result<T> = core::result::Result<T, &'static str>;

fn lease(config: &mut LxeConfig) -> Result<daemon::RuntimeLease> {
    daemon::acquire_write(config, "desktop-install").map_err(|error| {
        println!("lxe: {}", error);
        if error == daemon::NOT_RUNNING {
            "the Linux service is not running, restart anyOS"
        } else {
            "the Linux environment is not available"
        }
    })
}

struct Staged(String);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::unlink(&self.0);
    }
}

// Keep the compressed bytes. They are exactly the ones whose digest we check.
fn verify(app: &Package, path: &str) -> Result<alloc::vec::Vec<u8>> {
    let bad = "unexpected package size or SHA-256 digest";
    if file_size(path) != app.size {
        return Err(bad);
    }
    let mut input = fs::File::open(path).map_err(|_| "could not open package")?;
    let mut block = alloc::vec![0;128*1024];
    let mut payload = alloc::vec::Vec::new();
    payload
        .try_reserve_exact(app.size as usize)
        .map_err(|_| "insufficient memory for the compressed archive")?;
    let mut digest = Sha256::new();
    let mut total = 0u64;
    loop {
        let n = input
            .read(&mut block)
            .map_err(|_| "could not read package")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > app.size as u64 {
            return Err(bad);
        }
        digest.update(&block[..n]);
        payload.extend_from_slice(&block[..n]);
    }
    if !app.verify(total, &digest.finalize()) {
        return Err(bad);
    }
    Ok(payload)
}

/// Returns the paths of all files and folders, as they are in the package.
fn extract(config: &LxeConfig, data: &[u8]) -> Result<Vec<String>> {
    use crate::rootfs::{path_is_symlink, replace_with_temp_file};

    // Only the native installer writes files under its existing grant.
    // Do not follow pre-existing symlinks, including parent directories.
    let mut paths = Vec::new();
    crate::vendor_archive::visit(data, |rel, file, input| {
        paths.push(String::from(rel));
        let path = linux_path_in_rootfs(&config.rootfs, &format!("/{rel}"));
        // Native file calls cut longer paths off without an error.
        if path.len() > 255 || file.size > u32::MAX as u64 {
            return None;
        }
        let mut parent = config.rootfs.clone();
        let mut parts = rel.split('/').peekable();
        while let Some(part) = parts.next() {
            parent.push('/');
            parent.push_str(part);
            if path_is_symlink(&parent) {
                return None;
            }
            if parts.peek().is_some() || file.typeflag == b'5' {
                if !path_exists_no_follow(&parent) && fs::mkdir(&parent) != 0 {
                    return None;
                }
            }
        }
        if file.typeflag == b'5' {
            return Some(());
        }
        // One short name for all files: a suffix would not fit after some paths.
        let temp = Staged(format!("{}/.vendor.lxe-tmp", config.rootfs));
        if path_is_symlink(&temp.0) {
            return None;
        }
        let _ = fs::unlink(&temp.0);
        let mut output = fs::File::create(&temp.0).ok()?;
        let mut size = file.size as usize;
        while size > 0 {
            let chunk = input.take(size.min(128 * 1024))?;
            if chunk.is_empty() {
                return None;
            }
            output.write_all(chunk).ok()?;
            size -= chunk.len();
        }
        drop(output);
        if file_size(&temp.0) != file.size as u32 || !replace_with_temp_file(&temp.0, &path) {
            return None;
        }
        let mode = crate::posix::encode(file.mode as u16 & 0o777, false);
        let _ = fs::chmod(&path, mode);
        Some(())
    })
    .ok_or("could not extract the verified desktop archive")?;
    Ok(paths)
}

pub(super) fn install(config: &mut LxeConfig, args: &[&str], verbose: bool) -> Result<()> {
    let usage =
        "expected <claude-desktop | claude-code | chatgpt | code | slack-desktop | teams-web> [local.deb]";
    let (name, source) = match args {
        [name] => (*name, None),
        [name, path] if path.len() < 240 => (*name, Some(*path)),
        _ => return Err(usage),
    };
    if name == "teams-web" && source.is_none() {
        return install_teams_web(config, verbose);
    }
    let app = vendor::lookup(name).ok_or(usage)?;
    if config.apt_arch != "amd64" {
        return Err("only x86-64 packages are available");
    }
    let _lease = lease(config)?;
    ensure_rootfs_layout(config);
    let id = process::getpid();
    // Never pass a caller-controlled filename to a Linux command. Use the
    // same private copy for verification and extraction under the write lease.
    let guest = format!("/.lxe-desktop-{id}.deb");
    let path = linux_path_in_rootfs(&config.rootfs, &guest);
    if path.len() > 230 || path_exists_no_follow(&path) {
        return Err("invalid or occupied staging path");
    }
    let staged = Staged(path);
    let url = app.url();
    println!(
        "lxe: preparing {} {} ({} bytes)",
        name, app.version, app.size
    );
    if let Some(local) = source {
        if file_size(local) != app.size || !copy_file(local, &staged.0) {
            return Err("could not stage the selected file, check its version and size");
        }
    } else {
        let mut progress = InstallProgress::new(verbose, 1, "package");
        if !package::download_url(config, &url, &staged.0, &mut progress) {
            return Err("official download failed, a matching local .deb can also be supplied");
        }
        progress.finish();
    }
    let payload = verify(app, &staged.0)?;
    println!("lxe: verified SHA-256 for {}", name);
    if !apt_install(config, &app.packages(), true, verbose) {
        return Err("required Debian packages are missing");
    }
    if fs::statfs("/").is_some_and(|disk| {
        disk.free_bytes
            < app
                .installed_kib
                .max(if name == "slack-desktop" { 302020 } else { 0 })
                * 1024
    }) {
        return Err("insufficient free space for desktop files");
    }
    let link = linux_path_in_rootfs(&config.rootfs, &format!("/usr/bin/{}", app.command()));
    let target = format!("../{}/{}", app.folder, app.launcher);
    let occupied = if app.is_command() {
        !package::package_installed(config, name, &config.rootfs)
    } else {
        !symlink_points_to(&link, &target)
    };
    if path_exists_no_follow(&link) && occupied {
        return Err("desktop command is already occupied");
    }
    // The approval covers this program, not the Linux tools it could start.
    // Maintainer scripts and the APT source setup of the vendor are not used.
    let previous = files(config, name);
    let mut paths = extract(config, &payload)?;
    drop(staged);
    let mut manifest = String::new();
    let payload = app.payload();
    for rel in &payload {
        if file_size(&format!("{}/{rel}", config.rootfs)) == 0 {
            println!("lxe: missing {}", rel);
            return Err("incomplete desktop payload");
        }
        manifest.push_str(&format!("Path: {rel}\n"));
    }
    if app.is_command() {
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Claude Code\nExec=/usr/bin/{}\nIcon={}\nTerminal=true\nCategories=Development;\n",
            app.executable, app.icon
        );
        write_entry(config, app.desktop, &entry)?;
        paths.push(format!("usr/share/applications/{}", app.desktop));
    } else {
        // Some packages normally create the CLI alias in a maintainer script.
        if !path_exists_no_follow(&link) {
            let _ = fs::symlink(&target, &link);
        }
        if !symlink_points_to(&link, &target) {
            return Err("unexpected desktop command link");
        }
        paths.push(format!("usr/bin/{}", app.command()));
    }
    if desktop::lookup(config, app.desktop).is_none() {
        return Err("desktop command is unavailable");
    }
    if !desktop::sync(config, true) {
        return Err("could not publish desktop application");
    }
    let info = PackageInfo {
        package: name.into(),
        version: app.version.into(),
        filename: url,
        size: app.size as usize,
        installed_bytes: usize::try_from(app.installed_kib).ok().and_then(|n| n.checked_mul(1024)),
        md5: String::new(),
        depends: app
            .dependencies
            .split_ascii_whitespace()
            .collect::<alloc::vec::Vec<_>>()
            .join(", "),
        pre_depends: String::new(),
    };
    package::mark_installed(
        config,
        &info,
        &config.rootfs,
        payload.len() as u32,
        &manifest,
    );
    if !package::package_installed(config, name, &config.rootfs) {
        return Err("could not record installation");
    }
    // The record above names the files that are checked. Removing the
    // application and the next update need all of them.
    let mut list = String::new();
    for path in &paths {
        list.push_str(&format!("/{path}\n"));
    }
    if !crate::rootfs::write_bytes_atomic(&list_file(config, name), list.as_bytes()) {
        return Err("could not record the installed files");
    }
    let kept: BTreeSet<&String> = paths.iter().collect();
    let mut old: Vec<String> = previous.into_iter().filter(|p| !kept.contains(p)).collect();
    if !old.is_empty() {
        keep_shared(config, name, &mut old)?;
    }
    if !delete(config, app, &old) {
        println!("lxe: some files of the previous version are left");
    }
    fs::sync();
    println!("lxe: desktop package {} {} ready", name, app.version);
    Ok(())
}

fn list_file(config: &LxeConfig, name: &str) -> String {
    linux_path_in_rootfs(&config.rootfs, &format!("/var/lib/dpkg/info/{name}.list"))
}

/// Paths of an installed package. Linux programs could have changed the list,
/// so accept only what a vendor package can contain.
fn files(config: &LxeConfig, name: &str) -> Vec<String> {
    fs::read_to_string(&list_file(config, name))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| crate::vendor_archive::valid_path(line.strip_prefix('/')?))
        .map(String::from)
        .collect()
}

/// Leaves out the paths that another package lists as well.
fn keep_shared(config: &LxeConfig, name: &str, paths: &mut Vec<String>) -> Result<()> {
    let folder = linux_path_in_rootfs(&config.rootfs, "/var/lib/dpkg/info");
    let own = format!("{name}.list");
    let mut left: BTreeSet<String> = paths.drain(..).collect();
    for entry in fs::read_dir(&folder).map_err(|_| "could not read the list of packages")? {
        if entry.name == own || !entry.name.ends_with(".list") {
            continue;
        }
        let text = fs::read_to_string(&format!("{folder}/{}", entry.name))
            .map_err(|_| "could not read the list of packages")?;
        for line in text.lines() {
            left.remove(line.trim_start_matches('/'));
        }
    }
    paths.extend(left);
    Ok(())
}

/// Deletes files, then the folders of this application that are empty.
fn delete(config: &LxeConfig, app: &Package, paths: &[String]) -> bool {
    use crate::rootfs::path_is_symlink;
    let mut ok = true;
    let mut folders = Vec::new();
    for rel in paths {
        // Do not follow links in parent folders.
        let mut path = config.rootfs.clone();
        let mut parts = rel.split('/').peekable();
        let mut linked = false;
        while let Some(part) = parts.next() {
            path.push('/');
            path.push_str(part);
            linked |= parts.peek().is_some() && path_is_symlink(&path);
        }
        if linked || path.len() > 255 || !path_exists_no_follow(&path) {
            continue;
        }
        let mut stat = [0u32; 7];
        if !path_is_symlink(&path) && fs::stat(&path, &mut stat) == 0 && stat[0] == 1 {
            if app.owns_folder(rel) {
                folders.push(path);
            }
        } else if fs::unlink(&path) != 0 {
            println!("lxe: could not delete /{rel}");
            ok = false;
        }
    }
    folders.sort_unstable_by_key(|path| core::cmp::Reverse(path.len()));
    for path in folders {
        let empty = fs::read_dir(&path)
            .is_ok_and(|mut list| list.all(|e| matches!(e.name.as_str(), "." | "..")));
        if empty {
            let _ = fs::unlink(&path);
        }
    }
    ok
}

/// Removes an application. Debian packages it needed and the files in the
/// home folders, such as settings and sign-ins, stay.
pub(super) fn remove(config: &mut LxeConfig, args: &[&str]) -> Result<()> {
    let usage = "expected <claude-desktop | claude-code | chatgpt | code | slack-desktop>";
    let [name] = args else {
        return Err(usage);
    };
    let app = vendor::lookup(name).ok_or(usage)?;
    // Ask nobody to approve a change that cannot start.
    if daemon::status().is_ok_and(|now| now.active_processes != 0 || now.active_runs != 0) {
        return Err("LXE is busy. Close Linux apps and try again.");
    }
    let _lease = lease(config)?;
    let mut paths = files(config, name);
    if paths.is_empty() {
        return Err("the application is not installed");
    }
    keep_shared(config, name, &mut paths)?;
    if !desktop::unpublish(config, app.desktop) {
        return Err("could not remove the application from Applications");
    }
    // Keep the record if something is left, so that removing can be repeated.
    if !delete(config, app, &paths) {
        return Err("some files could not be deleted, close the application and try again");
    }
    if !package::mark_removed(config, name, &config.rootfs) {
        return Err("could not update the list of packages");
    }
    fs::sync();
    println!("lxe: removed {}", name);
    Ok(())
}

/// Adds a desktop entry of our own. Never replaces one of another package.
fn write_entry(config: &LxeConfig, id: &str, entry: &str) -> Result<()> {
    use crate::rootfs::{path_is_symlink, write_bytes_atomic};
    let mut path = config.rootfs.clone();
    for component in ["usr", "share", "applications", id] {
        path.push('/');
        path.push_str(component);
        if path_is_symlink(&path) {
            return Err("unexpected desktop path");
        }
        if component != id && !path_exists_no_follow(&path) && fs::mkdir(&path) != 0 {
            return Err("could not create the folder for desktop entries");
        }
    }
    if path_exists_no_follow(&path) {
        if fs::read_to_string(&path).ok().as_deref() != Some(entry) {
            return Err("desktop entry already occupied");
        }
    } else if !write_bytes_atomic(&path, entry.as_bytes()) {
        return Err("could not write desktop entry");
    }
    Ok(())
}

// No external URL, flags or package name can be supplied by a catalog.
fn install_teams_web(config: &mut LxeConfig, verbose: bool) -> Result<()> {
    const ID: &str = "teams-web.desktop";
    const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Microsoft Teams (Web)\nExec=/usr/bin/firefox-esr https://teams.microsoft.com/\nIcon=firefox-esr\nCategories=Network;Office;\n";
    let _lease = lease(config)?;
    ensure_rootfs_layout(config);
    if !apt_install(
        config,
        &["firefox-esr".into(), "ca-certificates".into()],
        true,
        verbose,
    ) {
        return Err("Firefox ESR installation failed");
    }
    write_entry(config, ID, ENTRY)?;
    if desktop::lookup(config, ID).is_none() || !desktop::sync(config, true) {
        return Err("could not publish Teams web shortcut");
    }
    println!("lxe: Teams web shortcut ready in Firefox ESR");
    Ok(())
}
