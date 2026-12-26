//! File access of restricted threads. The checks of the callers follow the
//! defaults of an ordinary user and leave out some cases, for example files
//! without POSIX metadata. A sandbox must not depend on them, so everything
//! it opens or changes by name passes here as well.
use super::{lstat, stat, FileFlags, FsError};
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

/// Creating, replacing, renaming or removing `path`, or changing its data
pub(super) fn change(path: &str) -> Result<(), FsError> {
    if restricted() { entry(path, PERM_MODIFY, true) } else { Ok(()) }
}

pub(super) fn open(path: &str, flags: &FileFlags) -> Result<(), FsError> {
    if !restricted() {
        return Ok(());
    }
    let changes = flags.write || flags.append || flags.truncate;
    let needed = if flags.read || !changes { PERM_READ } else { 0 } | if changes { PERM_MODIFY } else { 0 };
    entry(path, needed, flags.create)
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
