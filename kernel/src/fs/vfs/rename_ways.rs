//! Renames with a condition: to a free name, or of the file behind a description.
use super::*;

/// Move a file, folder or link to a name that is still free, and follow no link
/// on the way. Only on one exFAT volume: `NotSupported` means that the caller
/// has to copy.
pub(crate) fn rename_new(old_path: &str, new_path: &str) -> Result<(), FsError> {
    let volume = |path: &str| match tmpfs::route(path) {
        tmpfs::Route::Native => vfs_lock().as_ref().and_then(|vfs| links::volume(vfs, path)),
        _ => None,
    };
    match (volume(old_path), volume(new_path)) {
        (Some((_, a)), Some((_, b))) if Arc::ptr_eq(&a, &b) => rename_file(None, old_path, new_path, false),
        _ => Err(FsError::NotSupported),
    }
}

/// Rename the file behind an open description, on exFAT only. The check of its
/// name and the rename happen under the same gates, as every rename and
/// removal of a name takes them.
pub(super) fn rename_description(id: FileDescriptor, old_path: &str, new_path: &str) -> Result<(), FsError> {
    rename_file(Some(id), old_path, new_path, true)
}

pub(super) fn still_named(id: FileDescriptor, path: &str) -> bool {
    vfs_lock().as_ref().and_then(|state| state.open_files.get(id as usize)?.as_ref())
        .is_some_and(|file| !file.name_gone() && file.name().eq_ignore_ascii_case(path))
}
