//! Deleting a name on exFAT, and what the open files of that name need then.
use super::*;

/// Returns false if `path` is on no such volume. The caller has checked what
/// it may delete.
pub(super) fn on_exfat(path: &str) -> Result<bool, FsError> {
    sync_open_exfat_path(path, Reach::Others)?;
    let Some(plan) = prepare_detached_delete(path)? else { return Ok(false) };
    let exfat = matches!(&plan.backend, DetachedDeleteBackend::ExFat(_));
    let _gate = extent::gate(path);
    #[cfg(target_arch = "x86_64")]
    let _leaving = shm::content_leaves(path);
    execute_detached_delete(plan)?;
    if exfat {
        #[cfg(target_arch = "x86_64")]
        file_pages::removed(path);
        if let Some(state) = vfs_lock().as_mut() {
            for file in state.open_files.iter_mut().flatten() {
                if extent::same_name(file, path) {
                    file.path_retired = true;
                }
            }
            links::name_deleted(state, path);
        }
    }
    Ok(true)
}
