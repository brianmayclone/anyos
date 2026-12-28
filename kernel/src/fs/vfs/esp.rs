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
    if root.part_type != PartitionType::GptBasicData || root.partition.is_none() {
        return;
    }
    let devices = blockdev::list_devices();
    let mut candidates = devices.iter().filter(|d| {
        d.disk_id == root.disk_id
            && d.part_type == PartitionType::GptEsp
            && d.start_lba.checked_add(d.size_sectors) == Some(root.start_lba)
    });
    let Some(dev) = candidates.next() else { return };
    if candidates.next().is_some() || dev.partition.is_none() || root.start_lba > u32::MAX as u64 {
        return;
    }
    let driver = match Esp::probe(dev.disk_id, dev.start_lba as u32, dev.size_sectors as u32) {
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
        owner: 0,
        way: Vec::new(),
    });
    set_boot_blockdev_id(dev.id);
    crate::serial_println!("  Mounted /boot (anyOS FAT16 ESP, device {})", dev.id);
}

pub(super) const UPDATE_ID: u32 = 11;
pub(super) const UPDATE: &str = "/mnt/updateesp";
pub(super) const TARGET: &str = "/mnt/target";

fn split(path: &str) -> Option<(u32, &str)> {
    let (id, rel) = if let Some(rel) = path.strip_prefix(UPDATE) {
        (UPDATE_ID, rel)
    } else {
        (ID, path.strip_prefix("/boot")?)
    };
    (rel.is_empty() || rel.starts_with('/')).then_some((id, if rel.is_empty() { "/" } else { rel }))
}

pub(super) fn relative(path: &str) -> Result<&str, FsError> {
    split(path).map(|(_, rel)| rel).ok_or(FsError::BadFd)
}

pub(super) fn handle(state: &VfsState, id: u32, path: &str) -> Result<Volume, FsError> {
    // Surprise detach retires the path but keeps the descriptor allocated.
    // Never let an old fsync or a detached read target replacement media.
    if split(path).map(|p| p.0) != Some(id) {
        return Err(FsError::BadFd);
    }
    match id {
        ID => state.esp.clone(),
        UPDATE_ID => state.update_esp.clone(),
        _ => None,
    }
    .ok_or(FsError::BadFd)
}

pub(super) fn volume(path: &str) -> Option<(Volume, &str)> {
    let (id, rel) = split(path)?;
    let vfs = vfs_lock();
    Some((handle(vfs.as_ref()?, id, path).ok()?, rel))
}

