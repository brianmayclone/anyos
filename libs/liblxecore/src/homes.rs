//! Private folders of the accounts in /home of the Linux base. Only root may
//! create names there, so the service does it before a program starts.
use crate::{config::LxeConfig, posix, rootfs::ensure_dir_recursive};
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;
use core::sync::atomic::{AtomicU32, Ordering};

pub mod administrator;
mod user_folders;

const DIRECTORY: u32 = 1;
/// The mode of folders without an explicit one. Everybody can write there.
const OPEN: u32 = 0xFFF;
/// Programs of root run as this user. No account can have its number, see
/// `linux_admin` in the kernel.
pub const ADMINISTRATOR: u16 = 59999;

fn folder(path: &str) -> Option<[u32; 7]> {
    let mut st = [0u32; 7];
    (fs::lstat(path, &mut st) == 0 && st[0] == DIRECTORY && st[2] & 1 == 0).then_some(st)
}

/// Nobody else may exchange a name in `/home` while it is handed over.
fn close_home(config: &LxeConfig) -> bool {
    let home = format!("{}/home", config.rootfs);
    ensure_dir_recursive(&home);
    let Some(st) = folder(&home) else { return false };
    if st[3] == 0 && st[5] == OPEN {
        let _ = fs::chmod(&home, posix::encode(0o755, true));
    }
    true
}

/// Create the folders for the Linux and Android programs of an account.
/// Folders that belong to somebody already stay as they are.
pub fn prepare(config: &LxeConfig, uid: u16, gid: u16) {
    if !close_home(config) {
        return;
    }
    // The kernel shows the folder of the account there.
    ensure_dir_recursive(&format!("{}/Users", config.rootfs));
    let home = format!("{}/home", config.rootfs);
    let owner = if uid == 0 { (ADMINISTRATOR, ADMINISTRATOR) } else { (uid, gid) };
    let own = format!("{home}/lxe-{uid}");
    hand_over(own.clone(), owner);
    user_folders::prepare(&own, owner);
    // Android programs of root make their folder with the rights of root.
    if uid != 0 {
        hand_over(format!("{home}/axe-{uid}"), owner);
    }
}

/// Only the owner may change the folder, and its owner can.
fn private(st: &[u32; 7], uid: u16) -> bool {
    st[3] == u32::from(uid) && posix::shown(st[5] as u16, true) & 0o222 == 0o200
}

/// Whether programs of this account may read their settings in its home
/// folder. The kernel checks the same before it names the folder to them.
pub fn usable(config: &LxeConfig, uid: u16) -> bool {
    if folder(&config.rootfs).is_none() {
        return true; // Not installed. The caller has its own message for that.
    }
    let path = if uid == 0 { format!("{}/root", config.rootfs) } else { format!("{}/home/lxe-{uid}", config.rootfs) };
    folder(&path).is_some_and(|st| private(&st, uid))
}

/// Whether the folder of an account in `/home` is there. That of root belongs
/// to the user as whom its programs run.
pub(crate) fn ready(config: &LxeConfig, uid: u16) -> bool {
    let owner = if uid == 0 { ADMINISTRATOR } else { uid };
    folder(&format!("{}/home/lxe-{uid}", config.rootfs)).is_some_and(|st| private(&st, owner))
}

/// Where the old content of `/root` stays. No program looks there by itself.
const KEPT: &str = "older-files";

