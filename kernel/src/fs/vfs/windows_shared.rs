//! The folders on drive C: that all users of Windows programs share, and the
//! change of older installations in them. They ran as root and closed some
//! files for everybody else. Approved installations and services have an
//! account of their own now and could not update these files.
use super::*;
use crate::task::users::windows_setup::{GID, UID};

const DRIVE: &str = "/System/var/wxe/drive_c";
const SHARED: [&str; 4] = ["Windows", "Program Files", "Program Files (x86)", "ProgramData"];

/// How far the start of the system is with `adopt` and the automatic services:
/// 0 not begun, 1 busy, 2 finished. Programs that need a service wait for it.
static PREPARED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub(crate) fn prepared() -> u32 {
    PREPARED.load(core::sync::atomic::Ordering::Acquire)
}
pub(crate) fn finish_preparing() {
    PREPARED.store(2, core::sync::atomic::Ordering::Release);
}

/// Whether a name in this folder is part of an installation. The settings of
/// a user are not, also not those of root.
fn part(folder: &str, name: &str) -> bool {
    if folder == DRIVE {
        return SHARED.iter().any(|s| s.eq_ignore_ascii_case(name));
    }
    let registry = folder.strip_prefix(DRIVE).is_some_and(|f| f.eq_ignore_ascii_case("/Windows/WXERegistry"));
    !(registry && name.get(..8) == Some("80000001"))
}

/// Root closes this entry for others. In the folders of installations it then
/// belongs to their account, as if `adopt` had found it. The caller checked that
/// no link leads elsewhere.
pub(crate) fn closed_by_root(path: &str) {
    let inside = path.strip_prefix(DRIVE).and_then(|rest| rest.strip_prefix('/')).is_some_and(|rest| {
        let mut folder = String::from(DRIVE);
        rest.split('/').all(|name| {
            let ours = part(&folder, name);
            folder = alloc::format!("{folder}/{name}");
            ours
        })
    });
    if inside && crate::task::users::windows_setup::available() && super::set_owner(path, UID, GID).is_err() {
        crate::serial_println!("wxe: {} keeps its owner", path);
    }
}

/// Give the closed files of root there to approved installations. Returns the
/// number of changed files, of files with several names, and of folders that
/// could not be read.
pub(crate) fn adopt() -> Result<[u32; 3], FsError> {
    PREPARED.store(1, core::sync::atomic::Ordering::Release);
    let mut counts = [0; 3];
    let mut folders = alloc::vec![String::from(DRIVE)];
    while let Some(folder) = folders.pop() {
        match adopt_folder(&folder) {
            Ok(Some(found)) => {
                counts[0] += found.changed;
                counts[1] += found.linked;
                folders.extend(found.folders.iter().map(|name| alloc::format!("{folder}/{name}")));
            }
            Ok(None) => {}
            // Somebody removed or replaced it since.
            Err(FsError::NotFound | FsError::NotADirectory) if folder != DRIVE => {}
            Err(e) if folder == DRIVE => return Err(e),
            Err(_) => counts[2] += 1,
        }
    }
    if counts[0] != 0 {
        mounts::rights_changed(DRIVE);
    }
    Ok(counts)
}

/// `None` for a folder on another volume, such as the volatile registry.
fn adopt_folder(folder: &str) -> Result<Option<crate::fs::exfat::adopt::Adopted>, FsError> {
    if !matches!(tmpfs::route(folder), tmpfs::Route::Native) {
        return Ok(None);
    }
    protected::change(folder)?;
    match prepare_detached_stat(folder, false) {
        Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path, .. }) if path == folder => {
            driver.lock_inner().adopt(folder, (UID, GID), |name| part(folder, name)).map(Some)
        }
        _ if folder == DRIVE => Err(FsError::NotSupported),
        _ => Ok(None),
    }
}
