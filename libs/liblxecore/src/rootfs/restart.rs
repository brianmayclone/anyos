//! What programs left behind when the computer was switched off. Every Linux
//! starts with empty folders for running programs. Otherwise old locks and
//! sockets make programs believe that they are still running.
use super::{ensure_dir, FS_TYPE_DIRECTORY};
use crate::config::LxeConfig;
use alloc::{format, string::String};
use anyos_std::fs;

/// Where old temporary files wait until they are deleted.
fn waste(config: &LxeConfig) -> String {
    format!("{}/last-run", config.root)
}

/// Whether this is a folder itself, not a link to one. With its attributes.
fn folder(path: &str) -> Option<[u32; 7]> {
    let mut st = [0u32; 7];
    (fs::lstat(path, &mut st) == 0 && st[0] == FS_TYPE_DIRECTORY && st[2] & 1 == 0).then_some(st)
}

/// Call before the first Linux program since the start of the computer.
pub fn forget_last_run(config: &LxeConfig) {
    for (number, path) in ["/tmp", "/dev/shm"].into_iter().enumerate() {
        let path = format!("{}{path}", config.rootfs);
        let used = fs::read_dir(&path).is_ok_and(|mut list| list.any(|e| !matches!(e.name.as_str(), "." | "..")));
        let Some(st) = folder(&path).filter(|_| used) else { continue };
        ensure_dir(&waste(config));
        // Moving is quick, however much there is.
        let moved = (0..100).any(|try_| fs::rename(&path, &format!("{}/{}", waste(config), try_ * 2 + number)) == 0);
        if moved && fs::mkdir(&path) == 0 {
            let _ = fs::chown(&path, st[3] as u16, st[4] as u16);
            let _ = fs::chmod(&path, st[5] as u16);
        }
    }
    // The power can fail before the new folder is there. An ordinary account
    // cannot make it.
    if folder(&format!("{}/dev", config.rootfs)).is_some() {
        ensure_dir(&format!("{}/dev/shm", config.rootfs));
    }
    // Packages create their folders in /run only once, so these stay.
    for path in ["/run", "/var/run", "/var/lock"] {
        empty(&format!("{}{path}", config.rootfs), 0);
    }
}

/// Delete all files, but keep folders and links.
fn empty(path: &str, depth: u32) {
    if depth > 16 || folder(path).is_none() {
        return;
    }
    let Ok(list) = fs::read_dir(path) else { return };
    for entry in list {
        if entry.is_symlink || matches!(entry.name.as_str(), "." | "..") {
            continue;
        }
        let child = format!("{path}/{}", entry.name);
        if entry.is_dir() {
            empty(&child, depth + 1);
        } else {
            let _ = fs::unlink(&child);
        }
    }
}

/// Can take long. Also deletes what an earlier start did not get done.
pub fn delete_last_run(config: &LxeConfig) {
    if folder(&waste(config)).is_some() {
        super::remove_tree(&waste(config));
    }
}