/// `/root` belongs to root alone, like the home folder of any account. Versions
/// before used it for the programs of all accounts. Files of other accounts go
/// to their own home folder, the others into a folder that nothing reads by
/// itself.
pub fn close_root(config: &LxeConfig) {
    close_home(config);
    let root = format!("{}/root", config.rootfs);
    if fs::lstat(&root, &mut [0u32; 7]) != 0 {
        let _ = fs::mkdir(&root);
    }
    let Some(st) = folder(&root) else {
        anyos_std::println!("lxed: {} is no folder", root);
        return;
    };
    if private(&st, 0) {
        return;
    }
    // Closed first. Only the final mode says that everything is sorted, so an
    // interrupted run goes on at the next start.
    if fs::chown(&root, 0, 0) != 0 || fs::chmod(&root, posix::encode(0o500, true)) != 0 {
        anyos_std::println!("lxed: cannot close {}", root);
        return;
    }
    MOVED.store(0, Ordering::Relaxed);
    if move_foreign(config, &root) && keep_rest(&root) {
        let _ = fs::chmod(&root, posix::encode(0o700, true));
    }
    anyos_std::println!("lxed: moved {} entries out of {}", MOVED.load(Ordering::Relaxed), root);
}

fn names(dir: &str) -> Option<Vec<String>> {
    Some(fs::read_dir(dir).ok()?.map(|e| e.name).filter(|n| n != "." && n != "..").collect())
}

fn move_foreign(config: &LxeConfig, dir: &str) -> bool {
    let Some(names) = names(dir) else { return false };
    let mut done = true;
    for name in names {
        let path = format!("{dir}/{name}");
        let mut st = [0u32; 7];
        if fs::lstat(&path, &mut st) != 0 {
            done = false;
        } else if st[3] != 0 {
            done &= move_home(config, &path, &name, st[3] as u16, st[4] as u16);
        } else if st[0] == DIRECTORY && st[2] & 1 == 0 {
            done &= move_foreign(config, &path);
        }
    }
    done
}

fn move_home(config: &LxeConfig, path: &str, name: &str, uid: u16, gid: u16) -> bool {
    prepare(config, uid, gid);
    if !usable(config, uid) {
        anyos_std::println!("lxed: no home folder for {}", path);
        // Kept with the rest, so that root is not left without a folder.
        return true;
    }
    move_into(path, &format!("{}/home/lxe-{uid}", config.rootfs), name)
}

fn keep_rest(root: &str) -> bool {
    let Some(names) = names(root) else { return false };
    let kept = format!("{root}/{KEPT}");
    let mut done = true;
    for name in names.iter().filter(|n| *n != KEPT) {
        if folder(&kept).is_none() && (fs::mkdir(&kept) != 0 || fs::chmod(&kept, posix::encode(0o700, true)) != 0) {
            return false;
        }
        done &= move_into(&format!("{root}/{name}"), &kept, name);
    }
    done
}

static MOVED: AtomicU32 = AtomicU32::new(0);

/// Nothing is replaced, a taken name gets a number.
fn move_into(path: &str, dir: &str, name: &str) -> bool {
    let numbered = (1..100).map(|n| format!("{name}.root-{n}"));
    let free = core::iter::once(String::from(name)).chain(numbered).map(|n| format!("{dir}/{n}"))
        .find(|p| fs::lstat(p, &mut [0u32; 7]) != 0);
    let moved = free.is_some_and(|target| fs::rename(path, &target) == 0);
    if moved {
        MOVED.fetch_add(1, Ordering::Relaxed);
    } else {
        anyos_std::println!("lxed: cannot move {}", path);
    }
    moved
}

fn hand_over(path: String, (uid, gid): (u16, u16)) {
    let mut st = [0u32; 7];
    if fs::lstat(&path, &mut st) != 0 {
        if fs::mkdir(&path) != 0 {
            anyos_std::println!("lxed: cannot create {}", path);
            return;
        }
    } else if st[0] != DIRECTORY || st[2] & 1 != 0 || st[3] != 0 || (uid == ADMINISTRATOR && administrator::unfinished(&st)) {
        return;
    }
    // Also completes a folder left behind by an interrupted start.
    if fs::chmod(&path, posix::encode(0o700, true)) != 0 || fs::chown(&path, uid, gid) != 0 {
        anyos_std::println!("lxed: cannot hand over {}", path);
    }
}
