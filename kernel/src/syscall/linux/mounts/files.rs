//! Pins for disk-backed objects in private LXE mount namespaces.
use super::*;
use crate::fs::{
    file::FileType,
    vfs::{self, file_bind},
};

/// Return both the pinned file and the exact mount it came from. Check
/// the route again when publishing so a concurrent pivot cannot redirect it.
pub(super) fn pin_path(
    source: &str,
    native: &str,
    kind: FileType,
) -> Result<(Arc<file_bind::Pin>, Arc<()>), i32> {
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
    if stat.is_symlink || stat.file_type != kind {
        return Err(EOPNOTSUPP);
    }
    Ok((pin, mount))
}

/// Before pivot_root an OCI runtime attaches regular configuration files
/// from the original root. Reserve both names until the last namespace
/// releases the binding. Neither lookup may follow a replacement symlink.
pub(super) fn bind_before_pivot(
    ns: &MountNamespace,
    source: &str,
    target: &str,
) -> Result<(), i32> {
    if scheduler::current_linux_identity().scope.is_some() || overlap(source, target) {
        return Err(EPERM);
    }
    let root = current_linux_rootfs();
    let pin = |path: &str| {
        let native = format!("{}{}", root, path);
        if !tmpfs::native_path(&native) {
            return Err(EOPNOTSUPP);
        }
        let pin = file_bind::pin(native).map_err(fs_errno)?;
        let stat = vfs::lstat(&canonical(path)?).map_err(fs_errno)?;
        if stat.file_type != FileType::Regular || stat.is_symlink {
            return Err(EOPNOTSUPP);
        }
        Ok(pin)
    };
    let source_pin = pin(source)?;
    let covered = pin(target)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS {
        return Err(ENOMEM);
    }
    if pivoted(&table)
        || covering(&table, source).is_some_and(|b| !disk_ancestor(b, source))
        || !covering(&table, target)
            .is_some_and(|parent| disk_ancestor(parent, target) && parent.master == 0)
        || table
            .iter()
            .any(|b| linux_path_under_rootfs(target, &b.target))
    {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from(source),
        target: Arc::from(target),
        flags: 0,
        ram: None,
        entry: Some(BindEntry::PinnedFile {
            source: source_pin,
            _covered: covered,
        }),
    });
    Ok(())
}
