//! Moves that an installation left for the start of the system.
//!
//! The file waited until now, in a folder that can belong to somebody else.
//! Whoever may change that folder can put another file, a link or another
//! folder in its place at any moment, also between a check and the move. So
//! the way to both names, the owner and the rights are looked at under the
//! same lock of the volume as the move, and no link is followed.
use super::*;
use crate::task::users::windows_setup::UID;

/// The rights of the group and of all others to change something
const OTHERS_CHANGE: u16 = 0x0EE;

/// Whether only an installation or root can have written this.
fn trusted(owner: u16, mode: u16) -> bool {
    matches!(owner, 0 | UID) && mode & OTHERS_CHANGE == 0
}

/// Only within one exFAT volume. A file with several names is refused: anyone
/// can have given it the one that is moved here.
pub(crate) fn rename(old: &str, new: &str, replace: bool) -> Result<(), FsError> {
    // Another spelling of the same name replaces nothing, and who has the file
    // open goes on with it.
    if replace && !old.eq_ignore_ascii_case(new) {
        shm::replacing(new, || rename_now(old, new, true))
    } else {
        rename_now(old, new, replace)
    }
}

fn rename_now(old: &str, new: &str, replace: bool) -> Result<(), FsError> {
    confined::change(old)?;
    confined::change(new)?;
    confinement::rename(old, new)?;
    if [old, new].iter().any(|path| !matches!(tmpfs::route(path), tmpfs::Route::Native)) {
        return Err(FsError::NotSupported);
    }
    protected::replace(old)?;
    protected::replace(new)?;
    foreign::rename(old, new)?;
    mounts::may_move(old)?;
    let _change = file_bind::changing(old, Some(new))?;
    sync_open_exfat_path(old, Reach::Disk)?;
    sync_open_exfat_path(new, Reach::Disk)?;
    let plan = prepare_detached_rename(old, new)?.ok_or(FsError::NotSupported)?;
    let DetachedRenameBackend::ExFat(driver) = plan.backend;
    let _gate = extent::gates(old, new);
    let _leaving = shm::content_leaves(new);
    driver.rename_if(&plan.old_path, &plan.new_path, replace, trusted)?;
    retarget_open_exfat_paths_after_rename(old, new);
    Ok(())
}
