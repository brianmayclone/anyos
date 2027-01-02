//! Folders with names that differ only in letter case, which the volume folds.
//! The mark is part of the folder: it moves with it and goes away with it.
//! What the names look like is up to `syscall::linux::case_names`.
use super::*;
use crate::fs::exfat::case_pairs::CASE_PAIRS;

impl StatResult {
    pub(crate) fn case_pairs(&self) -> bool {
        self.dos_attrs & CASE_PAIRS != 0
    }
}

/// For a folder in which the caller may create names, and nobody but its owner.
/// In a shared one a user could make the stored name of somebody else's file,
/// and programs would open that instead.
pub(crate) fn mark(folder: &str) -> Result<(), FsError> {
    let st = lstat(folder)?;
    use crate::fs::permissions::{check_permission, posix, PERM_CREATE};
    let shared = posix::sticky(st.mode) || st.mode & (PERM_CREATE << 4 | PERM_CREATE) != 0;
    if shared || !check_permission(st.uid, st.gid, st.mode, PERM_CREATE) {
        return Err(FsError::PermissionDenied);
    }
    let route = tmpfs::route(folder);
    if matches!(route, tmpfs::Route::Ram(..)) {
        return Err(FsError::NotSupported);
    }
    let folder = route.writable(folder)?;
    if esp::volume(folder).is_some() || fat_drive::volume(folder).is_some() {
        return Err(FsError::NotSupported);
    }
    match prepare_detached_stat(folder, false) {
        Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path, .. }) => {
            driver.lock_inner().mark_case_pairs(&path, (st.uid, st.gid, st.mode))
        }
        _ => Err(FsError::NotSupported),
    }
}
