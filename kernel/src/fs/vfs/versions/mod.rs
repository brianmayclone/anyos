//! Earlier contents of files, as programs reach them. A program always names
//! the file, never a version: whoever may not read the file now gets none.
//! See `docs/filesystem-versions.md`.
use super::*;
use crate::fs::exfat::versions::{self as store, index::Version, Id, Settings, Usage};
use crate::fs::permissions::{check_permission, PERM_MODIFY, PERM_READ};

pub(super) mod inside;
pub(crate) mod scope;
pub(crate) mod update;

/// Whether the content of this file is worth keeping. `path` is the one on
/// the volume.
pub(crate) fn wanted(path: &str) -> bool {
    scope::wanted(path) && protected::scope(path).is_none()
}

struct Found {
    driver: Arc<ExFatFsDriver>,
    /// Where the volume is mounted, empty for the system
    mount: String,
    /// On the disk, whatever the caller calls it
    path: String,
    history: u32,
    owner: (u16, u16),
    mode: u16,
}

/// The checks of opening the file now, and then its history. `NotSupported`
/// if such a file never has versions.
fn find(path: &str, change: bool) -> Result<Found, FsError> {
    let flags = FileFlags { write: change, ..FileFlags::READ_ONLY };
    if confined::open(path, &flags)? {
        return Err(FsError::NotSupported);
    }
    confinement::open(path, change)?;
    let route = tmpfs::route(path);
    if matches!(route, tmpfs::Route::Ram(..)) {
        return Err(FsError::NotSupported);
    }
    let path = if change { route.writable(path)? } else { route.backing(path)? };
    if change {
        protected::change(path)?;
    }
    foreign::open(path, flags)?;
    let (mount, _) = links::volume(vfs_lock().as_ref().ok_or(FsError::IoError)?, path).ok_or(FsError::NotSupported)?;
    let Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path: relative, .. })
        = prepare_detached_stat(path, false) else { return Err(FsError::NotSupported) };
    let (parent, name) = split_parent_name(relative)?;
    let found = {
        let fs = driver.lock_inner();
        let entry = if change { path::write_parent(&fs, relative, "") } else { resolve_exfat_path(&fs, relative, false) };
        let entry = entry.map_err(|e| if let FsError::HardLink(_) = e { FsError::NotSupported } else { e })?;
        if entry.is_symlink || entry.file_type != FileType::Regular {
            return Err(FsError::NotSupported);
        }
        entry.check_open_access(if change { PERM_READ | PERM_MODIFY } else { PERM_READ })?;
        let folder = resolve_exfat_path(&fs, parent, true)?;
        let history = fs.history_of(crate::fs::exfat::decode_inode(folder.inode).0, name)?;
        (history, (entry.uid, entry.gid), entry.mode)
    };
    Ok(Found { driver, mount, path: String::from(path), history: found.0, owner: found.1, mode: found.2 })
}

/// A version can be more private than the file is now.
fn readable(version: &Version) -> bool {
    check_permission(version.uid, version.gid, version.mode, PERM_READ)
}

