//! Changes of a file through its description: opening it for writing gave the
//! right to do them, whatever the program may do with names. The file is found
//! by its name on the volume, which may belong to another file by then.
use super::*;

const TRIES: usize = 4;

/// An open file, and the name it had when somebody began to change it by name.
#[derive(Clone, Copy)]
pub(super) struct Opened<'a> {
    pub(super) slot: FileDescriptor,
    pub(super) name: &'a str,
}

impl Opened<'_> {
    /// Whether the name is still the one of this file. Holds as long as the
    /// caller has the gate of the name, a rename or removal needs it, too.
    pub(super) fn check(&self) -> Result<(), FsError> {
        let named = |file: &OpenFile| !file.path_retired && file.path == self.name;
        let vfs = vfs_lock();
        let file = vfs.as_ref().and_then(|state| state.open_files.get(self.slot as usize)?.as_ref()).ok_or(FsError::BadFd)?;
        if named(file) { Ok(()) } else { Err(FsError::NotFound) }
    }
}

/// The name of an open file, if it is not the old one any more.
fn new_name(slot: FileDescriptor, old: &str) -> Option<String> {
    let vfs = vfs_lock();
    let file = vfs.as_ref()?.open_files.get(slot as usize)?.as_ref()?;
    (!file.path_retired && file.path != old).then(|| file.path.clone())
}

/// Where an open file lies on the volume, whatever its name is for the caller.
pub(crate) fn real_name(slot: FileDescriptor) -> Option<String> {
    let vfs = vfs_lock();
    let file = vfs.as_ref()?.open_files.get(slot as usize)?.as_ref()?;
    (!file.path_retired && matches!(file.fs_id, 3 | 6)).then(|| file.path.clone())
}

/// `path` is that of the description. All others of the file are updated, too.
pub(super) fn truncate(slot: FileDescriptor, mut path: String, size: u64) -> Result<(), FsError> {
    protected::descriptor(slot)?;
    let _internal = enter::Internal::begin();
    for _ in 0..TRIES {
        let opened = Some(Opened { slot, name: &path });
        match links::following(&path, |path| truncate_backing(path, size, opened)) {
            Err(FsError::NotFound) => path = new_name(slot, &path).ok_or(FsError::NotFound)?,
            result => return result,
        }
    }
    Err(FsError::Busy)
}

/// Opening a file for writing is the right to date it,
/// whoever owns the file, but never for one that has taken its name since.
pub(crate) fn set_open_times(slot: FileDescriptor, change: TimeUpdate) -> Result<FileTimes, FsError> {
    if !opened_for_writing(slot) {
        return Err(FsError::PermissionDenied);
    }
    let path = {
        let vfs = vfs_lock();
        let file = vfs.as_ref().and_then(|state| state.open_files.get(slot as usize)?.as_ref()).ok_or(FsError::BadFd)?;
        if file.path_retired { return Err(FsError::NotFound); }
        if !matches!(file.fs_id, 3 | 6) { return Err(FsError::NotSupported); }
        file.path.clone()
    };
    protected::descriptor(slot)?;
    let _internal = enter::Internal::begin();
    let opened = Some(Opened { slot, name: &path });
    links::following(&path, |path| set_stored_times(path, change, None, opened))
}
