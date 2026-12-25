//! File access of macOS programs (MXE).
//!
//! They see the native tree, but reach the VFS through the Linux syscall
//! layer, which checks owners and modes only where a file carries a POSIX
//! mode. The native calls check in their handlers. These gates apply the
//! same rules here, below every caller, and to this process type only.
use super::{stat, FsError, StatResult};
use crate::fs::file::{FileFlags, FileType};
use crate::fs::permissions::{check_permission, needed_to_delete, posix, PERM_CREATE, PERM_MODIFY, PERM_READ};
use crate::task::{abi::AbiPersonality, scheduler};

fn active() -> bool {
    scheduler::current_thread_abi() == AbiPersonality::MacX86_64
}

fn allow(st: &StatResult, needed: u16) -> Result<(), FsError> {
    if check_permission(st.uid, st.gid, st.mode, needed) { Ok(()) } else { Err(FsError::PermissionDenied) }
}

fn need(path: &str, needed: u16) -> Result<(), FsError> {
    // Foreign volumes have no owners. Native programs may use them too.
    if path == "/mnt" || path.starts_with("/mnt/") {
        return Ok(());
    }
    allow(&stat(path)?, needed)
}

fn parent(path: &str) -> &str {
    match path.trim_end_matches('/').rfind('/') {
        None | Some(0) => "/",
        Some(end) => &path[..end],
    }
}

fn found(path: &str) -> Result<bool, FsError> {
    match super::lstat(path) {
        Ok(_) => Ok(true),
        Err(FsError::NotFound) => Ok(false),
        Err(e) => Err(e),
    }
}

pub(super) fn open(path: &str, flags: FileFlags) -> Result<(), FsError> {
    if !active() {
        return Ok(());
    }
    if path == "/dev" || path.starts_with("/dev/") {
        // Disks and other devices belong to native drivers and tools.
        let plain = ["/dev/null", "/dev/zero", "/dev/full", "/dev/random", "/dev/urandom", "/dev/console"];
        return if plain.contains(&path) { Ok(()) } else { Err(FsError::PermissionDenied) };
    }
    let read = if flags.read { PERM_READ } else { 0 };
    let write = if flags.write || flags.truncate || flags.append { PERM_MODIFY } else { 0 };
    match need(path, read | write) {
        Err(FsError::NotFound) if flags.create => need(parent(path), PERM_CREATE),
        result => result,
    }
}

/// What `access` answers about reading and writing an entry without a POSIX
/// mode. Its mode for Linux programs is made up, but programs ask before they
/// save, so the answer has to be the one that opening the file would give.
/// None: the POSIX mode decides, or there is nothing to ask here.
pub(crate) fn access(path: &str, st: &StatResult, reads: bool, writes: bool) -> Option<Result<(), FsError>> {
    if !active() || !(reads || writes) || posix::decode(st.mode).is_some() || path == "/dev" || path.starts_with("/dev/") {
        return None;
    }
    let folder = st.file_type == FileType::Directory;
    let write = if !writes { 0 } else if folder { PERM_CREATE } else { PERM_MODIFY };
    Some(need(path, if reads { PERM_READ } else { 0 } | write).and_then(|()| match (writes, folder) {
        (false, _) => Ok(()),
        (true, false) => super::protected::change(path),
        (true, true) => super::protected::change(&alloc::format!("{}/new", path.trim_end_matches('/'))),
    }))
}

pub(crate) fn read(path: &str) -> Result<(), FsError> {
    if active() { need(path, PERM_READ) } else { Ok(()) }
}

pub(super) fn modify(path: &str) -> Result<(), FsError> {
    if active() { need(path, PERM_MODIFY) } else { Ok(()) }
}

/// A new name in a directory.
pub(crate) fn create(path: &str) -> Result<(), FsError> {
    if active() { need(parent(path), PERM_CREATE) } else { Ok(()) }
}

/// Directories with a POSIX mode have no delete bit: write and search allow
/// it there, and a sticky directory limits it to the owners.
fn remove(path: &str) -> Result<(), FsError> {
    let dir = parent(path);
    if dir == "/mnt" || dir.starts_with("/mnt/") {
        return Ok(());
    }
    let st = stat(dir)?;
    allow(&st, needed_to_delete(st.mode))?;
    let uid = scheduler::current_thread_uid();
    if posix::sticky(st.mode) && uid != 0 && st.uid != uid && super::lstat(path)?.uid != uid {
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

pub(super) fn delete(path: &str) -> Result<(), FsError> {
    if active() { remove(path) } else { Ok(()) }
}

pub(super) fn rename(old: &str, new: &str) -> Result<(), FsError> {
    if !active() {
        return Ok(());
    }
    remove(old)?;
    if found(new)? {
        remove(new)?;
    }
    need(parent(new), PERM_CREATE)
}

/// Nobody may keep another user's file alive or reach it by a second name.
pub(super) fn link(old: &str, new: &str) -> Result<(), FsError> {
    if !active() {
        return Ok(());
    }
    if stat(old)?.uid != scheduler::current_thread_uid() {
        need(old, PERM_READ | PERM_MODIFY)?;
    }
    need(parent(new), PERM_CREATE)
}

pub(super) fn set_mode(path: &str) -> Result<(), FsError> {
    let uid = scheduler::current_thread_uid();
    if !active() || uid == 0 || stat(path)?.uid == uid { Ok(()) } else { Err(FsError::PermissionDenied) }
}

/// As with the native call, only root gives files away. An owner may set
/// the values that the file already has, as archivers do.
pub(super) fn set_owner(path: &str, uid: u16, gid: u16) -> Result<(), FsError> {
    let user = scheduler::current_thread_uid();
    if !active() || user == 0 {
        return Ok(());
    }
    let st = stat(path)?;
    if st.uid == user && uid == user && gid == st.gid { Ok(()) } else { Err(FsError::PermissionDenied) }
}

pub(super) fn set_times(path: &str) -> Result<(), FsError> {
    if !active() || stat(path)?.uid == scheduler::current_thread_uid() { Ok(()) } else { need(path, PERM_MODIFY) }
}
