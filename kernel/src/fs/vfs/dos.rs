//! Preserve native DOS metadata separately from anyOS access rights.
use super::*;

pub(super) fn windows_caller() -> bool {
    use crate::task::abi::AbiPersonality::{WindowsI386, WindowsX86_64};
    matches!(crate::task::scheduler::current_thread_abi(), WindowsI386 | WindowsX86_64)
}

pub(crate) fn set_attributes(path: &str, attrs: u8, checked: (u16, u16, u16)) -> Result<(), FsError> {
    let route = tmpfs::route(path);
    if matches!(route, tmpfs::Route::Ram(..)) {
        return Err(FsError::NotSupported);
    }
    let path = route.writable(path)?;
    protected::change(path)?;
    if esp::volume(path).is_some() {
        return Err(FsError::NotSupported);
    }
    if let Some((drive, rest)) = fat_drive::volume(path) {
        return drive.lock().set_attributes(rest, attrs);
    }
    links::following(path, |path| set_stored_attributes(path, attrs, checked))
}

fn set_stored_attributes(path: &str, attrs: u8, checked: (u16, u16, u16)) -> Result<(), FsError> {
    let Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path: relative, .. })
        = prepare_detached_stat(path, false)
    else {
        return Err(FsError::NotSupported);
    };
    if relative == "/" {
        return Err(FsError::PermissionDenied);
    }
    driver.lock_inner().set_dos_attributes(&relative, attrs, checked)?;
    if let Some(state) = vfs_lock().as_mut() {
        for file in state.open_files.iter_mut().flatten() {
            if matches!(file.fs_id, 3 | 6) && !file.path_retired && file.path.eq_ignore_ascii_case(path) {
                file.dos_attrs = attrs;
            }
        }
    }
    Ok(())
}
