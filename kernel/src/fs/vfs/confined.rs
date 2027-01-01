//! File access of restricted threads. The checks of the callers follow the
//! defaults of an ordinary user and leave out some cases, for example files
//! without POSIX metadata. A sandbox must not depend on them, so everything
//! it opens or changes by name passes here as well.
use super::{lstat, stat, FileFlags, FsError};
use crate::fs::file::FileType;
use crate::fs::permissions::{check_permission, PERM_CREATE, PERM_MODIFY, PERM_READ};
use crate::task::scheduler::current_thread_credentials;

/// Approved installations have no limits of their own, but no exceptions either.
fn restricted() -> bool {
    let (uid, _, limits) = current_thread_credentials();
    !limits.is_none() || uid == crate::task::users::windows_setup::UID
}

pub(crate) fn read(path: &str) -> Result<(), FsError> {
    if restricted() { entry(path, PERM_READ, false) } else { Ok(()) }
}

/// Asking for the size, times and attributes of `path`, without what is in it
pub(crate) fn query(path: &str) -> Result<(), FsError> {
    read(path).or_else(|error| own_driver(path).then_some(()).ok_or(error))
}

/// Whether the caller is the worker of the graphics service, and this a part of a driver
pub(crate) fn own_driver(path: &str) -> bool {
    graphics_worker()
        && stat(path).is_ok_and(|found| found.file_type == FileType::Regular && open_part_of_a_driver(path, found.uid, found.mode))
}

/// Creating, replacing, renaming or removing `path`, or changing its data
pub(super) fn change(path: &str) -> Result<(), FsError> {
    if restricted() { entry(path, PERM_MODIFY, true) } else { Ok(()) }
}

/// True: the worker of the graphics service reads a part of its driver. Its own rights
/// do not reach that far, so who opens the file must not ask for them again.
pub(super) fn open(path: &str, flags: &FileFlags) -> Result<bool, FsError> {
    if !restricted() {
        return Ok(false);
    }
    match entry(path, needed(flags), flags.create) {
        Err(_) if only_reads(flags) && own_driver(path) => Ok(true),
        result => result.map(|()| false),
    }
}
fn needed(flags: &FileFlags) -> u16 {
    let changes = flags.write || flags.append || flags.truncate;
    (if flags.read || !changes { PERM_READ } else { 0 }) | (if changes { PERM_MODIFY } else { 0 })
}
pub(crate) fn only_reads(flags: &FileFlags) -> bool {
    needed(flags) == PERM_READ && !flags.create
}

/// Whether everybody may read this file of an installed driver package. The worker
/// of the graphics service is locked in before its first job, but a Vulkan driver
/// asks for some of its own libraries only for a device that needs them. The worker
/// has loaded them before. It may still see that they are there and read them, as
/// NVIDIA's driver does each time. They are public, and only the system writes them.
pub(crate) fn open_part_of_a_driver(path: &str, owner: u16, mode: u16) -> bool {
    const PACKAGES: &str = "/System/Drivers/nt/";
    owner == 0
        && mode & PERM_READ != 0
        && path.get(..PACKAGES.len()).is_some_and(|start| start.eq_ignore_ascii_case(PACKAGES))
        && !path.split('/').any(|part| matches!(part, "." | ".."))
}

#[cfg(target_arch = "x86_64")]
use crate::drivers::gpu::service::is_worker as graphics_worker;
#[cfg(not(target_arch = "x86_64"))]
fn graphics_worker() -> bool {
    false
}

fn entry(path: &str, needed: u16, create: bool) -> Result<(), FsError> {
    let (found, needed) = match stat(path) {
        // A broken link is still an entry of its own.
        Err(FsError::NotFound) => match lstat(path) {
            Err(FsError::NotFound) if create => {
                let parent = path.trim_end_matches('/').rsplit_once('/').map_or("", |(parent, _)| parent);
                (stat(if parent.is_empty() { "/" } else { parent }), PERM_CREATE)
            }
            found => (found, needed),
        },
        found => (found, needed),
    };
    let found = match found {
        Ok(found) => found,
        // Do not tell a locked process which names exist.
        Err(_) if current_thread_credentials().2.is_locked() => return Err(FsError::PermissionDenied),
        Err(error) => return Err(error),
    };
    if check_permission(found.uid, found.gid, found.mode, needed) { Ok(()) } else { Err(FsError::PermissionDenied) }
}
