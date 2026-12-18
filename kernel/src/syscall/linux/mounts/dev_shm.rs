//! One boot-lifetime shared-memory tree per LXE root filesystem. A private
//! namespace initially sees this mount and may cover it with a different
//! tmpfs. The first pivot turns the inherited mount into an ordinary bind
//! so recursive binds, detach and changes to mount flags keep working.

use super::*;

pub(super) const PATH: &str = "/dev/shm";

#[cfg(target_arch = "x86_64")]
fn volume(root: &str) -> Result<Arc<tmpfs::Volume>, i32> {
    use crate::sync::spinlock::Spinlock;
    // The global tmpfs page/node limits also apply to these filesystems.
    // Bound the number of retained root names independently of those limits.
    static ROOTS: Spinlock<Vec<(String, Arc<tmpfs::Volume>)>> = Spinlock::new(Vec::new());
    if let Some((_, volume)) = ROOTS.lock().iter().find(|(path, _)| path == root) {
        return Ok(volume.clone());
    }
    // Allocate and perform any ownership lookups outside the registry lock.
    let candidate = tmpfs::Volume::dev_shm().map_err(fs_errno)?;
    let mut roots = ROOTS.lock();
    if let Some((_, existing)) = roots.iter().find(|(path, _)| path == root) {
        return Ok(existing.clone());
    }
    if roots.len() >= 64 {
        return Err(28);
    }
    roots.try_reserve(1).map_err(|_| ENOMEM)?;
    roots.push((String::from(root), candidate.clone()));
    Ok(candidate)
}

pub(super) fn route(root: &str, path: &str) -> Option<tmpfs::Route> {
    #[cfg(target_arch = "x86_64")]
    if linux_path_under_rootfs(PATH, path) {
        return Some(match volume(root) {
            Ok(fs) => tmpfs::Route::Ram(fs, rebase(path, PATH, "/")),
            // Never store shared memory on the covered disk after failure.
            Err(_) => tmpfs::Route::Hidden,
        });
    }
    None
}

pub(super) fn initial(root: &str) -> Result<Option<Arc<tmpfs::Volume>>, i32> {
    #[cfg(target_arch = "x86_64")]
    return volume(root).map(Some);
    #[cfg(not(target_arch = "x86_64"))]
    Ok(None)
}
