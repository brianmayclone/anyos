//! USB sticks and memory cards with FAT, read-only.
//!
//! The volumes have their own lock. Nothing here reads from the disk while
//! the lock of the VFS is held.
use super::*;
use crate::drivers::storage::blockdev::BlockDevice;
use crate::fs::fat::volume::{Medium, Node, Volume};
use core::sync::atomic::{AtomicU32, Ordering};

pub(super) const ID: u32 = 12;

pub(super) struct Disk {
    disk: u8,
    start: u32,
}

impl Medium for Disk {
    fn read(&self, sector: u32, buf: &mut [u8]) -> bool {
        let count = (buf.len() / 512) as u32;
        // `mount` has checked that the whole volume has 32-bit sectors.
        crate::drivers::storage::read_sectors_on_disk(self.disk, self.start + sector, count, buf)
    }
}

pub(super) type Drive = Arc<Mutex<Volume<Disk>>>;
pub(super) type Guard = crate::sync::mutex::MutexGuard<'static, Volume<Disk>>;

/// # Safety
/// The caller keeps the drive longer than the reference and its guards.
pub(super) unsafe fn outlived(drive: &Drive) -> &'static Mutex<Volume<Disk>> {
    unsafe { &*Arc::as_ptr(drive) }
}

/// Most systems have no such volume. Then a path costs nothing here.
static MOUNTED: AtomicU32 = AtomicU32::new(0);

pub(super) fn mount(path: &str, device: BlockDevice) -> Result<(), FsError> {
    device.start_lba.checked_add(device.size_sectors)
        .filter(|end| *end <= u32::MAX as u64)
        .ok_or(FsError::NotSupported)?;
    let disk = Disk { disk: device.disk_id, start: device.start_lba as u32 };
    let volume = Volume::open(disk, device.size_sectors)?;
    crate::serial_println!("vfs: {} has {:?}, read-only", path, volume.kind);
    let root = root_blockdev_id().map(u32::from);
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if state.mount_points.iter().any(|mp| {
        // "/" is listed as device 0, which can also be a stick that was there at the start.
        let id = if mp.path == "/" { root } else { Some(mp.device_id) };
        mp.path == path || id == Some(device.id as u32) && matches!(mp.fs_type, FsType::Fat | FsType::ExFat)
    }) {
        return Err(FsError::AlreadyExists);
    }
    state.fat_drives.push((path.into(), Arc::new(Mutex::new(volume))));
    state.mount_points.push(MountPoint { path: path.into(), fs_type: FsType::Fat, device_id: device.id as u32, owner: 0, way: Vec::new() });
    MOUNTED.store(state.fat_drives.len() as u32, Ordering::Release);
    Ok(())
}

/// Forget the volumes that `gone` selects. Open files keep theirs until they
/// are closed, `detach_disk` takes their path away.
pub(super) fn forget(state: &mut VfsState, gone: impl Fn(&str) -> bool) {
    state.fat_drives.retain(|(path, _)| !gone(path));
    MOUNTED.store(state.fat_drives.len() as u32, Ordering::Release);
}

pub(super) fn handle(state: &VfsState, path: &str) -> Result<Drive, FsError> {
    let (mount, _, kind) = find_submount(path, &state.mount_points).ok_or(FsError::BadFd)?;
    state.fat_drives.iter()
        .find(|(at, _)| kind == FsType::Fat && at == mount)
        .map(|(_, drive)| drive.clone())
        .ok_or(FsError::BadFd)
}

/// The volume of a path and the path on it
pub(super) fn volume(path: &str) -> Option<(Drive, &str)> {
    if MOUNTED.load(Ordering::Acquire) == 0 {
        return None;
    }
    let vfs = vfs_lock();
    let state = vfs.as_ref()?;
    let (_, rest, _) = enter_submount(path, &state.mount_points)?;
    Some((handle(state, path).ok()?, rest))
}

/// Every call that changes something asks here first.
pub(super) fn change(path: &str) -> Result<(), FsError> {
    if volume(path).is_some() { Err(FsError::ReadOnly) } else { Ok(()) }
}

/// Everyone may read, in the native format of `fs::permissions`.
const MODE: u16 = 0x111;

fn kind_of(node: &Node) -> (FileType, u16) {
    (if node.directory { FileType::Directory } else { FileType::Regular }, MODE)
}

/// Read-only, hidden, system and archive, as Windows shows them
fn dos(node: &Node) -> u8 {
    node.attributes & 0x27
}

pub(super) fn open(drive: &Drive, path: &str, rest: &str, flags: FileFlags) -> Result<FileDescriptor, FsError> {
    let node = drive.lock().find(rest)?;
    let (file_type, mode) = kind_of(&node);
    insert_detached_open(DetachedOpenResult {
        dos_attrs: dos(&node),
        swap_reservation: 0,
        mode,
        times: node.modified.into(),
        path: path.into(),
        file_type,
        flags,
        size: node.size as u64,
        fs_id: ID,
        inode: node.cluster,
        parent_cluster: 0,
    })
}

pub(super) fn stat(drive: &Drive, rest: &str) -> Result<StatResult, FsError> {
    let node = drive.lock().find(rest)?;
    let (file_type, mode) = kind_of(&node);
    Ok(StatResult {
        dos_attrs: dos(&node),
        file_type,
        size: node.size as u64,
        is_symlink: false,
        uid: 0,
        gid: 0,
        mode,
        times: node.modified.into(),
    })
}

pub(super) fn read_dir(drive: &Drive, rest: &str) -> Result<Vec<DirEntry>, FsError> {
    let entries = {
        let mut volume = drive.lock();
        let node = volume.find(rest)?;
        if !node.directory {
            return Err(FsError::NotADirectory);
        }
        volume.folder(node.cluster)?
    };
    Ok(entries.iter().map(|entry| {
        let (file_type, mode) = kind_of(&entry.node);
        DirEntry {
            mtime_nsec: 0,
            dos_attrs: dos(&entry.node),
            mtime: entry.node.modified,
            name: entry.name.clone(),
            file_type,
            size: entry.node.size as u64,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode,
        }
    }).collect())
}

pub(super) fn read_all(drive: &Drive, rest: &str) -> Result<Vec<u8>, FsError> {
    let mut volume = drive.lock();
    let node = volume.find(rest)?;
    if node.directory {
        return Err(FsError::IsADirectory);
    }
    volume.content(&node)
}

pub(super) fn space(drive: &Drive) -> StatFs {
    let (total_bytes, free_bytes) = drive.lock().space();
    StatFs { total_bytes, used_bytes: total_bytes - free_bytes, free_bytes }
}
