//! USB sticks and memory cards with FAT.
//!
//! The volumes have their own lock. Nothing here reads from the disk while
//! the lock of the VFS is held.
use super::*;
use crate::drivers::storage::blockdev::BlockDevice;
use crate::fs::fat::volume::{same, Medium, Node, Volume};
use crate::fs::permissions::{check_permission, PERM_CREATE, PERM_DELETE, PERM_MODIFY};
use core::sync::atomic::{AtomicU32, Ordering};

pub(super) const ID: u32 = 12;

#[derive(Clone, Copy)]
pub(super) struct Disk {
    #[cfg(target_arch = "x86_64")]
    attachment: crate::drivers::storage::Attachment,
    disk: u8,
    start: u32,
}

impl Disk {
    fn current(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        return self.attachment.current();
        #[cfg(target_arch = "aarch64")]
        true
    }

    fn flush(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        return self.attachment.flush();
        #[cfg(target_arch = "aarch64")]
        crate::fs::blockcache::order::barrier(self.disk)
    }
}

impl Medium for Disk {
    fn read(&self, sector: u32, buf: &mut [u8]) -> bool {
        let count = (buf.len() / 512) as u32;
        // `mount` has checked that the whole volume has 32-bit sectors.
        self.current() && crate::drivers::storage::read_sectors_on_disk(self.disk, self.start + sector, count, buf)
    }
    fn write(&self, sector: u32, buf: &[u8]) -> bool {
        self.current() && crate::drivers::storage::write_sectors_on_disk(self.disk, self.start + sector, (buf.len() / 512) as u32, buf)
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
    let disk = Disk {
        disk: device.disk_id,
        start: device.start_lba as u32,
        #[cfg(target_arch = "x86_64")]
        attachment: crate::drivers::storage::Attachment::capture(device.disk_id),
    };
    // The path was resolved before capture. An unplug retires the public
    // device ID even if the same disk number is already in use again.
    let live = crate::drivers::storage::blockdev::get_device(device.id).ok_or(FsError::IoError)?;
    if (live.disk_id, live.start_lba, live.size_sectors)
        != (device.disk_id, device.start_lba, device.size_sectors)
    {
        return Err(FsError::IoError);
    }
    let mut volume = Volume::open(disk, device.size_sectors)?;
    #[cfg(target_arch = "x86_64")]
    if crate::drivers::storage::read_only(device.disk_id) {
        volume.protect();
    }
    crate::serial_println!("vfs: {} has {:?}", path, volume.kind);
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
    if !disk.current() { return Err(FsError::IoError); }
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

/// Every call that changes something asks here first. FAT knows no owners,
/// but a program in a sandbox stays restricted.
pub(super) fn change(path: &str) -> Result<(), FsError> {
    if volume(path).is_some() && !check_permission(0, 0, MODE, PERM_MODIFY | PERM_CREATE | PERM_DELETE) {
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

/// Everything is allowed to everyone, as on other sticks. Files with the
/// read-only attribute can only be read. Format of `fs::permissions`.
const MODE: u16 = 0xfff;
const READ_ONLY: u8 = 1;

fn kind_of(node: &Node) -> (FileType, u16) {
    if node.directory {
        (FileType::Directory, MODE)
    } else {
        (FileType::Regular, if node.attributes & READ_ONLY != 0 { 0x111 } else { MODE })
    }
}

/// Read-only, hidden, system and archive, as Windows shows them
fn dos(node: &Node) -> u8 {
    node.attributes & 0x27
}

pub(super) fn open(drive: &Drive, path: &str, rest: &str, flags: FileFlags) -> Result<FileDescriptor, FsError> {
    let node = {
        let mut volume = drive.lock();
        let node = match volume.find(rest) {
            Err(FsError::NotFound) if flags.create => volume.create(rest, false)?,
            found => found?,
        };
        if flags.write && node.directory {
            return Err(FsError::IsADirectory);
        }
        if (flags.write || flags.truncate) && node.attributes & READ_ONLY != 0 {
            return Err(FsError::PermissionDenied);
        }
        if flags.truncate && flags.write && node.size != 0 { volume.resize(rest, 0)? } else { node }
    };
    if flags.truncate {
        publish(path, &node);
    }
    let (file_type, mode) = kind_of(&node);
    insert_detached_open(DetachedOpenResult {
        owner: None,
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

/// Open files with this path, in any spelling
fn opened<'a>(state: &'a mut VfsState, path: &'a str) -> impl Iterator<Item = &'a mut OpenFile> + 'a {
    state.open_files.iter_mut().flatten().filter(move |file| file.fs_id == ID && same(&file.path, path))
}

/// All descriptions of a file learn where it is and how large.
pub(super) fn publish(path: &str, node: &Node) {
    if let Some(state) = vfs_lock().as_mut() {
        for file in opened(state, path) {
            file.inode = node.cluster;
            file.size = node.size as u64;
            file.times = node.modified.into();
        }
    }
}

pub(super) fn write(drive: &Drive, path: &str, offset: u64, data: &[u8]) -> Result<Node, FsError> {
    // The path, because a stick that is gone has none. Files are not known
    // by their first cluster: empty ones have none.
    let (current, rest) = volume(path).ok_or(FsError::BadFd)?;
    if !Arc::ptr_eq(&current, drive) {
        return Err(FsError::BadFd);
    }
    let node = current.lock().write(rest, offset, data);
    node
}

/// As in Windows, an open file cannot be removed.
fn unused(path: &str) -> Result<(), FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if opened(state, path).next().is_some() { Err(FsError::Busy) } else { Ok(()) }
}

pub(super) fn delete(drive: &Drive, path: &str, rest: &str) -> Result<(), FsError> {
    let mut volume = drive.lock();
    unused(path)?;
    volume.remove(rest)
}

pub(super) fn rename(old: &str, new: &str) -> Option<Result<(), FsError>> {
    let ((drive, from), (other, to)) = match (volume(old), volume(new)) {
        (None, None) => return None,
        (Some(from), Some(to)) => (from, to),
        // Programs copy instead.
        _ => return Some(Err(FsError::NotSupported)),
    };
    if !Arc::ptr_eq(&drive, &other) {
        return Some(Err(FsError::NotSupported));
    }
    let mut volume = drive.lock();
    if !same(old, new) {
        if let Err(e) = unused(new) {
            return Some(Err(e));
        }
    }
    let result = volume.rename(from, to);
    if result.is_ok() {
        if let Some(state) = vfs_lock().as_mut() {
            for file in state.open_files.iter_mut().flatten().filter(|file| file.fs_id == ID) {
                // The file itself, or one inside of the folder
                let end = file.path.char_indices().map(|(i, _)| i).chain([file.path.len()])
                    .find(|&i| matches!(file.path.as_bytes().get(i), None | Some(b'/')) && same(&file.path[..i], old));
                if let Some(end) = end {
                    file.path = alloc::format!("{new}{}", &file.path[end..]);
                }
            }
        }
    }
    Some(result)
}

pub(super) fn set_times(drive: &Drive, path: &str, rest: &str, change: TimeUpdate) -> Result<FileTimes, FsError> {
    // Of the last access the format keeps the day at most.
    let node = {
        let mut volume = drive.lock();
        if let Some((seconds, _)) = change.mtime {
            volume.set_modified(rest, seconds)?;
        }
        volume.find(rest)?
    };
    publish(path, &node);
    Ok(node.modified.into())
}

/// Of all rights the format only knows whether a file may be changed. Asking
/// for what holds anyway succeeds, programs do that after copying.
pub(super) fn set_mode(drive: &Drive, rest: &str, mode: u16) -> Result<(), FsError> {
    let mut volume = drive.lock();
    let node = volume.find(rest)?;
    if node.directory {
        return Ok(());
    }
    let writable = match crate::fs::permissions::posix::decode(mode) {
        Some(bits) => bits & 0o222 != 0,
        None => mode & 0x222 != 0,
    };
    let attributes = if writable { node.attributes & !READ_ONLY } else { node.attributes | READ_ONLY };
    if attributes == node.attributes { Ok(()) } else { volume.set_attributes(rest, attributes) }
}

/// Bring the volume to a state in which it can be pulled out, and return its
/// disk. The caller stores the disk's cache afterwards.
pub(super) fn put_away(drive: &Drive, clean: bool) -> u8 {
    let mut volume = drive.lock();
    if clean && volume.medium().current() {
        // A failure has made it read-only already.
        let _ = volume.close();
    }
    volume.medium().disk
}

/// Everything written so far is on the medium.
pub(super) fn settle(drive: &Drive) -> Result<(), FsError> {
    let disk = {
        let mut volume = drive.lock();
        let disk = *volume.medium();
        if !disk.current() { return Err(FsError::IoError); }
        volume.close()?;
        disk
    };
    // A device flush cannot recover sectors that failed to leave the cache.
    if !disk.current() || !crate::fs::blockcache::writeback_flush_checked(disk.disk).1
        || !disk.flush()
    {
        return Err(FsError::IoError);
    }
    Ok(())
}

pub(super) fn space(drive: &Drive) -> StatFs {
    let (total_bytes, free_bytes) = drive.lock().space();
    StatFs { total_bytes, used_bytes: total_bytes - free_bytes, free_bytes }
}
