//! Numbers of new accounts. Files, permissions and Linux folders of a deleted
//! account keep its number, so no other account may ever get it.
use super::{linux_admin, provision, USERS};
use crate::fs::vfs;
use alloc::format;

/// The highest number of a deleted account
const HIGHEST: &str = "/System/users/highest-uid";
const FIRST: u16 = 1000;
/// Then come the user for programs of root and numbers with a meaning in Linux.
const LAST: u16 = linux_admin::UID - 1;

/// Only the kernel writes there, see `vfs::protected`. If the file cannot be
/// read, there was a deleted account, and `left_behind` has to find its number.
fn stored() -> u16 {
    match vfs::read_file_to_vec(HIGHEST) {
        Ok(bytes) => parse(&bytes).unwrap_or(FIRST),
        Err(vfs::FsError::NotFound) => 0,
        Err(_) => FIRST,
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Option<u16> {
    let uid = core::str::from_utf8(bytes).ok()?.strip_suffix('\n')?.parse().ok()?;
    ordinary(uid).then_some(uid)
}

/// What accounts have left behind that older systems deleted: homes, and
/// folders with their permissions.
fn left_behind() -> u16 {
    let homes = vfs::read_dir("/Users").unwrap_or_default().into_iter()
        .filter_map(|entry| Some(vfs::lstat(&format!("/Users/{}", entry.name)).ok()?.uid));
    let rights = vfs::read_dir("/System/users/perm").unwrap_or_default().into_iter()
        .filter_map(|entry| entry.name.parse().ok());
    let rootfs = vfs::read_dir("/System/var/lxe/rootfs/home").unwrap_or_default().into_iter()
        .filter_map(|entry| entry.name.strip_prefix("lxe-")?.parse().ok());
    homes.chain(rights).chain(rootfs).filter(|&uid| ordinary(uid)).max().unwrap_or(0)
}

fn ordinary(uid: u16) -> bool {
    (FIRST..=LAST).contains(&uid)
}

/// The number after the highest one, or 0 if there is none.
pub(crate) fn after(highest: u16) -> u16 {
    if highest < LAST { highest.max(FIRST - 1) + 1 } else { 0 }
}

/// The number of the next account, also of one from a directory, or 0 if there
/// is none any more. Then no account can be added.
pub fn next_uid() -> u16 {
    let used = USERS.lock().iter().filter(|u| u.used && ordinary(u.uid)).map(|u| u.uid).max().unwrap_or(0);
    after(used.max(stored()).max(left_behind()))
}

/// Call before an account is deleted, with the guard of `provision`. If this
/// fails, the account must stay.
pub(super) fn retire(uid: u16) -> bool {
    let before = vfs::read_file_to_vec(HIGHEST).ok().and_then(|bytes| parse(&bytes));
    if !ordinary(uid) || before.is_some_and(|highest| highest >= uid) {
        return true;
    }
    // Nothing smaller than what older systems left behind
    let uid = uid.max(left_behind());
    provision::store(HIGHEST, format!("{uid}\n").as_bytes()).is_some()
}
