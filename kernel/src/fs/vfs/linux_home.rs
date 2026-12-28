//! The folder for Linux programs of an administrator belonged to user 1000 in
//! older versions. That is also the number of the first account, so the folder
//! goes to a user of its own, see `users::linux_admin`.
use super::*;
use crate::fs::blockcache;
use crate::task::users::linux_admin;
use alloc::collections::BTreeMap;

const HOME: &str = "/System/var/lxe/rootfs/home/lxe-0";
/// The same folder as Linux programs name it
const LINUX_HOME: &str = "/home/lxe-0";
const BEFORE: u16 = 1000;
/// Changed sectors that wait for the disk at most. Who saves something waits
/// for all of them, on a slow disk for seconds.
const WAITING: u32 = 512;
/// Files with several names that change without letting others in
const OBJECTS: usize = 64;

fn within(path: &str, folder: &str) -> bool {
    path.get(..folder.len()).is_some_and(|start| start.eq_ignore_ascii_case(folder))
        && matches!(path.as_bytes().get(folder.len()), None | Some(b'/'))
}

/// Whether somebody has a file or folder in it open, works in one or runs a
/// program from it, or can still write to a file through its memory. Files
/// that somebody only reads through memory do not matter: nobody can change
/// them that way.
fn in_use() -> bool {
    let inside = |path: &str| within(path, HOME);
    let open = vfs_lock().as_ref().is_some_and(|state| {
        state.open_files.iter().flatten().any(|file| {
            inside(&file.path) || file.link.as_ref().is_some_and(|name| inside(&name.path))
        })
    });
    // Asked with the scheduler locked, so nothing is allocated here.
    let runs = |exe: &str| inside(exe) || within(exe, LINUX_HOME);
    open || file_pages::written_by_programs(inside) || crate::task::scheduler::any_program_in(inside, runs)
}

/// The caller has closed the folder itself for everybody before and stored
/// that, and opens it afterwards. Every state in between can be continued.
/// Returns the number of folders and of files that also have a name elsewhere.
pub(crate) fn give() -> Result<[u32; 2], FsError> {
    let top = lstat(HOME)?;
    // Else somebody could still put something in it.
    if !linux_admin::available() || top.file_type != FileType::Directory || top.uid != 0 || crate::fs::permissions::posix::decode(top.mode).is_none_or(|bits| bits & 0o077 != 0) {
        return Err(FsError::PermissionDenied);
    }
    if in_use() {
        return Err(FsError::Busy);
    }
    let Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path, .. }) = prepare_detached_stat(HOME, false) else {
        return Err(FsError::NotSupported);
    };
    if path != HOME {
        return Err(FsError::NotSupported);
    }
    let mut folders = 0;
    let mut names = BTreeMap::new();
    let disk = driver.lock_inner().device_id as u8;
    // The changes can be more than the cache holds. Written here, others get
    // at the volume meanwhile. Later the cache would do it under the lock.
    let make_room = || {
        if blockcache::should_flush_before_write_back(disk, blockcache::DIRTY_FLUSH_HIGH_WATERMARK - WAITING) {
            blockcache::writeback_flush(disk);
        }
    };
    driver.lock_inner().give(HOME)?;
    loop {
        make_room();
        let changed = driver.lock_inner().give_next(BEFORE, linux_admin::UID, &mut names)?;
        if changed.is_none() { break }
        folders += 1;
    }
    let names: Vec<(u32, u32)> = names.into_iter().collect();
    let mut left = 0;
    for some in names.chunks(OBJECTS) {
        make_room();
        left += driver.lock_inner().give_objects(BEFORE, linux_admin::UID, some)?.1;
    }
    mounts::rights_changed(HOME);
    Ok([folders, left])
}

/// Prepare a file in the folder for replacing another one. A rename writes two
/// folder entries, and after a power failure both names can be there. With
/// its contents in the store of hard links, they are two names of one file.
/// Otherwise deleting one would free the clusters of the other.
pub(crate) fn before_rename(path: &str) -> Result<(), FsError> {
    if !within(path, HOME) || path.split('/').any(|part| part == "..") {
        return Err(FsError::PermissionDenied);
    }
    links::keep_open(path)
}
