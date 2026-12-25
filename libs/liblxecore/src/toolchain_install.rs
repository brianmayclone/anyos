//! Install pinned toolchains below /opt. A new version is unpacked beside the
//! old one and only takes its place when it is complete.
use super::{daemon, ensure_rootfs_layout};
use crate::{
    config::LxeConfig,
    package::{self, InstallProgress},
    rootfs::{
        ensure_dir_recursive, file_size, linux_path_in_rootfs, path_exists_no_follow,
        path_is_symlink, write_bytes_atomic,
    },
    toolchain::{Archive, Toolchain, ALL, STAMP, WORK},
    toolchain_archive,
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{
    fs::{self, Read, Write},
    println, process,
};
use libtls::crypto::sha256::Sha256;

type Result<T> = core::result::Result<T, &'static str>;

const USAGE: &str = "expected <plan | install> <rust | node | coverage | dotnet | web | go>";
const FULL: &str = "Not enough disk space";
/// Files also take room for the rest of their last cluster.
const SPARE: u64 = 200 * 1024 * 1024;

struct Staged(String);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::unlink(&self.0);
    }
}

fn complete(toolchain: &Toolchain, folder: &str) -> bool {
    fs::read_to_string(&format!("{folder}/{STAMP}")).is_ok_and(|s| s.trim() == toolchain.version)
        && toolchain.programs.iter().all(|p| file_size(&format!("{folder}/{p}")) != 0)
}

pub(super) fn command(config: &mut LxeConfig, args: &[&str], verbose: bool) -> Result<()> {
    let [verb, name] = args else {
        return Err(USAGE);
    };
    let toolchain = ALL.iter().find(|t| t.name == *name).ok_or(USAGE)?;
    let folder = linux_path_in_rootfs(&config.rootfs, toolchain.folder);
    match *verb {
        "plan" => {
            if complete(toolchain, &folder) {
                println!("LXE-PLAN 0 0 0 0");
            } else {
                println!(
                    "LXE-PLAN {} {} 0 {}",
                    toolchain.archives.len(),
                    toolchain.download_size(),
                    toolchain.installed_size()
                );
            }
            Ok(())
        }
        "install" => install(config, toolchain, &folder, verbose),
        _ => Err(USAGE),
    }
}

fn install(config: &mut LxeConfig, toolchain: &Toolchain, folder: &str, verbose: bool) -> Result<()> {
    if config.apt_arch != "amd64" {
        return Err("only x86-64 is available");
    }
    let _lease = daemon::acquire_write(config, "toolchain").map_err(|_| "Linux base busy")?;
    ensure_rootfs_layout(config);
    let new = format!("{folder}.new");
    let old = format!("{folder}.old");
    let parent = folder.rsplit_once('/').map_or("", |p| p.0);
    if [folder, parent, &new, &old].iter().any(|p| path_is_symlink(p)) {
        return Err("unexpected link in place of the toolchain folder");
    }
    // Interrupted between the two renames at the end of an earlier run.
    if !path_exists_no_follow(folder) && complete(toolchain, &old) && fs::rename(&old, folder) != 0 {
        return Err("could not restore the previous toolchain");
    }
    if complete(toolchain, folder) {
        println!("{} {} is already installed.", toolchain.title, toolchain.version);
        return Ok(());
    }
    if path_exists_no_follow(folder) && !path_exists_no_follow(&format!("{folder}/{STAMP}")) {
        return Err("the folder of the toolchain exists and was not installed by lxe");
    }
    for rest in [&new, &old] {
        if path_exists_no_follow(rest) && !remove_tree(rest) {
            return Err("could not remove an interrupted installation");
        }
    }
    ensure_dir_recursive(parent);
    let largest = toolchain.archives.iter().map(|a| a.size as u64).max().unwrap_or(0);
    let room: u64 = toolchain.builds.iter().map(|b| b.room).sum();
    let needed = toolchain.installed_size() + largest.max(room) + SPARE;
    if fs::statfs(parent).is_some_and(|disk| disk.free_bytes < needed) {
        return Err(FULL);
    }
    if fs::mkdir(&new) != 0 {
        return Err("could not create the toolchain folder");
    }
    let result = fill(config, toolchain, &new, verbose);
    if result.is_err() {
        remove_tree(&new);
        return result;
    }
    if path_exists_no_follow(folder) && fs::rename(folder, &old) != 0 {
        return Err("could not replace the previous toolchain");
    }
    if fs::rename(&new, folder) != 0 {
        let _ = fs::rename(&old, folder);
        return Err("could not publish the toolchain");
    }
    remove_tree(&old);
    fs::sync();
    println!("{} {} is ready in {}.", toolchain.title, toolchain.version, toolchain.folder);
    Ok(())
}

