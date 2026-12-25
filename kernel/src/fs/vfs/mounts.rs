//! Who may mount and unmount a volume, and who gets past the folders before it.
//!
//! A volume is found by the beginning of a path, so the walk along the path
//! starts on the volume. The folders before it are remembered with the mount
//! and checked from there, without reading the disk again.
use super::*;
use crate::fs::permissions::{check_permission, PERM_CREATE, PERM_MODIFY};
use crate::task::scheduler;

/// Owner of volumes that were mounted because the drive was found. They belong
/// to the user who is signed in at the computer.
pub(super) const SEAT: u16 = u16::MAX;

/// Owner and rights of a folder on the way to a mount point.
pub(crate) type Folder = (u16, u16, u16);

fn above(path: &str) -> impl Iterator<Item = &str> {
    path.char_indices().skip(1).filter(|(_, c)| *c == '/').map(|(at, _)| &path[..at])
}

/// The existing folders before a mount point.
fn way(path: &str) -> Vec<Folder> {
    let _internal = enter::Internal::begin();
    above(path).filter_map(|folder| match stat(folder) {
        Ok(st) => Some((st.uid, st.gid, st.mode)),
        Err(FsError::NotFound) => None,
        // Nobody but the administrator passes what cannot be read.
        Err(_) => Some((0, 0, 0xF00)),
    }).collect()
}

impl MountPoint {
    pub(super) fn reachable(&self, path: &str) -> bool {
        self.way.iter().all(|&(uid, gid, mode)| enter::enter(uid, gid, mode, path).is_ok())
    }

    fn may_release(&self, uid: u16) -> bool {
        releases(self.owner, uid)
    }
}

pub(super) fn releases(owner: u16, uid: u16) -> bool {
    uid == 0 || uid == owner && uid != SEAT
        || owner == SEAT && crate::syscall::handlers::sessionhost_uid() == Some(uid)
}

/// Folders for mount points. Everybody may add one there.
fn shared_place(path: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    matches!(parts.next(), Some("Volumes" | "mnt" | "media")) && parts.next().is_some()
}

/// A volume hides the folder below it. Users may only do that to their own
/// folders, in a folder that they may change. In the shared places the mount
/// point can also be new or an empty folder.
pub(super) fn may_mount(path: &str) -> Result<(), FsError> {
    let uid = scheduler::current_thread_uid();
    if uid == 0 {
        return Ok(());
    }
    {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        if state.mount_points.iter().any(|mp| mp.path.eq_ignore_ascii_case(path)) {
            return Err(FsError::AlreadyExists);
        }
        // Nor may it hide the volume of somebody else.
        if state.mount_points.iter().any(|mp| on_volume(&mp.path, path) && !mp.may_release(uid)) {
            return Err(FsError::PermissionDenied);
        }
    }
    let shared = shared_place(path) && {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        path::find_submount(path, &state.mount_points).is_none()
    };
    // Links are not followed: the rights checked here must be those of the
    // folders that the path names.
    let look = |path: &str| match lstat(path) {
        Ok(st) if st.is_symlink => Err(FsError::PermissionDenied),
        Ok(st) if st.file_type != FileType::Directory => Err(FsError::NotADirectory),
        Ok(st) => Ok(Some(st)),
        Err(FsError::NotFound) => Ok(None),
        Err(e) => Err(e),
    };
    // The folder before a volume, like /Volumes, need not exist. Only the last
    // one counts: it is missing too when one on the same volume is.
    let mut parent = None;
    let mut deep = false;
    for folder in above(path) {
        parent = look(folder)?;
        deep = true;
    }
    if deep && parent.is_none() && !shared {
        return Err(FsError::NotFound);
    }
    let target = look(path)?;
    if shared {
        return match target {
            Some(st) if st.uid != uid && !read_dir(path)?.is_empty() => Err(FsError::PermissionDenied),
            _ => Ok(()),
        };
    }
    let own = target.is_none_or(|st| st.uid == uid);
    let changeable = parent.is_some_and(|st| check_permission(st.uid, st.gid, st.mode, PERM_MODIFY | PERM_CREATE));
    if own && changeable { Ok(()) } else { Err(FsError::PermissionDenied) }
}

