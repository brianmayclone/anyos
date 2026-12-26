//! Permissions of the system folders of Linux. The preloaded image stores
//! folders with a mode in which every account may create names. For a service
//! that is installed later, somebody could prepare its folder that way.
use crate::{config::LxeConfig, posix, rootfs::FS_TYPE_DIRECTORY};
use alloc::{format, string::String};
use anyos_std::fs;

/// The mode of folders without an explicit one.
const OPEN: u32 = 0xFFF;

/// Only root creates names in these.
const FOLDERS: [&str; 15] = [
    "/etc", "/etc/profile.d", "/opt", "/srv", "/run", "/usr/local", "/usr/local/bin", "/usr/local/sbin",
    "/usr/local/lib", "/usr/local/share", "/var", "/var/backups", "/var/local", "/var/mail", "/var/run",
];
/// In these, also the folders directly below.
const PARENTS: [&str; 5] = ["/var/lib", "/var/cache", "/var/cache/apt", "/var/log", "/var/spool"];
/// Folders for the files of everybody.
const SHARED: [&str; 2] = ["/var/tmp", "/var/lock"];

/// Explicit modes of packages and administrators stay, and so do links.
fn close(path: &str, bits: u16) {
    let mut st = [0u32; 7];
    if fs::lstat(path, &mut st) == 0 && st[0] == FS_TYPE_DIRECTORY && st[2] & 1 == 0
        && st[3] == 0 && st[5] == OPEN && fs::chmod(path, posix::encode(bits, true)) != 0
    {
        anyos_std::println!("lxed: cannot close {}", path);
    }
}

pub fn close_system_folders(config: &LxeConfig) {
    let full = |path: &str| -> String { format!("{}{path}", config.rootfs) };
    for path in SHARED {
        close(&full(path), 0o1777);
    }
    for path in FOLDERS {
        close(&full(path), 0o755);
    }
    for path in PARENTS {
        let parent = full(path);
        close(&parent, 0o755);
        let Ok(list) = fs::read_dir(&parent) else { continue };
        for entry in list.filter(|e| e.is_dir() && !e.is_symlink && e.name != "." && e.name != "..") {
            close(&format!("{parent}/{}", entry.name), 0o755);
        }
    }
}