fn fill(config: &LxeConfig, toolchain: &Toolchain, new: &str, verbose: bool) -> Result<()> {
    // Reported like packages: first all downloads, then unpacking.
    let mut staged = Vec::new();
    let mut progress = InstallProgress::new(verbose, toolchain.archives.len() as u32, "archives");
    let total = toolchain.download_size();
    let mut done = 0;
    package::report_progress("fetch", 0, total as usize);
    for archive in toolchain.archives {
        let path = Staged(format!("{}/lxe-{}-{}.archive", config.cache, process::getpid(), archive.name));
        if path_exists_no_follow(&path.0) {
            return Err("occupied staging path");
        }
        let url = toolchain.url(archive);
        println!("Get: {url} ({} bytes)", archive.size);
        if !package::download_url(config, &url, &path.0, &mut progress) {
            return Err(if progress.space_error.is_some() { FULL } else { "download failed" });
        }
        read_verified(archive, &path.0, false)?;
        staged.push(path);
        done += archive.size as u64;
        package::report_progress("fetch", done as usize, total as usize);
    }
    progress.finish();
    // Building takes at least as long as unpacking.
    let total = toolchain.unpacked_size() * (1 + toolchain.builds.len() as u64);
    let mut done = 0;
    package::report_progress("unpack", 0, total as usize);
    for (archive, path) in toolchain.archives.iter().zip(staged) {
        println!("Unpacking {} ...", archive.name);
        // Checked again: these are exactly the bytes that get unpacked.
        let data = read_verified(archive, &path.0, true)?;
        drop(path);
        unpack(toolchain, archive, data, new, &mut |bytes| {
            let before = done / (4 << 20);
            done += bytes;
            if done / (4 << 20) != before {
                package::report_progress("unpack", done as usize, total as usize);
            }
        })
        .ok_or("could not unpack a verified archive")?;
    }
    for (name, script) in toolchain.scripts {
        let path = format!("{new}/bin/{name}");
        if fs::write_bytes(&path, toolchain.starter(script).as_bytes()).is_err() {
            return Err("could not write a program of the toolchain");
        }
        let _ = fs::chmod(&path, crate::posix::encode(0o755, false));
    }
    build(config, toolchain, new)?;
    if !write_bytes_atomic(&format!("{new}/{STAMP}"), toolchain.version.as_bytes()) || !complete(toolchain, new) {
        return Err("the toolchain is incomplete");
    }
    package::report_progress("finish", 0, 0);
    Ok(())
}

/// Builds the programs that only come as sources.
fn build(config: &LxeConfig, toolchain: &Toolchain, new: &str) -> Result<()> {
    let env = linux_path_in_rootfs(&config.rootfs, "/usr/bin/env");
    for (done, build) in toolchain.builds.iter().enumerate() {
        package::report_progress("build", done, toolchain.builds.len());
        println!("Building {} ...", build.package);
        let arguments = toolchain.build_command(&format!("{}.new", toolchain.folder), build);
        if super::run_linux_process(config, "lxe toolchain", &env, &arguments) != Some(0) {
            return Err("could not build a program of the toolchain");
        }
    }
    let work = format!("{new}/{WORK}");
    if path_exists_no_follow(&work) && !remove_tree(&work) {
        return Err("could not remove what the build left");
    }
    Ok(())
}

fn read_verified(archive: &Archive, path: &str, keep: bool) -> Result<Vec<u8>> {
    let bad = "unexpected size or SHA-256 digest";
    if file_size(path) != archive.size {
        return Err(bad);
    }
    let mut data = Vec::new();
    if keep {
        data.try_reserve_exact(archive.size as usize)
            .map_err(|_| "not enough memory for the archive")?;
    }
    let mut input = fs::File::open(path).map_err(|_| "could not open the archive")?;
    let mut block = alloc::vec![0; 128 * 1024];
    let mut digest = Sha256::new();
    let mut size = 0u64;
    loop {
        let n = input.read(&mut block).map_err(|_| "could not read the archive")?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > archive.size as u64 {
            return Err(bad);
        }
        digest.update(&block[..n]);
        if keep {
            data.extend_from_slice(&block[..n]);
        }
    }
    if !archive.verify(size, &digest.finalize()) {
        return Err(bad);
    }
    Ok(data)
}

/// The folder is new and only written here under the lease, so there are no
/// links to follow. The archives cannot contain any.
fn unpack(
    toolchain: &Toolchain,
    archive: &Archive,
    data: Vec<u8>,
    folder: &str,
    written: &mut dyn FnMut(u64),
) -> Option<()> {
    toolchain_archive::visit(toolchain, archive, data, |rel, file, input| {
        let path = format!("{folder}/{rel}");
        if path.len() > 250 {
            return None;
        }
        let end = if file.folder { path.len() } else { path.rfind('/')? };
        for (at, _) in path.match_indices('/').chain([(path.len(), "")]) {
            if at > folder.len() && at <= end && !path_exists_no_follow(&path[..at]) {
                if fs::mkdir(&path[..at]) != 0 {
                    return None;
                }
            }
        }
        if file.folder {
            return Some(());
        }
        let mut output = fs::File::create(&path).ok()?;
        let mut left = file.size as usize;
        while left > 0 {
            let part = input.take(left.min(128 * 1024))?;
            if part.is_empty() {
                return None;
            }
            output.write_all(part).ok()?;
            left -= part.len();
        }
        drop(output);
        let mode = crate::posix::encode(file.mode as u16 & 0o777, false);
        let _ = fs::chmod(&path, mode);
        written(file.size);
        Some(())
    })
}

/// Removes a folder of this installer. Links are removed, not followed.
fn remove_tree(path: &str) -> bool {
    if !path_is_symlink(path) {
        let names: Vec<(String, bool)> = fs::read_dir(path)
            .map(|list| list.map(|e| (e.name.clone(), e.is_dir())).collect())
            .unwrap_or_default();
        for (name, dir) in names {
            if matches!(name.as_str(), "." | "..") {
                continue;
            }
            let child = format!("{path}/{name}");
            let ok = if dir { remove_tree(&child) } else { fs::unlink(&child) == 0 };
            if !ok {
                return false;
            }
        }
    }
    fs::unlink(path) == 0
}
