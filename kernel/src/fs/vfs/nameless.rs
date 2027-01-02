//! Owner and mode of open files whose name was removed or replaced. The
//! directory entry that stored both is gone, so the open descriptions keep
//! them until the last one closes. Files with a name use their path instead,
//! see `path_for_metadata`.
use super::*;

/// Owner, group and stored mode. None if the file still has a name, or on
/// file systems that report no owner.
pub(crate) fn rights(fd: FileDescriptor) -> Option<((u16, u16), u16)> {
    let vfs = vfs_lock();
    let file = vfs.as_ref()?.open_files.get(fd as usize)?.as_ref()?;
    if !file.name_gone() {
        return None;
    }
    Some((file.owner?, file.mode))
}

/// Owner and group of an open file, with or without a name.
pub(crate) fn owner(fd: FileDescriptor) -> Option<(u16, u16)> {
    vfs_lock().as_ref()?.open_files.get(fd as usize)?.as_ref()?.owner
}

/// The caller has checked the rights. Every open description of the file sees
/// the change, whoever opened it.
pub(crate) fn set_rights(fd: FileDescriptor, owner: (u16, u16), mode: u16) -> Result<(), FsError> {
    let object = {
        let vfs = vfs_lock();
        let files = &vfs.as_ref().ok_or(FsError::IoError)?.open_files;
        let file = files.get(fd as usize).and_then(Option::as_ref).ok_or(FsError::BadFd)?;
        if !file.name_gone() {
            return Err(FsError::NotFound);
        }
        // Another hard link, or a file too large for the memory: only this name
        // is gone, the content and its rights are still on the volume.
        (!file.path_retired && file.link.is_some()).then(|| file.path.clone())
    };
    if object.as_ref().is_some_and(|path| path.contains(crate::fs::exfat::versions::ROOT)) {
        // An earlier version, which nobody changes
        return Err(FsError::PermissionDenied);
    }
    if let Some(object) = &object {
        let stored = set_stored_owner(object, owner.0, owner.1).and_then(|()| set_stored_mode(object, mode));
        // The last name can go at any time.
        if !matches!(stored, Err(FsError::NotFound)) {
            stored?;
        }
    }
    let mut vfs = vfs_lock();
    let files = &mut vfs.as_mut().ok_or(FsError::IoError)?.open_files;
    let file = files.get_mut(fd as usize).and_then(Option::as_mut).ok_or(FsError::BadFd)?;
    (file.owner, file.mode) = (Some(owner), mode);
    // Without any name the content is in memory, and all share it.
    #[cfg(target_arch = "x86_64")]
    let content = file.shm.clone();
    for other in files.iter_mut().flatten() {
        let mut same = !other.path_retired && object.as_ref() == Some(&other.path);
        #[cfg(target_arch = "x86_64")]
        {
            same |= content.as_ref().zip(other.shm.as_ref()).is_some_and(|(a, b)| Arc::ptr_eq(a, b));
        }
        if same {
            (other.owner, other.mode) = (Some(owner), mode);
        }
    }
    Ok(())
}
