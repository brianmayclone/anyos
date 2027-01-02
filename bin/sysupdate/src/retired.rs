//! Files of earlier releases that this one no longer has. The updater only
//! adds and replaces files, and it is always the old one that runs, so the new
//! system does this after its first start (system/svc/src/prepare.rs).
//!
//! A file goes only if it is still exactly what a release had installed. What
//! somebody changed stays, and so does everything that is not in the list
//! (scripts/retired_files.py): people's own files can be in the same folders.
use super::Result;
use alloc::{string::String, vec, vec::Vec};
use anyos_std::{fs, log_info, log_warn, sys};
use libtls::crypto::sha256::Sha256;
use libupdate::{
    manifest::FileEntry,
    replacement::{matches, parents, stat},
};

const LIST: &str = "/System/retired-files";
/// Hash of the last list that was worked through
const DONE: &str = "/System/.retired-files";
/// The updater's lock. `init` removes it if the power fails here.
const LOCK: &str = "/System/.sysupdate";
/// Links of earlier releases and the program each of them led to. A manifest
/// has no links, so the list cannot name them.
const LINKS: &[(&str, &str)] = &[
    ("/System/bin/acargo", "ccargo"),
    ("/System/bin/anyrc", "crust"),
    ("/System/bin/cargo", "ccargo"),
    ("/System/bin/rustc", "crust"),
];

pub fn remove() -> Result<()> {
    let Some(list) = read(LIST)? else { return Ok(()) };
    let mut hash = Sha256::new();
    hash.update(list.as_bytes());
    let id = hex(&hash.finalize());
    if read(DONE)?.is_some_and(|done| done == id) {
        return Ok(());
    }
    // An update that waits for the next start comes first.
    if stat(LOCK)?.is_some() || fs::mkdir(LOCK) != 0 {
        return Err("busy");
    }
    let mut result = work(&list);
    fs::sync();
    if result.is_ok() {
        result = fs::write_bytes(DONE, id.as_bytes()).map_err(|_| "storage");
        fs::sync();
    }
    fs::unlink(LOCK);
    result
}

fn work(list: &str) -> Result<()> {
    let start = sys::uptime_ms();
    let files = parse(list)?;
    let mut buf = vec![0; 64 * 1024];
    let (mut gone, mut kept, mut failed) = (0, 0, false);
    // One name can have several lines, for the releases that changed it.
    for same in files.chunk_by(|a, b| a.path == b.path) {
        let path = same[0].path;
        match retire(same, &mut buf) {
            Ok(Some(true)) => gone += 1,
            Ok(Some(false)) => {
                kept += 1;
                log_warn!("Not removed, it was changed: {}", path);
            }
            Ok(None) => {}
            // A link or something else that no release had installed
            Err("unsupported") => {
                kept += 1;
                log_warn!("Not removed, it was changed: {}", path);
            }
            Err(_) => failed = true,
        }
    }
    for &(path, program) in LINKS {
        match retire_link(path, program) {
            Ok(removed) => gone += removed as usize,
            Err(_) => failed = true,
        }
    }
    if gone + kept != 0 {
        log_info!("Removed {} files of earlier releases, kept {}, {} ms", gone, kept, sys::uptime_ms().wrapping_sub(start));
    }
    if failed { Err("storage") } else { Ok(()) }
}

/// None: there is no such file. Some(false): it is not the one of a release.
fn retire(same: &[FileEntry], buf: &mut [u8]) -> Result<Option<bool>> {
    let path = same[0].path;
    parents(path, false, 0)?;
    if stat(path)?.is_none() {
        // The power may have failed before the folder was gone, too.
        empty_folders(path);
        return Ok(None);
    }
    for file in same {
        if matches(path, file, buf)? {
            if fs::unlink(path) != 0 {
                return Err("storage");
            }
            empty_folders(path);
            return Ok(Some(true));
        }
    }
    Ok(Some(false))
}

/// Only a link that still leads to our program, and only if that is gone.
fn retire_link(path: &str, program: &str) -> Result<bool> {
    let mut target = [0; 64];
    let len = fs::readlink(path, &mut target) as usize;
    if target.get(..len) != Some(program.as_bytes()) {
        return Ok(false);
    }
    let folder = path.rfind('/').map_or("", |end| &path[..=end]);
    match stat(&alloc::format!("{}{}", folder, program)) {
        Ok(None) => {}
        // A link under the name of our program is somebody's own, too.
        Ok(Some(_)) | Err("unsupported") => return Ok(false),
        Err(error) => return Err(error),
    }
    if fs::unlink(path) != 0 {
        return Err("storage");
    }
    Ok(true)
}

/// Folders that only held such files go with the last of them.
fn empty_folders(path: &str) {
    // /System/bin belongs to every system, but not /Applications/Name.app.
    let fixed = if path.starts_with("/Applications/") { 1 } else { 2 };
    let mut folder = path;
    while let Some(end) = folder.rfind('/') {
        folder = &folder[..end];
        if folder.matches('/').count() <= fixed {
            return;
        }
        if matches!(stat(folder), Ok(None)) {
            continue;
        }
        if !fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
            || fs::unlink(folder) != 0
        {
            return;
        }
    }
}

fn read(path: &str) -> Result<Option<String>> {
    match stat(path)? {
        Some(st) if st[0] == 0 && st[1] < 1 << 20 => fs::read_to_string(path).map(Some).map_err(|_| "storage"),
        Some(_) => Err("unsupported"),
        None => Ok(None),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| alloc::format!("{:02x}", b)).collect()
}

fn parse(list: &str) -> Result<Vec<FileEntry<'_>>> {
    super::manifest::entries(list.lines().filter(|line| !line.starts_with('#')))
}
