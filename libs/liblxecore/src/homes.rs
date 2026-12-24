//! Private folders of the accounts in /home of the Linux base. Only root may
//! create names there, so the service does it before a program starts.
use crate::{config::LxeConfig, posix, rootfs::ensure_dir_recursive};
use alloc::{format, string::String};
use anyos_std::fs;

const DIRECTORY: u32 = 1;
/// The mode of folders without an explicit one. Everybody can write there.
const OPEN: u32 = 0xFFF;
/// Programs of root run as this ordinary user, see bin/lxe/linux/user.c.
const DESKTOP_USER: u16 = 1000;

fn folder(path: &str) -> Option<[u32; 7]> {
    let mut st = [0u32; 7];
    (fs::lstat(path, &mut st) == 0 && st[0] == DIRECTORY && st[2] & 1 == 0).then_some(st)
}

/// Create the folders for the Linux and Android programs of an account.
/// Folders that belong to somebody already stay as they are.
pub fn prepare(config: &LxeConfig, uid: u16, gid: u16) {
    let home = format!("{}/home", config.rootfs);
    ensure_dir_recursive(&home);
    let Some(st) = folder(&home) else { return };
    // Nobody else may exchange a name while it is handed over.
    if st[3] == 0 && st[5] == OPEN {
        let _ = fs::chmod(&home, posix::encode(0o755, true));
    }
    let owner = if uid == 0 { (DESKTOP_USER, DESKTOP_USER) } else { (uid, gid) };
    hand_over(format!("{home}/lxe-{uid}"), owner);
    // Android programs of root make their folder with the rights of root.
    if uid != 0 {
        hand_over(format!("{home}/axe-{uid}"), owner);
    }
}

fn hand_over(path: String, (uid, gid): (u16, u16)) {
    let mut st = [0u32; 7];
    if fs::lstat(&path, &mut st) != 0 {
        if fs::mkdir(&path) != 0 {
            anyos_std::println!("lxed: cannot create {}", path);
            return;
        }
    } else if st[0] != DIRECTORY || st[2] & 1 != 0 || st[3] != 0 {
        return;
    }
    // Also completes a folder left behind by an interrupted start.
    if fs::chmod(&path, posix::encode(0o700, true)) != 0 || fs::chown(&path, uid, gid) != 0 {
        anyos_std::println!("lxed: cannot hand over {}", path);
    }
}