/// The newest first
pub(crate) fn list(path: &str) -> Result<Vec<(Id, Version)>, FsError> {
    match find(path, false) {
        Ok(found) => {
            let mut all = found.driver.lock_inner().versions_of(found.history);
            all.retain(|(_, version)| readable(version));
            Ok(all)
        }
        Err(FsError::NotSupported) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

pub(crate) fn open(path: &str, id: Id) -> Result<FileDescriptor, FsError> {
    let found = find(path, false)?;
    if id.0 != found.history {
        return Err(FsError::NotFound);
    }
    let version = {
        let mut fs = found.driver.lock_inner();
        let version = fs.version(id).ok_or(FsError::NotFound)?;
        if !readable(&version) {
            return Err(FsError::PermissionDenied);
        }
        fs.pin_version(id);
        version
    };
    let slot = insert_detached_open(DetachedOpenResult {
        dos_attrs: 1,
        swap_reservation: SWAP_RESERVATION.load(Ordering::Acquire),
        mode: version.mode,
        owner: Some((version.uid, version.gid)),
        times: FileTimes { mtime: version.modified, ..FileTimes::default() },
        path: found.mount.clone() + &store::path_of(id),
        file_type: FileType::Regular,
        flags: FileFlags::READ_ONLY,
        size: version.size,
        fs_id: if found.mount.is_empty() { 3 } else { 6 },
        inode: crate::fs::exfat::encode_inode(version.first, version.contiguous),
        parent_cluster: 0,
    });
    if let Ok(slot) = slot {
        if let Some(file) = vfs_lock().as_mut().and_then(|state| state.open_files[slot as usize].as_mut()) {
            // Programs see the name of the file, as one that is deleted.
            file.link = Some(links::LinkName { path: String::from(path), gone: true });
        }
    }
    found.driver.lock_inner().version_opened(id);
    slot
}

/// Forget one version, or all of the file.
pub(crate) fn delete(path: &str, id: Option<Id>) -> Result<(), FsError> {
    let found = find(path, true)?;
    let mut fs = found.driver.lock_inner();
    match id {
        Some(id) if id.0 != found.history || fs.version(id).is_none() => return Err(FsError::NotFound),
        Some(id) => fs.remove_version(id),
        None => fs.forget_history(found.history),
    }
    Ok(())
}

/// Put `new`, a complete copy of a version, in the place of the file. What the
/// file has now always becomes a version, however young the last one is. If
/// that fails, nothing changes.
pub(crate) fn restore(path: &str, new: &str) -> Result<(), FsError> {
    let (found, copy) = (find(path, true)?, find(new, true)?);
    if found.history == 0 || !Arc::ptr_eq(&found.driver, &copy.driver) {
        return Err(FsError::NotSupported);
    }
    // The history would end with the change of the owner.
    if found.owner != copy.owner {
        return Err(FsError::PermissionDenied);
    }
    // It would become an object, and its history would end.
    #[cfg(target_arch = "x86_64")]
    let open = vfs_lock().as_ref().is_some_and(|state| state.open_files.iter().flatten().any(|file| {
        file.size > shm::MAX_UNLINKED_COPY && extent::same_name(file, &found.path)
    }));
    #[cfg(target_arch = "x86_64")]
    if open {
        return Err(FsError::Busy);
    }
    let thread = crate::task::scheduler::current_tid();
    let must = store::Must { history: found.history, owner: found.owner, mode: found.mode };
    found.driver.lock_inner().restoring(thread, Some(must));
    let result = rename(new, path);
    found.driver.lock_inner().restoring(thread, None);
    result
}

fn system_volume_driver() -> Result<Arc<ExFatFsDriver>, FsError> {
    vfs_lock().as_ref().and_then(|state| state.exfat_fs.clone()).ok_or(FsError::NotSupported)
}

pub(crate) fn configure(enabled: bool, settings: Settings) -> Result<(), FsError> {
    system_volume_driver()?.lock_inner().configure_versions(enabled, settings)
}

pub(crate) fn usage(path: &str) -> Result<Usage, FsError> {
    let (_, driver) = links::volume(vfs_lock().as_ref().ok_or(FsError::IoError)?, path).ok_or(FsError::NotSupported)?;
    let usage = driver.lock_inner().versions_usage();
    Ok(usage)
}

/// Let go of versions that no program has open any more. Part of the
/// maintenance, like `links::maintain`.
pub(super) fn release_closed(mount: &str, driver: &Arc<ExFatFsDriver>) {
    let mut pinned = {
        let mut fs = driver.lock_inner();
        fs.thin_versions(uptime());
        fs.pinned_versions()
    };
    if pinned.is_empty() {
        return;
    }
    {
        let vfs = vfs_lock();
        let Some(state) = vfs.as_ref() else { return };
        for file in state.open_files.iter().flatten() {
            if let Some(path) = file.path.strip_prefix(mount).filter(|path| path.starts_with(store::ROOT)) {
                pinned.retain(|&(id, _)| store::path_of(id) != path);
            }
        }
    }
    driver.lock_inner().unpin_versions(&pinned);
}

/// In seconds
fn uptime() -> u64 {
    crate::arch::hal::timer_current_ticks64() / crate::arch::hal::timer_frequency_hz().max(1)
}
