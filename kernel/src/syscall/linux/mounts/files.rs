//! Namespace-local regular file bind mounts.
use super::*;
use crate::fs::{
    file::FileType,
    vfs::{self, file_bind},
};

/// Return both the pinned file and the exact mount it came from. Check
/// the route again when publishing so a concurrent pivot cannot redirect it.
pub(super) fn bind_file(source: &str, native: &str) -> Result<(Arc<file_bind::Pin>, Arc<()>), i32> {
    let Some(tmpfs::Route::Disk {
        backing,
        pin: mount,
        ..
    }) = private_mount(native)
    else {
        return Err(EOPNOTSUPP);
    };
    let pin = file_bind::pin(backing).map_err(fs_errno)?;
    // Reserve before validation. An earlier path check alone would leave
    // a window for replacing a file with a symlink.
    let stat = vfs::lstat(&canonical(source)?).map_err(fs_errno)?;
    if stat.is_symlink || stat.file_type != FileType::Regular {
        return Err(EOPNOTSUPP);
    }
    Ok((pin, mount))
}
