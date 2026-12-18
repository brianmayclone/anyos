//! Dedicated mount for mkimage's UEFI boot volume. Never issue boot-volume
//! I/O under the VFS lock or treat an unrecognized ESP as an anyOS image.
use super::*;
use crate::fs::fat::esp::Esp;

pub(super) const ID: u32 = 10;
pub(super) type Volume = Arc<Mutex<Esp>>;

#[cfg(target_arch = "x86_64")]
pub fn mount_uefi_boot() {
    use crate::drivers::storage::blockdev;
    use crate::fs::partition::PartitionType;
    if boot_blockdev_id().is_some() {
        return;
    }
    let Some(root) = root_blockdev_id().and_then(blockdev::get_device) else {
        return;
    };
    if root.disk_id != 0
        || root.part_type != PartitionType::GptBasicData
        || root.partition != Some(1)
    {
        return;
    }
    let devices = blockdev::list_devices();
    let mut candidates = devices
        .iter()
        .filter(|d| d.disk_id == 0 && d.part_type == PartitionType::GptEsp);
    let Some(dev) = candidates.next() else { return };
    if candidates.next().is_some()
        || dev.partition != Some(0)
        || dev.start_lba != 2048
        || dev.start_lba.checked_add(dev.size_sectors) != Some(root.start_lba)
        || root.start_lba > u32::MAX as u64
    {
        return;
    }
    let driver = match Esp::probe(dev.start_lba as u32, dev.size_sectors as u32) {
        Ok(driver) => driver,
        Err(e) => {
            crate::serial_verbose_println!("  ESP not mounted: {:?}", e);
            return;
        }
    };
    let mut vfs = vfs_lock();
    let Some(state) = vfs.as_mut() else { return };
    if state.root_fs_type != Some(FsType::ExFat)
        || state.mount_points.iter().any(|m| m.path == "/boot")
    {
        return;
    }
    state.esp = Some(Arc::new(Mutex::new(driver)));
    state.mount_points.push(MountPoint {
        path: "/boot".into(),
        fs_type: FsType::Fat,
        device_id: dev.id as u32,
    });
    set_boot_blockdev_id(dev.id);
    crate::serial_println!("  Mounted /boot (anyOS FAT16 ESP, device {})", dev.id);
}

pub(super) fn volume(path: &str) -> Option<(Volume, &str)> {
    let rel = path.strip_prefix("/boot")?;
    if !rel.is_empty() && !rel.starts_with('/') {
        return None;
    }
    let vfs = vfs_lock();
    let driver = vfs.as_ref()?.esp.clone()?;
    Some((driver, if rel.is_empty() { "/" } else { rel }))
}

pub(super) fn open(
    driver: &Volume,
    path: &str,
    rel: &str,
    flags: FileFlags,
) -> Result<FileDescriptor, FsError> {
    let (inode, file_type, size) = driver.lock().open(rel, flags)?;
    insert_detached_open(DetachedOpenResult {
        dos_attrs: 0,
        swap_reservation: 0,
        mode: if file_type == FileType::Directory { 0o755 } else { 0o644 },
        times: Default::default(),
        path: path.into(),
        file_type,
        flags,
        size: size as u64,
        fs_id: ID,
        inode,
        parent_cluster: 0,
    })
}

pub(super) fn stat(driver: &Volume, path: &str) -> Result<StatResult, FsError> {
    let driver = driver.lock();
    let (_, file_type, size, mtime) = driver.reader().stat_path(path)?;
    let mode = if file_type == FileType::Directory {
        0o755
    } else {
        0o644
    };
    Ok(StatResult {
        dos_attrs: 0,
        file_type,
        size: size as u64,
        is_symlink: false,
        uid: 0,
        gid: 0,
        mode,
        times: mtime.into(),
    })
}

pub(super) fn read_dir(driver: &Volume, rel: &str) -> Result<Vec<DirEntry>, FsError> {
    let driver = driver.lock();
    let fs = driver.reader();
    let (inode, kind, _) = fs.lookup(rel)?;
    if kind != FileType::Directory {
        return Err(FsError::NotADirectory);
    }
    fs.read_dir(inode)
}

pub(super) fn read_all(driver: &Volume, rel: &str) -> Result<Vec<u8>, FsError> {
    let driver = driver.lock();
    let fs = driver.reader();
    let (inode, kind, size) = fs.lookup(rel)?;
    if kind != FileType::Regular {
        return Err(FsError::IsADirectory);
    }
    fs.read_file_all(inode, size)
}

pub(super) fn rename(old: &str, new: &str) -> Result<Option<()>, FsError> {
    match (volume(old), volume(new)) {
        (None, None) => Ok(None),
        (Some((driver, from)), Some((_, to))) => {
            driver.lock().rename(from, to)?;
            Ok(Some(()))
        }
        _ => Err(FsError::PermissionDenied),
    }
}