/// Users mount drives that can be unplugged, and those of the network. The
/// disks inside the computer are for administrators, the system disk too.
pub(super) fn may_use(device: &str, fs_type: u32) -> Result<(), FsError> {
    if scheduler::current_thread_uid() == 0 {
        return Ok(());
    }
    let allowed = match fs_type {
        0 | 7 => crate::drivers::storage::blockdev::is_removable(resolve_mount_device(device)?.disk_id),
        // NTFS always reads the system disk.
        4 => false,
        _ => true,
    };
    if allowed { Ok(()) } else { Err(FsError::PermissionDenied) }
}

/// Remember who mounted the volume and what lies before it.
pub(super) fn claim(path: &str, found: bool) {
    let owner = if found { SEAT } else { scheduler::current_thread_uid() };
    let way = way(path);
    if let Some(mount) = vfs_lock().as_mut().and_then(|state| state.mount_points.iter_mut().find(|mp| mp.path == path)) {
        mount.owner = owner;
        mount.way = way;
    }
}

/// Only the user who mounted a volume and administrators take it away.
pub(super) fn may_unmount(path: &str) -> Result<(), FsError> {
    let uid = scheduler::current_thread_uid();
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    let allowed = state.mount_points.iter().filter(|mp| mp.path == path).all(|mp| mp.may_release(uid));
    if allowed { Ok(()) } else { Err(FsError::PermissionDenied) }
}

/// The same for all volumes of a drive that is to be ejected.
pub(crate) fn may_eject(devices: &[u32]) -> bool {
    let uid = scheduler::current_thread_uid();
    vfs_lock().as_ref().is_some_and(|state| {
        state.mount_points.iter()
            .filter(|mp| matches!(mp.fs_type, FsType::ExFat | FsType::Fat) && mp.path != "/" && devices.contains(&mp.device_id))
            .all(|mp| mp.may_release(uid))
    })
}

/// The rights of `path` have changed. The name can lead through a link, so
/// volumes inside the folders of users are always looked at again.
pub(super) fn rights_changed(path: &str) {
    let affected: Vec<String> = vfs_lock().as_ref().map_or_else(Vec::new, |state| {
        state.mount_points.iter()
            .filter(|mp| mp.way.len() > 1 || mp.path.len() > path.len() && on_volume_any_case(&mp.path, path))
            .map(|mp| mp.path.clone())
            .collect()
    });
    for path in affected {
        let way = way(&path);
        if let Some(mount) = vfs_lock().as_mut().and_then(|state| state.mount_points.iter_mut().find(|mp| mp.path == path)) {
            mount.way = way;
        }
    }
}

fn on_volume_any_case(path: &str, folder: &str) -> bool {
    path.as_bytes().get(folder.len()) == Some(&b'/')
        && path.as_bytes()[..folder.len()].eq_ignore_ascii_case(folder.as_bytes())
}

/// Whether names on the volume of `path` that differ only in case are one.
pub(crate) fn folds_case(path: &str) -> bool {
    if super::tmpfs::volume(path).is_some() {
        return false;
    }
    vfs_lock().as_ref().is_some_and(|state| {
        super::path::find_submount(path, &state.mount_points)
            .is_none_or(|(_, _, kind)| matches!(kind, FsType::ExFat | FsType::Fat))
    })
}

/// A folder with a volume in it keeps its name, or the volume would stay
/// behind under the old one.
pub(super) fn may_move(path: &str) -> Result<(), FsError> {
    let holds = vfs_lock().as_ref().is_some_and(|state| {
        state.mount_points.iter().any(|mp| mp.path.eq_ignore_ascii_case(path) || on_volume_any_case(&mp.path, path))
    });
    if holds { Err(FsError::Busy) } else { Ok(()) }
}
