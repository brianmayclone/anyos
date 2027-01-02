//! Copies of system files for an update. The caller is root, without any
//! restriction. The journal of the update knows which file has which index,
//! so every step can be repeated after an interruption.
use super::*;

fn volume_of(path: &str) -> Result<(String, Arc<ExFatFsDriver>), FsError> {
    // These keep their own copy.
    if esp::volume(path).is_some() || fat_drive::volume(path).is_some() || smb::volume(path).is_some() {
        return Err(FsError::NotSupported);
    }
    links::volume(vfs_lock().as_ref().ok_or(FsError::IoError)?, path).ok_or(FsError::NotSupported)
}

/// Move the file at `path` into the group, or with `back` from there to
/// `path` again, in one step over what is there now.
pub(crate) fn keep(path: &str, group: u32, index: u32, back: bool) -> Result<(), FsError> {
    confined::change(path)?;
    confinement::change(path)?;
    let route = tmpfs::route(path);
    let path = route.writable(path)?;
    protected::replace(path)?;
    mounts::may_move(path)?;
    let (mount, driver) = volume_of(path)?;
    let kept = mount.clone() + &store::kept_path(group, index);
    let (from, to) = if back { (kept.as_str(), path) } else { (path, kept.as_str()) };
    let _change = file_bind::changing(from, Some(to))?;
    sync_open_exfat_path(from, Reach::Disk)?;
    sync_open_exfat_path(to, Reach::Disk)?;
    let _gate = extent::gates(from, to);
    #[cfg(target_arch = "x86_64")]
    let _leaving = back.then(|| shm::content_leaves(path));
    let relative = path.strip_prefix(mount.as_str()).unwrap_or(path);
    // Files that are open have the new name already if it was done before.
    if driver.keep_for_update(relative, group, index, back)? {
        retarget_open_exfat_paths_after_rename(from, to);
    }
    Ok(())
}

/// Remove the group on the volume of `path`. One that is not there is fine.
pub(crate) fn drop_group(path: &str, group: u32) -> Result<(), FsError> {
    let route = tmpfs::route(path);
    let (mount, driver) = volume_of(route.writable(path)?)?;
    let files = driver.lock_inner().kept_files(group)?;
    for index in files {
        match removal::on_exfat(&(mount.clone() + &store::kept_path(group, index))) {
            Ok(_) | Err(FsError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    let result = driver.lock_inner().drop_group(group);
    result
}