#[cfg(target_arch = "x86_64")]
pub(super) fn mount_update(device: &str) -> Result<(), FsError> {
    use crate::drivers::storage::blockdev;
    use crate::fs::partition::PartitionType;
    if !crate::task::scheduler::current_thread_is_root()
        || !crate::boot::SETUP_MODE.load(core::sync::atomic::Ordering::Acquire)
    {
        return Err(FsError::PermissionDenied);
    }
    let dev = resolve_mount_device(device)?;
    let _guard = blockdev::try_change(dev.disk_id).ok_or(FsError::Busy)?;
    if dev.partition.is_none()
        || dev.part_type != PartitionType::GptEsp
        || !matches!(dev.size_sectors, 63488 | 65536) // installer 31 MiB or mkimage 32 MiB
        || dev.start_lba < 34
        || dev
            .start_lba
            .checked_add(dev.size_sectors)
            .is_none_or(|end| end > u64::from(u32::MAX))
        || boot_blockdev_id() == Some(dev.id)
        || root_blockdev_id()
            .and_then(blockdev::get_device)
            .is_some_and(|root| root.disk_id == dev.disk_id)
    {
        return Err(FsError::PermissionDenied);
    }
    // Hold the disk change lease, but never perform sector I/O under VFS.
    // Recheck the exact mounted target after probing the FAT and boot tree.
    let target = |state: &VfsState| -> Result<u8, FsError> {
        if state.update_esp.is_some()
            || state.mount_points.iter().any(|mp| {
                on_volume(&mp.path, UPDATE)
                    || (mp.device_id == u32::from(dev.id)
                        && matches!(
                            mp.fs_type,
                            FsType::Fat | FsType::ExFat | FsType::Ntfs
                        ))
            })
            || state
                .open_files
                .iter()
                .flatten()
                .any(|file| on_volume(&file.path, UPDATE))
        {
            return Err(FsError::Busy);
        }
        let mp = state
            .mount_points
            .iter()
            .find(|mp| mp.path == TARGET && mp.fs_type == FsType::ExFat)
            .ok_or(FsError::NotFound)?;
        u8::try_from(mp.device_id).map_err(|_| FsError::InvalidPath)
    };
    let id = target(vfs_lock().as_ref().ok_or(FsError::IoError)?)?;
    let root = blockdev::get_device(id).ok_or(FsError::NotFound)?;
    if root.disk_id != dev.disk_id
        || root.partition.is_none()
        || root.part_type != PartitionType::GptBasicData
        || root.start_lba != dev.start_lba + dev.size_sectors
        || blockdev::get_device(dev.id).is_none()
    {
        return Err(FsError::PermissionDenied);
    }
    // Reject overlapping GPT aliases, even if a damaged table produced a
    // plausible pair in its first two records.
    let end = root
        .start_lba
        .checked_add(root.size_sectors)
        .ok_or(FsError::InvalidPath)?;
    if root.size_sectors == 0
        || blockdev::list_devices().iter().any(|other| {
            other.disk_id == dev.disk_id
                && other.partition.is_some()
                && other.id != id
                && other.id != dev.id
                && other.start_lba < end
                && other.start_lba.saturating_add(other.size_sectors) > dev.start_lba
        })
    {
        return Err(FsError::PermissionDenied);
    }
    let mut b = [0; 512];
    if !crate::drivers::storage::read_sectors_on_disk(dev.disk_id, root.start_lba as u32, 1, &mut b)
        || &b[3..11] != b"EXFAT   "
        || b[72..80] != root.size_sectors.to_le_bytes()
        || b[100..104] != 0x414e594fu32.to_le_bytes()
        || b[108] != 9
        || b[510..] != [0x55, 0xaa]
    {
        return Err(FsError::NotSupported);
    }
    let driver = Esp::probe(dev.disk_id, dev.start_lba as u32, dev.size_sectors as u32)?
        .for_upgrade(dev.id)?;
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if target(state)? != id {
        return Err(FsError::Busy);
    }
    state.update_esp = Some(Arc::new(Mutex::new(driver)));
    state.mount_points.push(MountPoint {
        path: UPDATE.into(),
        fs_type: FsType::Fat,
        device_id: dev.id as u32,
        owner: 0,
        way: Vec::new(),
    });
    Ok(())
}

pub(super) fn unmount_update() -> Result<(), FsError> {
    if !crate::task::scheduler::current_thread_is_root() {
        return Err(FsError::PermissionDenied);
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let volume = state.update_esp.as_ref().ok_or(FsError::NotFound)?;
    // Every successful ESP mutation already flushed the hardware. Refuse
    // both live descriptors and operations between lookup and fd insertion.
    if Arc::strong_count(volume) != 1
        || state
            .open_files
            .iter()
            .flatten()
            .any(|file| on_volume(&file.path, UPDATE))
    {
        return Err(FsError::Busy);
    }
    state.mount_points.retain(|mp| mp.path != UPDATE);
    let old = state.update_esp.take();
    drop(vfs);
    drop(old);
    Ok(())
}

pub(super) fn open(
    driver: &Volume,
    path: &str,
    rel: &str,
    flags: FileFlags,
) -> Result<FileDescriptor, FsError> {
    let (inode, file_type, size) = driver.lock().open(rel, flags)?;
    insert_detached_open(DetachedOpenResult {
        owner: None,
        dos_attrs: 0,
        swap_reservation: 0,
        mode: if file_type == FileType::Directory {
            0o755
        } else {
            0o644
        },
        times: Default::default(),
        path: path.into(),
        file_type,
        flags,
        size: size as u64,
        fs_id: split(path).ok_or(FsError::BadFd)?.0,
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
        (Some((driver, from)), Some((other, to))) if Arc::ptr_eq(&driver, &other) => {
            driver.lock().rename(from, to)?;
            Ok(Some(()))
        }
        _ => Err(FsError::PermissionDenied),
    }
}
