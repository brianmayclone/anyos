//! The folders of the user in the home folder of its Linux programs.
//!
//! The kernel leads each of these names to `/Users/NAME`. The folders on the
//! disk stay empty. They are there so that the home folder lists them.
use super::{folder, posix};
use alloc::format;
use anyos_std::{fs, user_dirs::{linux, FOLDERS}};

/// Called whenever a program starts. What is there stays as it is: files from
/// before are moved when the system starts, not here.
pub(super) fn prepare(home: &str, (uid, gid): (u16, u16)) {
    if !folder(home).is_some_and(|st| super::private(&st, uid)) {
        return;
    }
    for name in FOLDERS {
        let path = format!("{home}/{name}");
        // Root keeps them, nobody can use the folder behind the name.
        if fs::lstat(&path, &mut [0u32; 7]) != 0 && fs::mkdir(&path) == 0 {
            let _ = fs::chmod(&path, posix::encode(0o755, true));
        }
    }
    settings(home, (uid, gid));
}

/// Desktop programs read the names of the folders from this file.
fn settings(home: &str, (uid, gid): (u16, u16)) {
    let config = format!("{home}/.config");
    // The user owns what is in the home folder. If the folder is there, files
    // in it could be links, so only a new one gets something from here.
    if fs::lstat(&config, &mut [0u32; 7]) == 0 {
        return;
    }
    let fresh = format!("/System/var/lxe/config-{uid}");
    let file = format!("{fresh}/user-dirs.dirs");
    let made = fs::mkdir(&fresh) == 0 || folder(&fresh).is_some_and(|st| st[3] == 0);
    if made
        && fs::chmod(&fresh, posix::encode(0o700, true)) == 0
        && fs::write_bytes(&file, linux::user_dirs().as_bytes()).is_ok()
        && fs::chmod(&file, posix::encode(0o600, false)) == 0
        && fs::chown(&file, uid, gid) == 0
        && fs::chown(&fresh, uid, gid) == 0
        && fs::rename(&fresh, &config) == 0
    {
        return;
    }
    let _ = fs::unlink(&file);
    let _ = fs::unlink(&fresh);
    anyos_std::println!("lxed: cannot name the folders in {}", home);
}
