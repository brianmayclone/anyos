//! Virtual File System (VFS) -- unified interface for file descriptors, open/read/write/close.
//! Delegates to the mounted filesystem (exFAT or FAT16) and manages the global open file table.

mod cache;
mod calm;
pub(crate) use calm::{calm, Calm};
pub(crate) mod confined;
mod protected;
pub(crate) mod foreign;
pub(crate) use protected::system_image;
mod esp;
mod fat_drive;
mod extent;
#[cfg(feature = "kunit")]
pub(crate) mod extent_test;
#[cfg(feature = "kunit")]
pub(crate) mod readable_test;
pub(crate) mod file_bind;
pub(crate) mod links;
pub(crate) mod ofd;
#[cfg(target_arch = "x86_64")]
pub use esp::mount_uefi_boot;
#[cfg(target_arch = "x86_64")]
pub(crate) mod shm;
#[cfg(target_arch = "x86_64")]
pub(crate) mod file_pages;
#[cfg(target_arch = "x86_64")]
pub(crate) mod mapped;
pub(crate) mod path;
mod types;
pub(crate) mod tmpfs;
pub(crate) mod dos;

use self::path::{dev_name, find_submount, is_dev_path, resolve_exfat_path, split_parent_name};
pub use self::types::{Filesystem, FsError, FsType, StatFs, StatResult};
use crate::fs::devfs::DevFs;
use crate::fs::exfat::{ExFatFs, ExFatFsDriver};
use crate::fs::fat::{FatFs, FatFsDriver};
use crate::fs::file::{DirEntry, FileDescriptor, FileFlags, FileType, OpenFile, ReadAheadState};
use crate::fs::iso9660::Iso9660Fs;
use crate::fs::ntfs::{NtfsFs, NtfsFsDriver};
use crate::fs::overlayfs::OverlayFs;
use crate::fs::smbfs::SmbFs;
use crate::fs::timestamps::{FileTimes, TimeUpdate};
use crate::sync::mutex::{Mutex, MutexGuard};
use crate::task::confinement;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};
use core::panic::Location;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Bound the system-wide pool separately from a process's descriptor
/// limit. An IDE and its build workers can each hold hundreds of archives.
/// The slot vector grows on demand. Only the gates and bitmap are fixed.
const MAX_OPEN_FILES: usize = 4096;

// An exFAT append can drop VFS for disk I/O. Serialize its snapshot,
// execution and completion with writers, metadata commits and final close
// on that slot. Always take ONE slot lock before VFS, never in reverse.
// These gates protect no inline data. Keep the same yielding backoff as
// Mutex, without taking two additional interrupt-disabling spinlocks for
// every seek or read.
/// The owner is its thread number plus 1, or 0.
struct SlotGate { owner: AtomicU32 }
/// The gate and the owner that this writer has entered there
struct SlotWriter(&'static SlotGate, u32);

impl SlotGate {
    const fn new() -> Self {
        Self { owner: AtomicU32::new(0) }
    }

    fn is_held(&self) -> bool {
        self.owner.load(Ordering::Acquire) != 0
    }

    fn try_lock(&'static self) -> Option<SlotWriter> {
        if self.owner.load(Ordering::Relaxed) != 0 {
            return None;
        }
        self.replace_owner(0)
    }

    fn replace_owner(&'static self, old: u32) -> Option<SlotWriter> {
        let own = crate::task::scheduler::pinned_current_tid() + 1;
        self.owner.compare_exchange(old, own, Ordering::Acquire, Ordering::Relaxed).ok()?;
        Some(SlotWriter(self, own))
    }

    fn lock(&'static self) -> SlotWriter {
        let mut attempts = 0;
        loop {
            if let Some(writer) = self.try_lock() {
                return writer;
            }
            crate::task::scheduler::contention_backoff(&mut attempts);
            // About half a second. Many accesses to a slow disk take longer.
            if attempts % 512 == 0 {
                if let Some(writer) = self.inherit() {
                    return writer;
                }
            }
        }
    }

    /// Take the gate from a thread that has ended. A program that crashes
    /// ends at once, also its threads that are inside a system call.
    #[cold]
    fn inherit(&'static self) -> Option<SlotWriter> {
        let owner = self.owner.load(Ordering::Acquire);
        if owner <= 1 || !crate::task::scheduler::thread_is_gone(owner - 1) {
            return None;
        }
        let writer = self.replace_owner(owner)?;
        crate::serial_println!("vfs: T{} ended with the lock of a file", owner - 1);
        Some(writer)
    }
}

impl Drop for SlotWriter {
    fn drop(&mut self) {
        // Only the own entry, another thread may have taken the gate over.
        let _ = self.0.owner.compare_exchange(self.1, 0, Ordering::Release, Ordering::Relaxed);
    }
}

static SLOT_WRITERS: [SlotGate; MAX_OPEN_FILES] =
    [const { SlotGate::new() }; MAX_OPEN_FILES];

fn slot_writer(slot_id: FileDescriptor) -> Result<SlotWriter, FsError> {
    Ok(SLOT_WRITERS.get(slot_id as usize).ok_or(FsError::BadFd)?.lock())
}

/// Opening a file looks it up first and enters it in the table afterwards.
/// Whoever takes the name away in between would miss this opener, and the
/// opener would read clusters that belong to another file by then. Both sides
/// hold the gate of the name. A holder never opens a second file.
static NAME_GATES: [SlotGate; 64] = [const { SlotGate::new() }; 64];

fn name_gate(path: &str) -> SlotWriter {
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ byte.to_ascii_lowercase() as u64).wrapping_mul(0x100_0000_01b3)
    });
    NAME_GATES[(hash >> 32) as usize % NAME_GATES.len()].lock()
}

const EXFAT_APPEND_BUFFER_MAX: usize = 256 * 1024;

/// Bytes a buffer starting at `offset` takes, so that it ends on a boundary.
/// A flush in the middle of a cluster writes that cluster twice.
pub(crate) const fn append_limit(offset: u64) -> usize {
    EXFAT_APPEND_BUFFER_MAX - (offset % (64 * 1024)) as usize
}
// Read-ahead window/cap tuning. `pub(crate)` so the kunit `vfs_readahead`
// suite asserts the *policy* (min window, doubling, per-tier caps) against these
// named constants rather than hard-coded magic numbers that rot on each retune.
pub(crate) const EXFAT_READAHEAD_MIN_BYTES: u32 = 128 * 1024;
pub(crate) const EXFAT_READAHEAD_LOW_MAX_BYTES: u32 = 256 * 1024;
pub(crate) const EXFAT_READAHEAD_MED_MAX_BYTES: u32 = 1024 * 1024;
pub(crate) const EXFAT_READAHEAD_HIGH_MAX_BYTES: u32 = 2 * 1024 * 1024;
pub(crate) const EXFAT_READAHEAD_LARGE_MAX_BYTES: u32 = 4 * 1024 * 1024;
const EXFAT_READAHEAD_MIN_FREE_BYTES: usize = 16 * 1024 * 1024;
const EXFAT_READAHEAD_MIN_TOTAL_BYTES: usize = 64 * 1024 * 1024;

/// Counter for write operations — triggers periodic metadata flush.
/// After every FLUSH_INTERVAL writes, dirty metadata is flushed to disk.
/// This prevents data loss without slowing down every individual write.
static WRITE_COUNTER: AtomicU32 = AtomicU32::new(0);
const FLUSH_INTERVAL: u32 = 512;

/// Default partition start sector (used when no MBR/GPT partition table is found).
/// Must match mkimage.py --fs-start for backward compatibility.
const DEFAULT_PARTITION_LBA: u32 = 8192;

/// The actual partition LBA used for the root filesystem (set at boot from
/// partition table or fallback to DEFAULT_PARTITION_LBA).
static ROOT_PARTITION_LBA: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(8192);
/// blockdev ID of the root partition, or u32::MAX if not resolved yet.
/// Reported by `list_mounts()` so userspace (df, mount) can display the
/// correct /dev/sdX name for "/" — the boot-time mount() call passes the
/// placeholder device_id=0 which would otherwise alias to the first
/// registered blockdev (often the tempdisk).
static ROOT_BLOCKDEV_ID: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(u32::MAX);

/// blockdev ID of the dedicated `/boot` partition (Partition 1 in a
/// dual-partition layout), or `u32::MAX` if the image uses the classic
/// single-partition layout.  Set by the boot-side partition scanner —
/// see `kernel/src/boot/x86/storage.rs::detect_and_register_root_partition`.
static BOOT_BLOCKDEV_ID: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(u32::MAX);

fn queue_disk_flush(disks: &mut Vec<u8>, disk_id: u8) {
    if !disks.contains(&disk_id) {
        disks.push(disk_id);
    }
}

fn flush_blockcache_for_disks(disks: &[u8]) {
    for &disk_id in disks {
        crate::fs::blockcache::writeback_flush(disk_id);
    }
}

fn flush_hardware_for_disks(disks: &[u8]) {
    if disks.is_empty() {
        crate::drivers::storage::flush();
        return;
    }
    for &disk_id in disks {
        crate::drivers::storage::flush_disk(disk_id);
    }
}

struct DetachedExFatCommit {
    driver: Arc<ExFatFsDriver>,
    path: String,
    filename: String,
    parent_cluster: u32,
    inode: u32,
    size: u64,
    entry_dirty: bool,
    durable: bool,
}

fn snapshot_open_exfat_commit(
    state: &VfsState,
    slot_id: usize,
    durable: bool,
) -> Result<Option<DetachedExFatCommit>, FsError> {
    let file = state
        .open_files
        .get(slot_id)
        .and_then(|e| e.as_ref())
        .ok_or(FsError::BadFd)?;
    // The entry is gone, or belongs to a new file with the same name.
    if file.path_retired { return Ok(None); }

    let driver = match file.fs_id {
        3 => state.exfat_fs.as_ref().map(Arc::clone),
        6 => state.mounted_exfat_handle_for_path(&file.path),
        _ => return Ok(None),
    }
    .ok_or(FsError::IoError)?;

    let filename = file.path.rsplit('/').next().unwrap_or("");
    if filename.is_empty() {
        return Ok(None);
    }

    Ok(Some(DetachedExFatCommit {
        driver,
        path: file.path.clone(),
        filename: String::from(filename),
        parent_cluster: file.parent_cluster,
        inode: file.inode,
        size: file.size,
        entry_dirty: file.entry_dirty,
        durable,
    }))
}

fn finish_detached_exfat_commit(commit: &DetachedExFatCommit) -> Result<u8, FsError> {
    // INSTRUMENTATION (verbose only): record exactly what size is committed to
    // the directory entry for each file, and when a commit is SKIPPED because
    // entry_dirty is false. Compare against the read-side `open-resolve ... size=`
    // log to localize 0-byte files to the write side (commits 0 / skips) vs the
    // read side (commits N, reads back 0).
    crate::serial_verbose_println!(
        "[exfat-commit] path={} size={} entry_dirty={} durable={}",
        commit.path,
        commit.size,
        commit.entry_dirty,
        commit.durable
    );
    let mut exfat = commit.driver.lock_inner();
    if commit.entry_dirty {
        let primary = exfat.update_entry(
            commit.parent_cluster,
            &commit.filename,
            commit.size,
            commit.inode,
        );
        if let Err(primary_err) = primary {
            let (parent_path, filename) = split_parent_name(&commit.path)?;
            let parent = match resolve_exfat_path(&exfat, parent_path, true).map_err(FsError::as_parent) {
                Ok(parent) => parent,
                Err(FsError::NotFound) => return Ok(exfat.device_id as u8),
                Err(err) => return Err(err),
            };
            let (parent_cluster, _) = crate::fs::exfat::decode_inode(parent.inode);
            match exfat.update_entry(parent_cluster, filename, commit.size, commit.inode) {
                Ok(()) => {
                    crate::serial_verbose_println!(
                        "[vfs] exfat commit retry path={} old_parent={} new_parent={} err={:?}",
                        commit.path,
                        commit.parent_cluster,
                        parent_cluster,
                        primary_err
                    );
                }
                Err(FsError::NotFound) => return Ok(exfat.device_id as u8),
                Err(err) => return Err(err),
            }
        }
    }
    if commit.durable && exfat.metadata_dirty {
        exfat.flush_metadata()?;
    }
    Ok(exfat.device_id as u8)
}

/// An fsync or O_SYNC write is a durability boundary for disk images. Only
/// mark the directory entry clean after both the data and the device cache
/// have reached the disk. In particular, keep the metadata retryable on EIO.
fn sync_exfat_commit(slot_id: FileDescriptor) -> Result<(), FsError> {
    let Some((commit, disk)) = extent::commit(slot_id as usize, true)? else { return Ok(()) };
    if !crate::fs::blockcache::writeback_flush_checked(disk).1 {
        return Err(FsError::IoError);
    }
    #[cfg(target_arch = "x86_64")]
    if !crate::drivers::storage::flush_disk_checked(disk) {
        return Err(FsError::IoError);
    }
    #[cfg(target_arch = "aarch64")]
    crate::drivers::storage::flush();
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    mark_detached_exfat_commit_clean(state, slot_id as usize, &commit);
    Ok(())
}

fn mark_detached_exfat_commit_clean(
    state: &mut VfsState,
    slot_id: usize,
    commit: &DetachedExFatCommit,
) {
    if !commit.entry_dirty {
        return;
    }
    if let Some(Some(file)) = state.open_files.get_mut(slot_id) {
        let filename = file.path.rsplit('/').next().unwrap_or("");
        if filename == commit.filename
            && file.parent_cluster == commit.parent_cluster
            && file.inode == commit.inode
            && file.size == commit.size
        {
            file.entry_dirty = false;
            if file.append_buffer.is_empty() {
                state.pending_exfat.remove(slot_id as usize);
            }
        }
    }
}

/// Commit a dirty exFAT directory entry, re-resolving the parent directory
/// from the file's current path if the cached `parent_cluster` is stale (for
/// example when the fd was renamed across directories after it was opened).
/// Mirrors the fallback in `finish_detached_exfat_commit` so the synchronous
/// (O_SYNC) commit path is equally robust and never silently drops a
/// size/cluster update (which would leave the file truncated on disk).
fn update_exfat_entry_resolving(
    exfat: &mut crate::fs::exfat::ExFatFs,
    file_path: &str,
    parent_cluster: u32,
    filename: &str,
    size: u64,
    inode: u32,
) -> Result<(), FsError> {
    match exfat.update_entry(parent_cluster, filename, size, inode) {
        Ok(()) => Ok(()),
        Err(FsError::NotFound) => {
            let (parent_path, fname) = split_parent_name(file_path)?;
            let parent = match resolve_exfat_path(exfat, parent_path, true).map_err(FsError::as_parent) {
                Ok(parent) => parent,
                Err(FsError::NotFound) => return Ok(()),
                Err(err) => return Err(err),
            };
            let (resolved_parent, _) = crate::fs::exfat::decode_inode(parent.inode);
            match exfat.update_entry(resolved_parent, fname, size, inode) {
                Ok(()) | Err(FsError::NotFound) => Ok(()),
                Err(err) => Err(err),
            }
        }
        Err(err) => Err(err),
    }
}

fn commit_open_exfat_entry(
    state: &mut VfsState,
    slot_id: usize,
    durable: bool,
) -> Result<Option<u8>, FsError> {
    let (fs_id, file_path, parent_cluster, inode, size, entry_dirty) = {
        let file = state
            .open_files
            .get(slot_id)
            .and_then(|e| e.as_ref())
            .ok_or(FsError::BadFd)?;
        (
            file.fs_id,
            file.path.clone(),
            file.parent_cluster,
            file.inode,
            file.size,
            file.entry_dirty,
        )
    };

    let is_exfat = fs_id == 3 || fs_id == 6;
    if !is_exfat {
        return Ok(None);
    }

    let filename = file_path.rsplit('/').next().unwrap_or("");
    if filename.is_empty() {
        return Ok(None);
    }

    let disk_id = if fs_id == 3 {
        let driver = state.exfat_fs.as_ref().ok_or(FsError::IoError)?;
        let mut exfat = driver.lock_inner();
        if entry_dirty {
            update_exfat_entry_resolving(
                &mut exfat,
                &file_path,
                parent_cluster,
                filename,
                size,
                inode,
            )?;
        }
        if durable && exfat.metadata_dirty {
            exfat.flush_metadata()?;
        }
        exfat.device_id as u8
    } else {
        let exfat = state
            .mounted_exfat
            .iter_mut()
            .find(|(p, _)| on_volume(&file_path, p.as_str()))
            .map(|(_, fs)| fs)
            .ok_or(FsError::IoError)?;
        let mut exfat = exfat.lock_inner();
        if entry_dirty {
            update_exfat_entry_resolving(
                &mut exfat,
                &file_path,
                parent_cluster,
                filename,
                size,
                inode,
            )?;
        }
        if durable && exfat.metadata_dirty {
            exfat.flush_metadata()?;
        }
        exfat.device_id as u8
    };

    if entry_dirty {
        if let Some(Some(file)) = state.open_files.get_mut(slot_id) {
            file.entry_dirty = false;
            if file.append_buffer.is_empty() {
                state.pending_exfat.remove(slot_id as usize);
            }
        }
    }

    Ok(Some(disk_id))
}

// Keep a conservative bitmap under the VFS lock. A buffered append must
// be indexed even before a cluster is allocated. Recheck the live slot
// (including its current name) so rename and forced unmount are safe.
struct PendingExfat {
    // At most 64 words. Readers only visit words with live candidates.
    occupied: u64,
    words: [u64; MAX_OPEN_FILES.div_ceil(64)],
}

const _: () = assert!(MAX_OPEN_FILES <= 64 * 64);

impl Default for PendingExfat {
    fn default() -> Self {
        Self { occupied: 0, words: [0; MAX_OPEN_FILES.div_ceil(64)] }
    }
}

impl PendingExfat {
    fn mark(&mut self, slot: usize) {
        let word = slot / 64;
        self.words[word] |= 1u64 << (slot % 64);
        self.occupied |= 1u64 << word;
    }

    fn remove(&mut self, slot: usize) {
        let word = slot / 64;
        self.words[word] &= !(1u64 << (slot % 64));
        if self.words[word] == 0 {
            self.occupied &= !(1u64 << word);
        }
    }

    fn candidates(&self) -> impl Iterator<Item = usize> + '_ {
        let mut occupied = self.occupied;
        let mut bits = 0u64;
        let mut base = 0;
        core::iter::from_fn(move || {
            if bits == 0 {
                if occupied == 0 {
                    return None;
                }
                let word = occupied.trailing_zeros() as usize;
                occupied &= occupied - 1;
                base = word * 64;
                bits = self.words[word];
            }
            let slot = base + bits.trailing_zeros() as usize;
            bits &= bits - 1;
            Some(slot)
        })
    }
}

impl VfsState {
    fn pending_for<'a>(&'a self, path: &'a str) -> impl Iterator<Item = usize> + 'a {
        self.pending_exfat.candidates().filter(move |&idx| {
            self.open_files[idx].as_ref().is_some_and(|file| {
                matches!(file.fs_id, 3 | 6)
                    && (file.entry_dirty || !file.append_buffer.is_empty())
                    && file.path == path
            })
        })
    }
}

fn sync_open_exfat_path(path: &str, durable: bool) -> Result<(), FsError> {
    let slots: Vec<usize> = {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        state.pending_for(path).collect()
    };

    if slots.is_empty() {
        return Ok(());
    }

    let mut disks_to_flush = Vec::new();
    for slot in slots {
        let _writer = slot_writer(slot as FileDescriptor)?;
        // A close/rename can finish between collecting the list and
        // acquiring the slot. Never commit an unrelated replacement.
        {
            let vfs = vfs_lock();
            let state = vfs.as_ref().ok_or(FsError::IoError)?;
            let Some(Some(file)) = state.open_files.get(slot) else { continue };
            if file.path != path || !matches!(file.fs_id, 3 | 6) {
                continue;
            }
        }
        flush_exfat_append_locked(slot as FileDescriptor, &_writer)?;
        if let Some((commit, disk_id)) = extent::commit(slot, durable)? {
            queue_disk_flush(&mut disks_to_flush, disk_id);
            let mut vfs = vfs_lock();
            if let Some(state) = vfs.as_mut() {
                mark_detached_exfat_commit_clean(state, slot, &commit);
            }
        }
    }

    flush_blockcache_for_disks(&disks_to_flush);
    if durable {
        flush_hardware_for_disks(&disks_to_flush);
    }
    Ok(())
}

fn retarget_open_exfat_paths_after_rename(old_path: &str, new_path: &str) {
    #[cfg(target_arch = "x86_64")]
    file_pages::renamed(old_path, new_path);
    let mut vfs = vfs_lock();
    let Some(state) = vfs.as_mut() else {
        return;
    };

    for entry in &mut state.open_files {
        let Some(file) = entry.as_mut() else {
            continue;
        };
        links::name_moved(file, old_path, new_path);
        if !matches!(file.fs_id, 3 | 6) || file.path_retired {
            continue;
        }
        if old_path != new_path && file.path == new_path {
            file.path_retired = true;
            continue;
        }
        if file.path == old_path {
            file.path = String::from(new_path);
            file.readahead.reset(file.position);
            continue;
        }
        if file.path.len() > old_path.len()
            && file.path.starts_with(old_path)
            && file.path.as_bytes()[old_path.len()] == b'/'
        {
            let suffix = String::from(&file.path[old_path.len()..]);
            let mut updated = String::from(new_path);
            updated.push_str(&suffix);
            file.path = updated;
            file.readahead.reset(file.position);
        }
    }
}

fn open_path_matches_after_exfat_rename(file: &OpenFile, path: &str, inode: u32) -> bool {
    file.path == path || file.link.as_ref().is_some_and(|link| link.path == path)
        || ((file.fs_id == 3 || file.fs_id == 6) && inode != 0
            && crate::fs::exfat::decode_inode(file.inode).0 == crate::fs::exfat::decode_inode(inode).0)
}

/// Set the root partition LBA (called from main.rs after partition scanning).
pub fn set_root_partition_lba(lba: u32) {
    ROOT_PARTITION_LBA.store(lba, core::sync::atomic::Ordering::Relaxed);
    crate::serial_verbose_println!("[VFS] root partition LBA set to {}", lba);
}

/// Get the current root partition LBA.
pub fn root_partition_lba() -> u32 {
    ROOT_PARTITION_LBA.load(core::sync::atomic::Ordering::Relaxed)
}

/// Record the blockdev ID that backs the root mount.
pub fn set_root_blockdev_id(id: u8) {
    ROOT_BLOCKDEV_ID.store(id as u32, core::sync::atomic::Ordering::Relaxed);
}

/// blockdev ID of the root partition, or `None` if not recorded.
pub fn root_blockdev_id() -> Option<u8> {
    let v = ROOT_BLOCKDEV_ID.load(core::sync::atomic::Ordering::Relaxed);
    if v == u32::MAX {
        None
    } else {
        Some(v as u8)
    }
}

/// Record the blockdev ID that backs the dedicated `/boot` partition
/// (Partition 1 in a dual-partition layout).  When unset (default), the
/// image is assumed to use a single-partition layout and no `/boot`
/// mount is created.
pub fn set_boot_blockdev_id(id: u8) {
    BOOT_BLOCKDEV_ID.store(id as u32, core::sync::atomic::Ordering::Relaxed);
}

/// blockdev ID of the `/boot` partition, or `None` if the image has no
/// dedicated boot partition.
pub fn boot_blockdev_id() -> Option<u8> {
    let v = BOOT_BLOCKDEV_ID.load(core::sync::atomic::Ordering::Relaxed);
    if v == u32::MAX {
        None
    } else {
        Some(v as u8)
    }
}

/// Mount the `/boot` partition if one was discovered during partition
/// scanning.  Must be called after the root `/` mount is in place,
/// because the VFS-state must already be initialized.
///
/// Dispatch for `/boot/*` paths goes through
/// [`path::find_submount`] — the same mechanism that routes `/mnt/*`
/// and `/System` mounts to their respective FS drivers.
pub fn mount_boot_if_present() {
    let dev_id = match boot_blockdev_id() {
        Some(id) => id,
        None => return,
    };
    // fs_type_id=0 triggers the exFAT/FAT auto-detect path inside
    // mount_fs, which covers both FAT32 and exFAT boot partitions.
    let dev_str = alloc::format!("{}", dev_id as u32);
    match mount_fs("/boot", &dev_str, 0) {
        Ok(()) => crate::serial_println!("  Mounted /boot (device {})", dev_id),
        Err(e) => crate::serial_println!(
            "  Warning: /boot mount failed on device {}: {:?}",
            dev_id,
            e
        ),
    }
}

/// Invalidate all directory cache entries after path topology changes.
pub fn dir_cache_invalidate() {
    cache::dir_cache_invalidate();
}

static VFS: Mutex<Option<VfsState>> = Mutex::new(None);
static VFS_LOCK_OWNER_TID: AtomicU32 = AtomicU32::new(0);
static VFS_LOCK_OWNER_LINE: AtomicU32 = AtomicU32::new(0);
static VFS_LOCK_WAIT_LOGS: AtomicU32 = AtomicU32::new(0);
static VFS_LOCK_HOLD_LOGS: AtomicU32 = AtomicU32::new(0);
const VFS_LOCK_WAIT_WARN_MS: u32 = 50;
const VFS_LOCK_HOLD_WARN_MS: u32 = 50;
const VFS_LOCK_LOG_LIMIT: u32 = 128;

struct VfsLockGuard {
    guard: Option<MutexGuard<'static, Option<VfsState>>>,
    waited_ms: u32,
    owner_at_start: u32,
    owner_line_at_start: u32,
    acquired_tick: u32,
    owner_tid: u32,
    caller_line: u32,
}

impl Deref for VfsLockGuard {
    type Target = Option<VfsState>;

    fn deref(&self) -> &Self::Target {
        self.guard.as_ref().expect("VFS lock guard present")
    }
}

impl DerefMut for VfsLockGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.as_mut().expect("VFS lock guard present")
    }
}

impl Drop for VfsLockGuard {
    fn drop(&mut self) {
        let held_ms = vfs_ticks_to_ms(
            crate::arch::hal::timer_current_ticks().wrapping_sub(self.acquired_tick),
        );
        // Clear ownership while we still own the mutex. A new owner may
        // enter from the same call site immediately after we release it.
        VFS_LOCK_OWNER_LINE.store(0, Ordering::Relaxed);
        VFS_LOCK_OWNER_TID.store(0, Ordering::Relaxed);
        drop(self.guard.take());

        // Serial consoles can stall. Never charge that time to the next
        // VFS caller or block unrelated metadata lookups behind logging.
        if self.waited_ms >= VFS_LOCK_WAIT_WARN_MS
            && VFS_LOCK_WAIT_LOGS.fetch_add(1, Ordering::Relaxed) < VFS_LOCK_LOG_LIMIT
        {
            crate::serial_println!(
                "[vfs] VFS lock wait {} ms tid={} line={} owner_at_start={} owner_line={}",
                self.waited_ms,
                self.owner_tid,
                self.caller_line,
                self.owner_at_start,
                self.owner_line_at_start
            );
        }
        if held_ms >= VFS_LOCK_HOLD_WARN_MS
            && VFS_LOCK_HOLD_LOGS.fetch_add(1, Ordering::Relaxed) < VFS_LOCK_LOG_LIMIT
        {
            crate::serial_println!(
                "[vfs] VFS lock held {} ms tid={} line={}",
                held_ms,
                self.owner_tid,
                self.caller_line
            );
        }
    }
}

fn vfs_ticks_to_ms(ticks: u32) -> u32 {
    if ticks == 0 { return 0; }
    let hz = crate::arch::hal::timer_frequency_hz() as u32;
    if hz == 0 {
        ticks
    } else {
        ((ticks as u64 * 1000) / hz as u64) as u32
    }
}

#[track_caller]
fn vfs_lock() -> VfsLockGuard {
    let caller_line = Location::caller().line();
    let start = crate::arch::hal::timer_current_ticks();
    let owner_at_start = VFS_LOCK_OWNER_TID.load(Ordering::Relaxed);
    let owner_line_at_start = VFS_LOCK_OWNER_LINE.load(Ordering::Relaxed);
    let guard = VFS.lock();
    let acquired = crate::arch::hal::timer_current_ticks();
    let waited_ms = vfs_ticks_to_ms(acquired.wrapping_sub(start));
    let tid = crate::task::scheduler::current_tid();
    VFS_LOCK_OWNER_TID.store(tid, Ordering::Relaxed);
    VFS_LOCK_OWNER_LINE.store(caller_line, Ordering::Relaxed);
    VfsLockGuard {
        waited_ms,
        owner_at_start,
        owner_line_at_start,
        guard: Some(guard),
        acquired_tick: acquired,
        owner_tid: tid,
        caller_line,
    }
}

struct VfsState {
    open_files: Vec<Option<OpenFile>>,
    pending_exfat: PendingExfat,
    mount_points: Vec<MountPoint>,
    iso9660_fs: Option<Iso9660Fs>,
    devfs: Option<DevFs>,
    /// SMB network filesystem instances (mount_path, instance).
    /// Vec because multiple different SMB shares can be mounted simultaneously.
    smbfs: Vec<(String, SmbFs)>,
    /// Mounted exFAT instances (mount_path, instance) for additional partitions.
    /// Separate from `exfat_fs` which is the root filesystem.
    mounted_exfat: Vec<(String, Arc<ExFatFsDriver>)>,
    /// OverlayFS: writable RAM layer over ISO 9660 (active when booting from CD).
    overlay_fs: Option<OverlayFs>,
    /// CoreFS-Root-Treiber. Aktiv nur wenn die Root-Partition CoreFS ist.
    /// Für zusätzliche CoreFS-Sub-Mounts siehe `mounted_corefs`.
    corefs_driver: Option<Arc<crate::fs::corefs::CoreFsDriver>>,
    /// Zusätzliche CoreFS-Sub-Mounts (mount_path, driver). Analog zu
    /// `mounted_exfat` — jede Partition bekommt ihren eigenen Treiber, so
    /// dass `statfs` und File-I/O pro Mountpunkt korrekt dispatchen.
    mounted_corefs: Vec<(String, Arc<crate::fs::corefs::CoreFsDriver>)>,
    // -----------------------------------------------------------------
    // Per-FS typed root drivers (Phase 6).
    //
    // The root mount may be served by exactly one of these.  Per-FS
    // typed fields preserve Rust's field-level borrow splitting that
    // the legacy dispatch code relies on (`if let Some(ref mut x) =
    // state.exfat_fs { ... state.alloc_slot() ... }`), and let the
    // legacy code paths reach driver-specific APIs (cluster
    // bookkeeping, MFT records) without runtime downcast.  The
    // generic [`VfsState::root_fs`] accessor returns whichever is
    // active as a `&dyn Filesystem` for plain trait dispatch.
    /// exFAT root driver (active when root partition holds exFAT).
    exfat_fs: Option<Arc<ExFatFsDriver>>,
    /// FAT12/16/32 root driver.
    fat_fs: Option<FatFsDriver>,
    fat_drives: Vec<(String, fat_drive::Drive)>,
    esp: Option<esp::Volume>,
    update_esp: Option<esp::Volume>,
    /// NTFS root driver (read-only).
    ntfs_fs: Option<NtfsFsDriver>,
    /// Catch-all slot for future plug-in filesystems whose driver
    /// does not need typed access (ext4, btrfs, …).  All access goes
    /// through the [`Filesystem`] trait.
    root_other: Option<alloc::boxed::Box<dyn Filesystem + Send + Sync>>,
    /// FsType of the active root filesystem.
    root_fs_type: Option<FsType>,
    /// Free slot stack for O(1) open file slot allocation.
    /// Contains indices of free (None) entries in open_files.
    free_slots: Vec<u32>,
}

enum DetachedReadBackend {
    Fat(fat_drive::Drive),
    Esp(esp::Volume),
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

/// Keep short names in the read snapshot so every cached page does not
/// allocate while holding VFS. Long names are preserved in full.
enum ReadPath {
    Inline { bytes: [u8; 64], len: u8 },
    Long(String),
}

impl ReadPath {
    fn snapshot(path: &str) -> Self {
        let mut bytes = [0; 64];
        if path.len() > bytes.len() {
            return Self::Long(String::from(path));
        }
        bytes[..path.len()].copy_from_slice(path.as_bytes());
        Self::Inline { bytes, len: path.len() as u8 }
    }
}

impl Deref for ReadPath {
    type Target = str;

    fn deref(&self) -> &str {
        match self {
            Self::Inline { bytes, len } => {
                // SAFETY: snapshot copies a complete &str and never truncates it.
                unsafe { core::str::from_utf8_unchecked(&bytes[..*len as usize]) }
            }
            Self::Long(path) => path,
        }
    }
}

struct DetachedRead {
    backend: DetachedReadBackend,
    exfat_plan: Option<crate::fs::exfat::ExFatReadPlan>,
    exfat_prefetch: Option<ExFatPrefetch>,
    inode: u32,
    position: u64,
    size: u64,
    reserved: usize,
    path: ReadPath,
    exfat_read_hint: Option<ExFatReadHint>,
}

#[derive(Copy, Clone)]
struct ExFatReadHint {
    offset: u64,
    cluster: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExFatPrefetch {
    pub offset: u64,
    pub len: usize,
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct ExFatReadAheadDecision {
    pub state: ReadAheadState,
    pub prefetch: Option<ExFatPrefetch>,
    pub plan_len: usize,
}

enum DetachedReadPrep {
    Unsupported,
    Eof,
    /// The open file changed in the middle of it.
    Changed,
    Ready(DetachedRead),
}

pub(crate) fn exfat_readahead_cap_for_memory_frames(
    free_frames: usize,
    total_frames: usize,
) -> u32 {
    let free_bytes = free_frames.saturating_mul(crate::memory::FRAME_SIZE);
    let total_bytes = total_frames.saturating_mul(crate::memory::FRAME_SIZE);
    if free_bytes < EXFAT_READAHEAD_MIN_FREE_BYTES || total_bytes < EXFAT_READAHEAD_MIN_TOTAL_BYTES
    {
        return 0;
    }

    let tier_cap = if free_bytes < 64 * 1024 * 1024 || total_bytes < 128 * 1024 * 1024 {
        EXFAT_READAHEAD_LOW_MAX_BYTES
    } else if free_bytes < 256 * 1024 * 1024 {
        EXFAT_READAHEAD_MED_MAX_BYTES
    } else if free_bytes < 1024 * 1024 * 1024 {
        EXFAT_READAHEAD_HIGH_MAX_BYTES
    } else {
        EXFAT_READAHEAD_LARGE_MAX_BYTES
    };

    // A single open file may use at most 1/64 of currently free RAM for its
    // speculative window. The hard tier cap keeps the fixed block cache from
    // being flooded by one stream on very large machines.
    let pressure_cap = (free_bytes / 64).min(u32::MAX as usize) as u32;
    let cap = tier_cap.min(pressure_cap);
    if cap < EXFAT_READAHEAD_MIN_BYTES {
        0
    } else {
        cap
    }
}

fn exfat_readahead_memory_cap() -> u32 {
    exfat_readahead_cap_for_memory_frames(
        crate::memory::physical::free_frame_count(),
        crate::memory::physical::total_frames(),
    )
}

pub(crate) fn exfat_readahead_decision(
    current: ReadAheadState,
    position: u64,
    size: u64,
    read_len: usize,
    memory_cap: u32,
) -> ExFatReadAheadDecision {
    let mut state = current;
    if read_len == 0 || position >= size {
        state.reset(position);
        return ExFatReadAheadDecision {
            state,
            prefetch: None,
            plan_len: read_len,
        };
    }

    let remaining = (size - position).min(usize::MAX as u64) as usize;
    let read_len = read_len.min(remaining);
    let read_end = position.saturating_add(read_len as u64).min(size);
    if memory_cap < EXFAT_READAHEAD_MIN_BYTES {
        state.next_offset = read_end;
        state.window_bytes = 0;
        state.prefetched_until = read_end;
        return ExFatReadAheadDecision {
            state,
            prefetch: None,
            plan_len: read_len,
        };
    }

    // A seek followed by a small read is not yet a sequential stream.
    // Wait for a second adjacent read before scheduling speculative I/O.
    if position != current.next_offset || read_len as u64 >= memory_cap as u64 {
        state.reset(read_end);
        return ExFatReadAheadDecision {
            state,
            prefetch: None,
            plan_len: read_len,
        };
    }

    let next_window = current.window_bytes.saturating_mul(2)
        .clamp(EXFAT_READAHEAD_MIN_BYTES, memory_cap);
    let previous_prefetch_end = current.prefetched_until.max(read_end);
    // Refill in large steps. Moving the window along with every read would
    // turn each of them into a disk command of its own.
    if previous_prefetch_end - read_end >= next_window as u64 / 2 {
        state.next_offset = read_end;
        return ExFatReadAheadDecision { state, prefetch: None, plan_len: read_len };
    }
    let target_end = read_end.saturating_add(next_window as u64).min(size);
    let prefetch_start = previous_prefetch_end.min(target_end);
    let prefetch = if target_end > prefetch_start {
        Some(ExFatPrefetch {
            offset: prefetch_start,
            len: (target_end - prefetch_start) as usize,
        })
    } else {
        None
    };

    state.next_offset = read_end;
    state.window_bytes = next_window;
    state.prefetched_until = previous_prefetch_end.max(target_end);

    ExFatReadAheadDecision {
        state,
        prefetch,
        plan_len: if prefetch.is_some() {
            (state.prefetched_until - position) as usize
        } else {
            read_len
        },
    }
}

enum DetachedWriteBackend {
    Esp(esp::Volume),
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

struct DetachedWrite {
    positioned: bool,
    backend: DetachedWriteBackend,
    fs_id: u32,
    inode: u32,
    old_inode: u32,
    old_size: u64,
    position: u64,
    reserved: usize,
    path: String,
    parent_cluster: u32,
    seek_hint: Option<(u64, u32)>,
    sync_write: bool,
}

struct DetachedExFatWriteResult {
    new_cluster: u32,
    new_size: u64,
    hint_offset: u64,
    hint_cluster: u32,
}

struct PendingExFatAppendFlush {
    backend: DetachedWriteBackend,
    fs_id: u32,
    path: String,
    old_inode: u32,
    old_size: u64,
    offset: u64,
    seek_hint: Option<(u64, u32)>,
    data: Vec<u8>,
}

enum DetachedWriteResult {
    Esp { inode: u32 },
    CoreFs { bytes_written: usize },
    ExFat(DetachedExFatWriteResult),
}

enum DetachedWritePrep {
    Unsupported,
    Empty,
    /// The buffer of this description has to be written first.
    Peer(FileDescriptor),
    /// The file was removed, its clusters can belong to another one.
    Removed,
    Ready(DetachedWrite),
}

enum DetachedWritten {
    Bytes(usize),
    Unsupported,
    Peer(FileDescriptor),
}

enum ExFatAppendBufferWrite {
    Buffered(usize),
    NeedsFlush,
    NotApplicable,
}

enum DetachedStatBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

struct DetachedStat<'a> {
    backend: DetachedStatBackend,
    path: &'a str,
    follow_last: bool,
}

enum DetachedAttrsBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

enum DetachedAttrsOp {
    Mode(u16),
    Owner { uid: u16, gid: u16 },
}

struct DetachedAttrs {
    backend: DetachedAttrsBackend,
    path: String,
    op: DetachedAttrsOp,
}

enum DetachedReadlinkBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

struct DetachedReadlink {
    backend: DetachedReadlinkBackend,
    path: String,
}

enum DetachedDeleteBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

enum DetachedOpenBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

struct DetachedOpen {
    backend: DetachedOpenBackend,
    path: String,
    lookup_path: String,
    flags: FileFlags,
    fs_id: u32,
}

// Lookup and insertion are deliberately detached. Revalidate opens
// spanning a swap reservation before exposing an old cluster to a caller.
static SWAP_RESERVATION: AtomicU32 = AtomicU32::new(0);

struct DetachedOpenResult {
    /// Native DOS read-only, hidden, system and archive bits, independent of DAC.
    pub(crate) dos_attrs: u8,
    swap_reservation: u32,
    mode: u16,
    times: FileTimes,
    path: String,
    file_type: FileType,
    flags: FileFlags,
    size: u64,
    fs_id: u32,
    inode: u32,
    parent_cluster: u32,
}

enum DetachedReadDirBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

enum DetachedSymlinkBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

enum DetachedRenameBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

enum DetachedMkdirBackend {
    CoreFs(Arc<crate::fs::corefs::CoreFsDriver>),
    ExFat(Arc<ExFatFsDriver>),
}

struct DetachedDelete {
    backend: DetachedDeleteBackend,
    parent_path: String,
    name: String,
}

struct DetachedReadDir {
    backend: DetachedReadDirBackend,
    path: String,
    add_dev: bool,
    add_mnt: bool,
    add_boot: bool,
}

struct DetachedSymlink {
    backend: DetachedSymlinkBackend,
    path: String,
    target: String,
}

struct DetachedRename {
    backend: DetachedRenameBackend,
    old_path: String,
    new_path: String,
}

struct DetachedMkdir {
    backend: DetachedMkdirBackend,
    parent_path: String,
    name: String,
}

fn root_stat_backend(state: &VfsState) -> Option<DetachedStatBackend> {
    if state.root_fs_type == Some(FsType::CoreFs) {
        return state
            .corefs_driver
            .as_ref()
            .map(|driver| DetachedStatBackend::CoreFs(Arc::clone(driver)));
    }
    if state.root_fs_type == Some(FsType::ExFat) {
        return state
            .exfat_fs
            .as_ref()
            .map(|driver| DetachedStatBackend::ExFat(Arc::clone(driver)));
    }
    None
}

fn split_delete_parent_name(path: &str) -> Result<(String, String), FsError> {
    let rel = if path.is_empty() { "/" } else { path }.trim_end_matches('/');
    let (parent, name) = match rel.rfind('/') {
        Some(0) => ("/", &rel[1..]),
        Some(pos) => (&rel[..pos], &rel[pos + 1..]),
        None => ("/", rel),
    };
    if name.is_empty() {
        return Err(FsError::InvalidPath);
    }
    Ok((String::from(parent), String::from(name)))
}

fn prepare_detached_open(path: &str, flags: FileFlags) -> Result<Option<DetachedOpen>, FsError> {
    if is_dev_path(path) {
        return Ok(None);
    }

    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    if state.free_slots.is_empty() && state.open_files.len() >= MAX_OPEN_FILES {
        return Err(FsError::TooManyOpenFiles);
    }

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        let q = if relative_path.is_empty() {
            "/"
        } else {
            relative_path
        };
        return match mnt_fs_type {
            FsType::CoreFs => {
                let driver = state
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::NotFound)?;
                Ok(Some(DetachedOpen {
                    backend: DetachedOpenBackend::CoreFs(driver),
                    path: String::from(path),
                    lookup_path: String::from(q),
                    flags,
                    fs_id: 8,
                }))
            }
            FsType::ExFat => {
                let driver = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::IoError)?;
                Ok(Some(DetachedOpen {
                    backend: DetachedOpenBackend::ExFat(driver),
                    path: String::from(path),
                    lookup_path: String::from(q),
                    flags,
                    fs_id: 6,
                }))
            }
            _ => Ok(None),
        };
    }

    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        return Ok(None);
    }

    if state.root_fs_type == Some(FsType::CoreFs) {
        return Ok(state.corefs_driver.as_ref().map(|driver| DetachedOpen {
            backend: DetachedOpenBackend::CoreFs(Arc::clone(driver)),
            path: String::from(path),
            lookup_path: String::from(if path.is_empty() { "/" } else { path }),
            flags,
            fs_id: 8,
        }));
    }
    if state.root_fs_type == Some(FsType::ExFat) {
        return Ok(state.exfat_fs.as_ref().map(|driver| DetachedOpen {
            backend: DetachedOpenBackend::ExFat(Arc::clone(driver)),
            path: String::from(path),
            lookup_path: String::from(if path.is_empty() { "/" } else { path }),
            flags,
            fs_id: 3,
        }));
    }

    Ok(None)
}

fn execute_detached_open(
    plan: DetachedOpen, mode: Option<u16>, required: u16,
) -> Result<DetachedOpenResult, FsError> {
    match plan.backend {
        DetachedOpenBackend::CoreFs(driver) => {
            let q = if plan.lookup_path.is_empty() {
                "/"
            } else {
                plan.lookup_path.as_str()
            };
            let (inode, file_type, size, stored_mode) = match driver.lookup_with_metadata(q) {
                Ok(r) => {
                    r.check_open_access(required)?;
                    let size = if plan.flags.truncate && plan.flags.write {
                        driver.truncate_file(r.inode, 0)?;
                        0
                    } else {
                        r.size
                    };
                    (r.inode, r.file_type, size, r.mode)
                }
                Err(FsError::NotFound) if plan.flags.create => {
                    let (parent, name) = split_delete_parent_name(q)?;
                    let (parent_inode, parent_type, _) =
                        Filesystem::lookup(driver.as_ref(), &parent)?;
                    if parent_type != FileType::Directory {
                        return Err(FsError::NotADirectory);
                    }
                    let new_inode = Filesystem::create_with_mode(
                        driver.as_ref(),
                        parent_inode,
                        &name,
                        FileType::Regular,
                        mode,
                    )?;
                    (new_inode, FileType::Regular, 0, mode.unwrap_or(0xF11))
                }
                Err(e) => return Err(e),
            };

            Ok(DetachedOpenResult {
                dos_attrs: 0,
                mode: stored_mode,
                swap_reservation: SWAP_RESERVATION.load(Ordering::Acquire),
                times: FileTimes::default(),
                path: plan.path,
                file_type,
                flags: plan.flags,
                size,
                fs_id: plan.fs_id,
                inode,
                parent_cluster: 0,
            })
        }
        DetachedOpenBackend::ExFat(driver) => {
            let mut exfat = driver.lock_inner();
            let q = if plan.lookup_path.is_empty() {
                "/"
            } else {
                plan.lookup_path.as_str()
            };
            let lookup_result = if plan.flags.write || plan.flags.create || plan.flags.truncate {
                exfat.lookup_with_metadata(q)
            } else {
                resolve_exfat_path(&exfat, q, true)
            };
            let dos_attrs = lookup_result.as_ref().map_or(0x20, |entry| entry.dos_attrs);
            let (inode, file_type, size, parent_cluster, times, stored_mode) = match lookup_result {
                Ok(r) => {
                    r.check_open_access(required)?;
                    // Check the actual exFAT entry before opening for write
                    // or truncating it, without a second pathname lookup.
                    if plan.flags.write && r.dos_attrs & 1 != 0 && dos::windows_caller() {
                        return Err(FsError::PermissionDenied);
                    }
                    let ResolvedEntry { inode, file_type, size, times, mode: stored_mode, .. } = r;
                    if plan.flags.write && !plan.flags.truncate
                        && exfat.is_unwritten(crate::fs::exfat::decode_inode(inode).0)
                    {
                        return Err(FsError::PermissionDenied);
                    }
                    if plan.flags.truncate && plan.flags.write {
                        let (parent_path, filename) = split_parent_name(q)?;
                        let (pr_inode, _, _) = if plan.fs_id == 3 {
                            let pr = path::write_parent(&exfat, parent_path, filename)?;
                            (pr.inode, pr.file_type, pr.size)
                        } else {
                            exfat.lookup(parent_path)?
                        };
                        let (pc, _) = crate::fs::exfat::decode_inode(pr_inode);
                        exfat.truncate_file(pc, filename)?;
                        #[cfg(target_arch = "x86_64")]
                        file_pages::truncated(&plan.path, 0);
                        (0u32, file_type, 0u64, pc, FileTimes::default(), stored_mode)
                    } else {
                        let parent_cluster = if plan.flags.write {
                            let (parent_path, _) = split_parent_name(q)?;
                            if plan.fs_id == 3 {
                                resolve_exfat_path(&exfat, parent_path, true)
                                    .map(|pr| crate::fs::exfat::decode_inode(pr.inode).0)
                                    .unwrap_or(0)
                            } else {
                                exfat
                                    .lookup(parent_path)
                                    .map(|(i, _, _)| crate::fs::exfat::decode_inode(i).0)
                                    .unwrap_or(0)
                            }
                        } else {
                            0
                        };
                        (inode, file_type, size, parent_cluster, times, stored_mode)
                    }
                }
                Err(FsError::NotFound) if plan.flags.create => {
                    let (parent_path, filename) = split_parent_name(q)?;
                    let folder = if plan.fs_id == 3 {
                        path::write_parent(&exfat, parent_path, filename)?
                    } else {
                        exfat.lookup_with_metadata(parent_path).map_err(FsError::as_parent)?
                    };
                    let pc = exfat.folder_for_new(&folder, filename)?;
                    exfat.create_file_with_mode(pc, filename, mode)?;
                    (0u32, FileType::Regular, 0u64, pc, FileTimes::default(), mode.unwrap_or(0xFFF))
                }
                Err(e) => return Err(e),
            };

            Ok(DetachedOpenResult {
                dos_attrs,
                mode: stored_mode,
                swap_reservation: SWAP_RESERVATION.load(Ordering::Acquire),
                path: plan.path,
                file_type,
                flags: plan.flags,
                size,
                fs_id: plan.fs_id,
                inode,
                times,
                parent_cluster,
            })
        }
    }
}

fn insert_detached_open(mut result: DetachedOpenResult) -> Result<FileDescriptor, FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    if result.fs_id == 3 && result.swap_reservation != SWAP_RESERVATION.load(Ordering::Acquire) {
        let fs = state.exfat_fs.as_ref().ok_or(FsError::IoError)?.lock_inner();
        let current = resolve_exfat_path(&fs, &result.path, true)?;
        if current.inode != result.inode || current.size != result.size
            || (result.flags.write && fs.is_unwritten(crate::fs::exfat::decode_inode(result.inode).0))
        {
            return Err(FsError::PermissionDenied);
        }
    }

    // Before the slot can be missing: the file is truncated in any case.
    if result.flags.truncate && result.flags.write && matches!(result.fs_id, 3 | 6) {
        extent::resized(state, &result.path, result.inode, result.size, result.times);
    } else if matches!(result.fs_id, 3 | 6) && result.file_type == FileType::Regular {
        extent::adopt(state, &result.path, &mut result.inode, &mut result.size);
    }

    let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
    let position = if result.flags.append { result.size } else { 0 };
    let file = OpenFile {
        dos_attrs: result.dos_attrs,
        mount_pin: None,
        path_retired: false,
        link: None,
        mode: result.mode,
        times: result.times,
        fd: slot_id,
        path: result.path,
        file_type: result.file_type,
        flags: result.flags,
        position,
        size: result.size,
        fs_id: result.fs_id,
        inode: result.inode,
        parent_cluster: result.parent_cluster,
        refcount: 1,
        seek_cache_offset: 0,
        seek_cache_cluster: 0,
        entry_dirty: false,
        append_buffer_offset: 0,
        append_buffer: Vec::new(),
        advisory_lock: None,
        lock_cookie: 0,
        ofd_locks: Vec::new(),
        listing: None,
        #[cfg(target_arch = "x86_64")]
        shm: None,
        tmpfs: None,
        readahead: ReadAheadState::new(position),
    };
    state.open_files[slot_id as usize] = Some(file);
    Ok(slot_id)
}

fn prepare_detached_delete(path: &str) -> Result<Option<DetachedDelete>, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        return match mnt_fs_type {
            FsType::CoreFs => {
                let driver = state
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::NotFound)?;
                let rel = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                let (parent_path, name) = split_delete_parent_name(rel)?;
                Ok(Some(DetachedDelete {
                    backend: DetachedDeleteBackend::CoreFs(driver),
                    parent_path,
                    name,
                }))
            }
            FsType::ExFat => {
                let driver = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::IoError)?;
                let rel = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                let (parent_path, name) = split_delete_parent_name(rel)?;
                Ok(Some(DetachedDelete {
                    backend: DetachedDeleteBackend::ExFat(driver),
                    parent_path,
                    name,
                }))
            }
            _ => Ok(None),
        };
    }

    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        return Ok(None);
    }

    let (parent_path, name) = split_delete_parent_name(path)?;
    if state.root_fs_type == Some(FsType::CoreFs) {
        return Ok(state.corefs_driver.as_ref().map(|driver| DetachedDelete {
            backend: DetachedDeleteBackend::CoreFs(Arc::clone(driver)),
            parent_path,
            name,
        }));
    }
    if state.root_fs_type == Some(FsType::ExFat) {
        return Ok(state.exfat_fs.as_ref().map(|driver| DetachedDelete {
            backend: DetachedDeleteBackend::ExFat(Arc::clone(driver)),
            parent_path,
            name,
        }));
    }
    Ok(None)
}

fn execute_detached_delete(plan: DetachedDelete) -> Result<(), FsError> {
    match plan.backend {
        DetachedDeleteBackend::CoreFs(driver) => {
            let (parent_inode, parent_type, _) =
                Filesystem::lookup(driver.as_ref(), &plan.parent_path)?;
            if parent_type != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            Filesystem::delete(driver.as_ref(), parent_inode, &plan.name)
        }
        DetachedDeleteBackend::ExFat(driver) => {
            driver.delete_at(&plan.parent_path, &plan.name)
        }
    }
}

fn prepare_detached_read_dir(path: &str) -> Result<Option<DetachedReadDir>, FsError> {
    if path == "/dev" || path == "/dev/" || path == "/mnt" || path == "/mnt/" {
        return Ok(None);
    }

    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        return match mnt_fs_type {
            FsType::CoreFs => {
                let driver = state
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::NotFound)?;
                let q = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                Ok(Some(DetachedReadDir {
                    backend: DetachedReadDirBackend::CoreFs(driver),
                    path: String::from(q),
                    add_dev: false,
                    add_mnt: false,
                    add_boot: false,
                }))
            }
            FsType::ExFat => {
                let driver = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::IoError)?;
                let q = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                Ok(Some(DetachedReadDir {
                    backend: DetachedReadDirBackend::ExFat(driver),
                    path: String::from(q),
                    add_dev: false,
                    add_mnt: false,
                    add_boot: false,
                }))
            }
            _ => Ok(None),
        };
    }

    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        return Ok(None);
    }

    let add_dev = path == "/" && state.devfs.is_some();
    let add_mnt = path == "/"
        && state
            .mount_points
            .iter()
            .any(|mp| mp.path.starts_with("/mnt/"));
    let q = if path.is_empty() { "/" } else { path };
    if state.root_fs_type == Some(FsType::CoreFs) {
        return Ok(state.corefs_driver.as_ref().map(|driver| DetachedReadDir {
            backend: DetachedReadDirBackend::CoreFs(Arc::clone(driver)),
            path: String::from(q),
            add_dev,
            add_mnt,
            add_boot: path == "/" && state.esp.is_some(),
        }));
    }
    if state.root_fs_type == Some(FsType::ExFat) {
        return Ok(state.exfat_fs.as_ref().map(|driver| DetachedReadDir {
            backend: DetachedReadDirBackend::ExFat(Arc::clone(driver)),
            path: String::from(q),
            add_dev,
            add_mnt,
            add_boot: path == "/" && state.esp.is_some(),
        }));
    }
    Ok(None)
}

fn execute_detached_read_dir(plan: DetachedReadDir) -> Result<Vec<DirEntry>, FsError> {
    let (inode, file_type, mut entries) = match plan.backend {
        DetachedReadDirBackend::CoreFs(driver) => {
            let (inode, file_type, _) = Filesystem::lookup(driver.as_ref(), &plan.path)?;
            let entries = if file_type == FileType::Directory {
                Filesystem::readdir(driver.as_ref(), inode)?
            } else {
                Vec::new()
            };
            (inode, file_type, entries)
        }
        DetachedReadDirBackend::ExFat(driver) => {
            let (inode, file_type, _) = Filesystem::lookup(driver.as_ref(), &plan.path)?;
            let entries = if file_type == FileType::Directory {
                Filesystem::readdir(driver.as_ref(), inode)?
            } else {
                Vec::new()
            };
            (inode, file_type, entries)
        }
    };
    let _ = inode;
    if file_type != FileType::Directory {
        return Err(FsError::NotADirectory);
    }
    add_virtual_root_entries_snapshot(plan.add_dev, plan.add_mnt, plan.add_boot, &mut entries);
    Ok(entries)
}

fn prepare_detached_rename(
    old_path: &str,
    new_path: &str,
) -> Result<Option<DetachedRename>, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    let old_sub = find_submount(old_path, &state.mount_points)
        .map(|(mp, rel, t)| (String::from(mp), String::from(rel), t));
    let new_sub = find_submount(new_path, &state.mount_points)
        .map(|(mp, rel, t)| (String::from(mp), String::from(rel), t));

    match (old_sub, new_sub) {
        (Some((old_mp, old_rel, old_type)), Some((new_mp, new_rel, new_type))) => {
            if old_mp != new_mp || old_type != new_type {
                if matches!(old_type, FsType::CoreFs | FsType::ExFat)
                    || matches!(new_type, FsType::CoreFs | FsType::ExFat)
                {
                    return Err(FsError::PermissionDenied);
                }
                return Ok(None);
            }
            let old_q = if old_rel.is_empty() {
                "/"
            } else {
                old_rel.as_str()
            };
            let new_q = if new_rel.is_empty() {
                "/"
            } else {
                new_rel.as_str()
            };
            match old_type {
                FsType::CoreFs => {
                    let driver = state
                        .mounted_corefs
                        .iter()
                        .find(|(p, _)| p == &old_mp)
                        .map(|(_, d)| Arc::clone(d))
                        .ok_or(FsError::NotFound)?;
                    Ok(Some(DetachedRename {
                        backend: DetachedRenameBackend::CoreFs(driver),
                        old_path: String::from(old_q),
                        new_path: String::from(new_q),
                    }))
                }
                FsType::ExFat => {
                    let driver = state
                        .mounted_exfat
                        .iter()
                        .find(|(p, _)| p == &old_mp)
                        .map(|(_, d)| Arc::clone(d))
                        .ok_or(FsError::IoError)?;
                    Ok(Some(DetachedRename {
                        backend: DetachedRenameBackend::ExFat(driver),
                        old_path: String::from(old_q),
                        new_path: String::from(new_q),
                    }))
                }
                _ => Ok(None),
            }
        }
        (Some((_, _, t)), None) | (None, Some((_, _, t)))
            if matches!(t, FsType::CoreFs | FsType::ExFat) =>
        {
            Err(FsError::PermissionDenied)
        }
        (Some(_), None) | (None, Some(_)) => Ok(None),
        (None, None) => {
            if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
                return Ok(None);
            }
            if state.root_fs_type == Some(FsType::CoreFs) {
                return Ok(state.corefs_driver.as_ref().map(|driver| DetachedRename {
                    backend: DetachedRenameBackend::CoreFs(Arc::clone(driver)),
                    old_path: String::from(old_path),
                    new_path: String::from(new_path),
                }));
            }
            if state.root_fs_type == Some(FsType::ExFat) {
                return Ok(state.exfat_fs.as_ref().map(|driver| DetachedRename {
                    backend: DetachedRenameBackend::ExFat(Arc::clone(driver)),
                    old_path: String::from(old_path),
                    new_path: String::from(new_path),
                }));
            }
            Ok(None)
        }
    }
}

fn execute_detached_rename(plan: DetachedRename) -> Result<(), FsError> {
    match plan.backend {
        DetachedRenameBackend::CoreFs(driver) => {
            Filesystem::rename(driver.as_ref(), &plan.old_path, &plan.new_path)
        }
        DetachedRenameBackend::ExFat(driver) => {
            Filesystem::rename(driver.as_ref(), &plan.old_path, &plan.new_path)
        }
    }
}

fn prepare_detached_mkdir(path: &str) -> Result<Option<DetachedMkdir>, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        return match mnt_fs_type {
            FsType::CoreFs => {
                let driver = state
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::NotFound)?;
                let rel = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                let (parent_path, name) = split_delete_parent_name(rel)?;
                Ok(Some(DetachedMkdir {
                    backend: DetachedMkdirBackend::CoreFs(driver),
                    parent_path,
                    name,
                }))
            }
            FsType::ExFat => {
                let driver = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, d)| Arc::clone(d))
                    .ok_or(FsError::IoError)?;
                let rel = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                let (parent_path, name) = split_delete_parent_name(rel)?;
                Ok(Some(DetachedMkdir {
                    backend: DetachedMkdirBackend::ExFat(driver),
                    parent_path,
                    name,
                }))
            }
            _ => Ok(None),
        };
    }

    if state.overlay_fs.is_some() {
        return Ok(None);
    }

    let (parent_path, name) = split_delete_parent_name(path)?;
    if state.root_fs_type == Some(FsType::CoreFs) {
        return Ok(state.corefs_driver.as_ref().map(|driver| DetachedMkdir {
            backend: DetachedMkdirBackend::CoreFs(Arc::clone(driver)),
            parent_path,
            name,
        }));
    }
    if state.root_fs_type == Some(FsType::ExFat) {
        return Ok(state.exfat_fs.as_ref().map(|driver| DetachedMkdir {
            backend: DetachedMkdirBackend::ExFat(Arc::clone(driver)),
            parent_path,
            name,
        }));
    }
    Ok(None)
}

fn execute_detached_mkdir(plan: DetachedMkdir, mode: Option<u16>) -> Result<(), FsError> {
    match plan.backend {
        DetachedMkdirBackend::CoreFs(driver) => {
            let (parent_inode, parent_type, _) =
                Filesystem::lookup(driver.as_ref(), &plan.parent_path)?;
            if parent_type != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            Filesystem::create_with_mode(
                driver.as_ref(),
                parent_inode,
                &plan.name,
                FileType::Directory,
                mode,
            )?;
            Ok(())
        }
        DetachedMkdirBackend::ExFat(driver) => driver.mkdir_at(&plan.parent_path, &plan.name, mode),
    }
}

fn execute_detached_stat(plan: &DetachedStat<'_>) -> Result<StatResult, FsError> {
    match &plan.backend {
        DetachedStatBackend::CoreFs(driver) => Filesystem::stat(driver.as_ref(), plan.path),
        DetachedStatBackend::ExFat(driver) => {
            let fs = driver.lock_inner();
            let entry = resolve_exfat_path(&fs, plan.path, plan.follow_last)?;
            Ok(StatResult {
                dos_attrs: entry.dos_attrs,
                file_type: entry.file_type,
                size: entry.size,
                is_symlink: entry.is_symlink,
                uid: entry.uid,
                gid: entry.gid,
                mode: entry.mode,
                times: entry.times,
            })
        }
    }
}

fn prepare_detached_stat(path: &str, follow_last: bool) -> Option<DetachedStat<'_>> {
    let vfs = vfs_lock();
    stat_plan(vfs.as_ref()?, path, follow_last)
}

// Only the Arc is detached from the VFS state. The relative path borrows
// the caller's normalized string and remains valid through the lookup.
fn stat_plan<'a>(state: &VfsState, path: &'a str, follow_last: bool) -> Option<DetachedStat<'a>> {
    if is_dev_path(path) {
        return None;
    }


    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        let q = if relative_path.is_empty() {
            "/"
        } else {
            relative_path
        };
        return match mnt_fs_type {
            FsType::CoreFs => state
                .mounted_corefs
                .iter()
                .find(|(p, _)| p == mount_path)
                .map(|(_, driver)| DetachedStat {
                    backend: DetachedStatBackend::CoreFs(Arc::clone(driver)),
                    path: q,
                    follow_last,
                }),
            FsType::ExFat => {
                state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, driver)| DetachedStat {
                        backend: DetachedStatBackend::ExFat(Arc::clone(driver)),
                        path: q,
                        follow_last,
                    })
            }
            _ => None,
        };
    }

    let q = if path.is_empty() { "/" } else { path };
    root_stat_backend(state).map(|backend| DetachedStat {
        backend,
        path: q,
        follow_last,
    })
}

fn prepare_detached_attrs(
    path: &str,
    op: DetachedAttrsOp,
) -> Result<Option<DetachedAttrs>, FsError> {
    if is_dev_path(path) {
        return Ok(None);
    }

    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        let q = if relative_path.is_empty() {
            String::from("/")
        } else {
            String::from(relative_path)
        };
        return match mnt_fs_type {
            FsType::CoreFs => {
                let driver = state
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, driver)| Arc::clone(driver))
                    .ok_or(FsError::NotFound)?;
                Ok(Some(DetachedAttrs {
                    backend: DetachedAttrsBackend::CoreFs(driver),
                    path: q,
                    op,
                }))
            }
            FsType::ExFat => {
                let driver = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, driver)| Arc::clone(driver))
                    .ok_or(FsError::IoError)?;
                Ok(Some(DetachedAttrs {
                    backend: DetachedAttrsBackend::ExFat(driver),
                    path: q,
                    op,
                }))
            }
            _ => Ok(None),
        };
    }

    let q = String::from(if path.is_empty() { "/" } else { path });
    if state.root_fs_type == Some(FsType::CoreFs) {
        return Ok(state.corefs_driver.as_ref().map(|driver| DetachedAttrs {
            backend: DetachedAttrsBackend::CoreFs(Arc::clone(driver)),
            path: q,
            op,
        }));
    }
    if state.root_fs_type == Some(FsType::ExFat) {
        return Ok(state.exfat_fs.as_ref().map(|driver| DetachedAttrs {
            backend: DetachedAttrsBackend::ExFat(Arc::clone(driver)),
            path: q,
            op,
        }));
    }

    Ok(None)
}

fn execute_detached_attrs(plan: DetachedAttrs) -> Result<(), FsError> {
    match plan.backend {
        DetachedAttrsBackend::CoreFs(driver) => match plan.op {
            DetachedAttrsOp::Mode(mode) => {
                Filesystem::set_mode_by_path(driver.as_ref(), &plan.path, mode)
            }
            DetachedAttrsOp::Owner { uid, gid } => {
                Filesystem::set_owner_by_path(driver.as_ref(), &plan.path, uid, gid)
            }
        },
        DetachedAttrsBackend::ExFat(driver) => match plan.op {
            DetachedAttrsOp::Mode(mode) => {
                Filesystem::set_mode_by_path(driver.as_ref(), &plan.path, mode)
            }
            DetachedAttrsOp::Owner { uid, gid } => {
                Filesystem::set_owner_by_path(driver.as_ref(), &plan.path, uid, gid)
            }
        },
    }
}

fn prepare_detached_readlink(path: &str) -> Option<DetachedReadlink> {
    if is_dev_path(path) {
        return None;
    }
    let vfs = vfs_lock();
    let state = vfs.as_ref()?;

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        let q = if relative_path.is_empty() {
            String::from("/")
        } else {
            String::from(relative_path)
        };
        return match mnt_fs_type {
            FsType::CoreFs => state
                .mounted_corefs
                .iter()
                .find(|(p, _)| p == mount_path)
                .map(|(_, driver)| DetachedReadlink {
                    backend: DetachedReadlinkBackend::CoreFs(Arc::clone(driver)),
                    path: q,
                }),
            FsType::ExFat => {
                let mount_path_owned = String::from(mount_path);
                state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, driver)| DetachedReadlink {
                        backend: DetachedReadlinkBackend::ExFat(Arc::clone(driver)),
                        path: q,
                    })
            }
            _ => None,
        };
    }

    if state.root_fs_type == Some(FsType::CoreFs) {
        return state.corefs_driver.as_ref().map(|driver| DetachedReadlink {
            backend: DetachedReadlinkBackend::CoreFs(Arc::clone(driver)),
            path: String::from(if path.is_empty() { "/" } else { path }),
        });
    }
    if state.root_fs_type == Some(FsType::ExFat) {
        return state.exfat_fs.as_ref().map(|driver| DetachedReadlink {
            backend: DetachedReadlinkBackend::ExFat(Arc::clone(driver)),
            path: String::from(if path.is_empty() { "/" } else { path }),
        });
    }
    None
}

fn execute_detached_readlink(plan: DetachedReadlink) -> Result<String, FsError> {
    match plan.backend {
        DetachedReadlinkBackend::CoreFs(driver) => {
            let st = Filesystem::stat(driver.as_ref(), &plan.path)?;
            if !st.is_symlink {
                return Err(FsError::InvalidPath);
            }
            let (inode, _, _) = Filesystem::lookup(driver.as_ref(), &plan.path)?;
            Filesystem::readlink(driver.as_ref(), inode)
        }
        DetachedReadlinkBackend::ExFat(driver) => {
            let fs = driver.lock_inner();
            let r = resolve_exfat_path(&fs, &plan.path, false)?;
            if !r.is_symlink {
                return Err(FsError::InvalidPath);
            }
            fs.readlink(r.inode, r.size)
        }
    }
}

impl VfsState {
    /// Returns the active root filesystem as a generic
    /// [`Filesystem`] reference, or `None` if no root has been
    /// mounted.  Used by the generic dispatch paths that don't need
    /// driver-specific APIs.
    fn root_fs(&self) -> Option<&(dyn Filesystem + Send + Sync)> {
        if let Some(d) = self.exfat_fs.as_ref() {
            return Some(d.as_ref());
        }
        if let Some(d) = self.fat_fs.as_ref() {
            return Some(d);
        }
        if let Some(d) = self.ntfs_fs.as_ref() {
            return Some(d);
        }
        if let Some(d) = self.corefs_driver.as_ref() {
            return Some(d.as_ref());
        }
        self.root_other.as_deref()
    }

    /// Returns whether any root filesystem is currently mounted.
    fn has_root(&self) -> bool {
        self.exfat_fs.is_some()
            || self.fat_fs.is_some()
            || self.ntfs_fs.is_some()
            || self.corefs_driver.is_some()
            || self.root_other.is_some()
    }

    /// Find the CoreFS driver serving `mount_path`. `mount_path` must be
    /// the *exact* mount point string (e.g. "/", "/mnt/corefs", "/System").
    /// Returns `None` if no CoreFS is mounted at that path.
    fn corefs_for_mount(&self, mount_path: &str) -> Option<&crate::fs::corefs::CoreFsDriver> {
        if mount_path == "/" {
            if self.root_fs_type == Some(FsType::CoreFs) {
                return self.corefs_driver.as_deref();
            }
            return None;
        }
        self.mounted_corefs
            .iter()
            .find(|(p, _)| p == mount_path)
            .map(|(_, d)| d.as_ref())
    }

    /// Find the CoreFS driver that serves the absolute file path `path`.
    /// Uses sub-mount dispatch when applicable and otherwise falls back to
    /// the CoreFS root driver. Returns `None` if no CoreFS driver owns the
    /// path (including when the root is not CoreFS and the path lives on
    /// another filesystem).
    fn corefs_for_path(&self, path: &str) -> Option<&crate::fs::corefs::CoreFsDriver> {
        if let Some((mp, _rel, t)) = path::find_submount(path, &self.mount_points) {
            if t == FsType::CoreFs {
                return self
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mp)
                    .map(|(_, d)| d.as_ref());
            }
            return None;
        }
        if self.root_fs_type == Some(FsType::CoreFs) {
            self.corefs_driver.as_deref()
        } else {
            None
        }
    }

    fn corefs_handle_for_path(&self, path: &str) -> Option<Arc<crate::fs::corefs::CoreFsDriver>> {
        if let Some((mp, _rel, t)) = path::find_submount(path, &self.mount_points) {
            if t == FsType::CoreFs {
                return self
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mp)
                    .map(|(_, d)| Arc::clone(d));
            }
            return None;
        }
        if self.root_fs_type == Some(FsType::CoreFs) {
            self.corefs_driver.as_ref().map(Arc::clone)
        } else {
            None
        }
    }

    fn mounted_exfat_handle_for_path(&self, path: &str) -> Option<Arc<ExFatFsDriver>> {
        self.mounted_exfat
            .iter()
            .find(|(p, _)| on_volume(path, p.as_str()))
            .map(|(_, d)| Arc::clone(d))
    }

    /// Allocate a free slot in the global open_files table. O(1) via free stack.
    /// Returns the slot index (global_id), or None if the table is full.
    fn alloc_slot(&mut self) -> Option<u32> {
        // Fast path: pop from free stack (O(1))
        if let Some(idx) = self.free_slots.pop() {
            return Some(idx);
        }
        // Slow path: extend table if below limit
        if self.open_files.len() < MAX_OPEN_FILES {
            let idx = self.open_files.len() as u32;
            self.open_files.push(None);
            return Some(idx);
        }
        None
    }

    /// Return a slot to the free stack when a file is closed.
    fn free_slot(&mut self, idx: u32) {
        let i = idx as usize;
        if i < self.open_files.len() {
            self.pending_exfat.remove(i);
            self.open_files[i] = None;
            self.free_slots.push(idx);
        }
    }
}

pub(crate) struct MountPoint {
    pub(crate) path: String,
    pub(crate) fs_type: FsType,
    pub(crate) device_id: u32,
}

/// Local filesystem lookup, including ownership from the same directory entry.
pub(crate) struct ResolvedEntry {
    /// Native DOS read-only, hidden, system and archive bits, independent of DAC.
    pub(crate) dos_attrs: u8,
    pub(crate) inode: u32,
    pub(crate) file_type: FileType,
    pub(crate) size: u64,
    pub(crate) is_symlink: bool,
    pub(crate) uid: u16,
    pub(crate) gid: u16,
    pub(crate) mode: u16,
    pub(crate) times: FileTimes,
}

impl ResolvedEntry {
    /// Linux data opens request native read/modify bits. Check the same
    /// entry that will be opened, before truncating it. Entries predating
    /// POSIX metadata keep the native filesystem's default behavior.
    fn check_open_access(&self, required: u16) -> Result<(), FsError> {
        use crate::fs::permissions::{check_permission, posix};
        if required != 0
            && self.file_type == FileType::Regular
            && (required & NATIVE_RIGHTS != 0 || posix::decode(self.mode).is_some())
            && !check_permission(self.uid, self.gid, self.mode, required & !NATIVE_RIGHTS)
        {
            return Err(FsError::PermissionDenied);
        }
        Ok(())
    }

    /// Whether the caller may add or remove names in this folder. Calls of
    /// native, Windows and macOS programs check before they get here.
    pub(crate) fn accepts_change(&self, needed: u16) -> bool {
        !crate::task::scheduler::current_thread_abi().is_linux()
            || crate::fs::permissions::check_permission(self.uid, self.gid, self.mode, needed)
    }
}

/// Initialize the VFS, reserving file descriptors 0-2 for stdin/stdout/stderr.
pub fn init() {
    let mut vfs = vfs_lock();
    *vfs = Some(VfsState {
        open_files: Vec::new(),
        pending_exfat: PendingExfat::default(),
        mount_points: Vec::new(),
        iso9660_fs: None,
        devfs: None,
        smbfs: Vec::new(),
        mounted_exfat: Vec::new(),
        mounted_corefs: Vec::new(),
        overlay_fs: None,
        corefs_driver: None,
        exfat_fs: None,
        fat_fs: None,
        fat_drives: Vec::new(),
        esp: None,
        update_esp: None,
        ntfs_fs: None,
        root_other: None,
        root_fs_type: None,
        free_slots: Vec::new(),
    });

    // Reserve fd 0, 1, 2
    let state = vfs.as_mut().expect("VFS must be initialized in init()");
    for _ in 0..3 {
        state.open_files.push(None);
    }

    crate::serial_verbose_println!("[OK] VFS initialized");
}

/// Check if a root disk filesystem is mounted.
pub fn has_root_fs() -> bool {
    let vfs = vfs_lock();
    vfs.as_ref().map(|s| s.has_root()).unwrap_or(false)
}

// ───────────────────────────────────────────────────────────────────────
// Generic root-FS probe registry (Phase 6).
// ───────────────────────────────────────────────────────────────────────
//
// Adding a new filesystem driver is now a two-step affair:
//
//   1. Implement the `Filesystem` trait (see `kernel/src/fs/vfs/types.rs`).
//   2. Provide a `try_mount_root(device_id, partition_lba, sectors) ->
//      Option<Box<dyn Filesystem + Send + Sync>>` function that probes
//      the volume's on-disk magic and constructs the driver on success.
//
// Add an entry to `ROOT_FS_PROBES` and the boot-time `mount("/")` will
// pick the new FS up automatically.  No further VFS changes required.

struct RootFsProbe {
    /// Human-readable name for diagnostics ("exFAT", "CoreFS", …).
    name: &'static str,
    /// FsType to record in the resulting `MountPoint` (drives later
    /// dispatch decisions in `find_submount` etc.).
    fs_type: FsType,
    /// Probe + mount.  Returns `true` on success (and has populated
    /// the matching typed field on `state`); `false` means
    /// "not this FS — skip to next probe".
    try_mount: fn(
        state: &mut VfsState,
        device_id: u32,
        partition_lba: u32,
        partition_sectors: u64,
    ) -> bool,
}

/// Registry of root-mount-capable filesystems, ordered by uniqueness
/// of magic so the most-specific format wins.  CoreFS first
/// (4-byte ODF magic at LBA 1), then exFAT (8-byte OEM "EXFAT   "),
/// NTFS ("NTFS    "), and finally FAT (BPB heuristics — least
/// strict, must come last).
const ROOT_FS_PROBES: &[RootFsProbe] = &[
    RootFsProbe {
        name: "CoreFS",
        fs_type: FsType::CoreFs,
        try_mount: probe_mount_corefs,
    },
    RootFsProbe {
        name: "exFAT",
        fs_type: FsType::ExFat,
        try_mount: probe_mount_exfat,
    },
    RootFsProbe {
        name: "NTFS",
        fs_type: FsType::Ntfs,
        try_mount: probe_mount_ntfs,
    },
    RootFsProbe {
        name: "FAT",
        fs_type: FsType::Fat,
        try_mount: probe_mount_fat,
    },
];

fn probe_mount_corefs(state: &mut VfsState, dev: u32, lba: u32, sectors: u64) -> bool {
    match crate::fs::corefs::try_mount_root_typed(dev, lba, sectors) {
        Some(driver) => {
            state.corefs_driver = Some(Arc::new(driver));
            true
        }
        None => false,
    }
}

fn probe_mount_exfat(state: &mut VfsState, dev: u32, lba: u32, sectors: u64) -> bool {
    match crate::fs::exfat::try_mount_root_typed(dev, lba, sectors) {
        Some(driver) => {
            state.exfat_fs = Some(Arc::new(driver));
            true
        }
        None => false,
    }
}

fn probe_mount_ntfs(state: &mut VfsState, dev: u32, lba: u32, sectors: u64) -> bool {
    match crate::fs::ntfs::try_mount_root_typed(dev, lba, sectors) {
        Some(driver) => {
            state.ntfs_fs = Some(driver);
            true
        }
        None => false,
    }
}

fn probe_mount_fat(state: &mut VfsState, dev: u32, lba: u32, sectors: u64) -> bool {
    match crate::fs::fat::try_mount_root_typed(dev, lba, sectors) {
        Some(driver) => {
            state.fat_fs = Some(driver);
            true
        }
        None => false,
    }
}

/// Mount a filesystem at the given path.
///
/// For root mounts (`path == "/"`), iterates [`ROOT_FS_PROBES`] until
/// one succeeds and stores the resulting driver in `state.root_fs`.
/// All future root-relative VFS calls dispatch through that
/// trait object.
///
/// For sub-mounts (Iso 9660 etc.) the existing per-FS instance fields
/// are used.
pub fn mount(path: &str, fs_type: FsType, device_id: u32) {
    crate::debug_println!(
        "  [VFS] mount: path='{}' fs_type={:?} device_id={}",
        path,
        fs_type,
        device_id
    );
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().expect("VFS not initialized");

    let actual_type =
        if fs_type == FsType::Fat || fs_type == FsType::ExFat || fs_type == FsType::CoreFs {
            // Generic root-FS probe loop.  Whichever probe successfully
            // constructs a driver wins — the input fs_type parameter is
            // effectively a hint and we honour what's actually on disk.
            let lba = root_partition_lba();
            let sectors = root_blockdev_id()
                .and_then(crate::drivers::storage::blockdev::get_device)
                .map(|d| d.size_sectors)
                .unwrap_or(0);
            if sectors > 0 {
                crate::fs::blockcache::set_write_range(device_id as u8, lba as u64, sectors);
            }

            let mut chosen: FsType = fs_type;
            let mut mounted = false;
            for probe in ROOT_FS_PROBES {
                if (probe.try_mount)(state, device_id, lba, sectors) {
                    state.root_fs_type = Some(probe.fs_type);
                    chosen = probe.fs_type;
                    mounted = true;
                    crate::serial_println!(
                        "  Mounted {} at '{}' (LBA {}, device {})",
                        probe.name,
                        path,
                        lba,
                        device_id
                    );
                    break;
                }
            }
            if !mounted {
                crate::serial_println!(
                    "  No FS driver matched the root partition at LBA {} (device {})",
                    lba,
                    device_id
                );
            }
            chosen
        } else if fs_type == FsType::Iso9660 {
            match Iso9660Fs::new() {
                Ok(iso) => {
                    state.iso9660_fs = Some(iso);
                    crate::serial_verbose_println!("  Mounted ISO 9660 at '{}'", path);
                }
                Err(_) => {
                    crate::serial_verbose_println!("  Failed to mount ISO 9660 at '{}'", path);
                }
            }
            FsType::Iso9660
        } else {
            fs_type
        };

    state.mount_points.push(MountPoint {
        path: String::from(path),
        fs_type: actual_type,
        device_id,
    });
}

/// Mount a raw installer ISO as root and report its whole-disk device to userspace.
#[cfg(target_arch = "x86_64")]
pub(crate) fn mount_installer_disk(dev: &crate::drivers::storage::blockdev::BlockDevice) -> Result<(), FsError> {
    let iso = Iso9660Fs::new_on_disk(dev.id)?;
    if iso.volume_id != "ANYOS_LIVE" {
        return Err(FsError::NotFound);
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    state.iso9660_fs = Some(iso);
    state.overlay_fs = Some(OverlayFs::new());
    set_root_blockdev_id(dev.id);
    crate::drivers::storage::blockdev::protect_installer_disk(dev.id);
    state.mount_points.push(MountPoint {
        path: String::from("/"),
        fs_type: FsType::Iso9660,
        device_id: dev.id as u32,
    });
    Ok(())
}

/// Remove a mount point entry by path (used to clean up failed mounts).
pub fn remove_mount(path: &str) {
    let mut vfs = vfs_lock();
    if let Some(ref mut state) = *vfs {
        state.mount_points.retain(|mp| mp.path != path);
    }
}

/// Mount a CoreFS volume read-only.
///
/// Boot-Code ruft diese Funktion auf, nachdem
/// [`crate::fs::corefs::probe::detect`] für die Partition `true` geliefert
/// hat. `partition_sectors` beschreibt die Länge der Partition in 512-Byte-
/// Sektoren (aus MBR/GPT). Bei Erfolg ist der Treiber unter `path` im VFS
/// registriert; read/write-Dispatch durch die klassischen VFS-Pfade folgt
/// in einem separaten Schritt (aktuell exponiert der Treiber seinen Read-
/// Pfad über [`crate::fs::corefs::CoreFsDriver`] direkt).
pub fn mount_corefs(
    path: &str,
    disk_id: u8,
    partition_lba: u32,
    partition_sectors: u64,
    device_id: u32,
) -> Result<(), FsError> {
    let adapter = crate::fs::corefs::BlockDeviceAdapter::new(
        disk_id,
        partition_lba,
        partition_sectors,
        /* read_only = */ false,
    )
    .map_err(|e| crate::fs::corefs::corefs_to_fs_error(&e))?;
    let driver = crate::fs::corefs::CoreFsDriver::mount_writable(adapter)?;
    if driver.has_hard_links() && !ofd::link_mount(path) {
        return Err(FsError::PermissionDenied);
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if path == "/" {
        // Root mount — populated by the generic `probe_mount_corefs` path
        // during boot, or explicitly via root-level dispatch.
        if state.corefs_driver.is_some() {
            return Err(FsError::AlreadyExists);
        }
        state.corefs_driver = Some(Arc::new(driver));
    } else {
        // Sub-mount — each partition lives in its own driver slot so that
        // statfs / read / write dispatch per mount path.
        if state.mounted_corefs.iter().any(|(p, _)| p == path)
            || state.mount_points.iter().any(|mp| mp.path == path)
        {
            return Err(FsError::AlreadyExists);
        }
        state
            .mounted_corefs
            .push((String::from(path), Arc::new(driver)));
    }
    state.mount_points.push(MountPoint {
        path: String::from(path),
        fs_type: FsType::CoreFs,
        device_id,
    });
    crate::serial_verbose_println!(
        "  Mounted CoreFS at '{}' (disk={}, lba={}, sectors={})",
        path,
        disk_id,
        partition_lba,
        partition_sectors
    );
    Ok(())
}

/// Mount a FUSE-Session als VFS-Dateisystem.
///
/// Die eigentliche Dateisystem-Logik lebt im Userspace-Daemon, der über die
/// [`crate::fs::fuse::FuseSession`] Requests empfängt. `session_id` identifiziert
/// die bereits via [`crate::fs::fuse::register_session`] registrierte Session.
///
/// `mount_path` ist der VFS-Pfad, unter dem der Mount erscheinen soll
/// (z. B. `/mnt/fuse`). Die Funktion legt eine eigene [`crate::fs::fuse::inode_map::InodeMap`]
/// pro Mount an; Root-Inode (VFS-`u32 = 1`) mappt auf FUSE-`u64 = 1`.
pub fn mount_fuse(mount_path: &str, session_id: u32) -> Result<(), FsError> {
    // Session muss existieren, sonst kein sinnvoller Mount.
    if crate::fs::fuse::session(session_id).is_none() {
        return Err(FsError::NotFound);
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    // Duplikatprüfung.
    for mp in &state.mount_points {
        if mp.path == mount_path {
            return Err(FsError::AlreadyExists);
        }
    }
    crate::fs::fuse::inode_map::ensure_mount(session_id);
    state.mount_points.push(MountPoint {
        path: String::from(mount_path),
        fs_type: FsType::Fuse,
        device_id: session_id,
    });
    crate::serial_verbose_println!("  Mounted FUSE session {} at '{}'", session_id, mount_path);
    Ok(())
}

/// Flush the currently-mounted CoreFS driver to disk (if any).
///
/// Intended as a shutdown / sync hook — persists any pending mutations
/// collected by the in-memory [`crate::fs::corefs::CoreFsDriver`] via
/// `save_state_native`. On read-only mounts this is a no-op.
///
/// Returns `Ok(false)` when no CoreFS volume is mounted.
pub fn sync_corefs() -> Result<bool, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    let mut any = false;
    if let Some(driver) = state.corefs_driver.as_ref() {
        driver.flush()?;
        any = true;
    }
    for (_, driver) in &state.mounted_corefs {
        driver.flush()?;
        any = true;
    }
    Ok(any)
}

/// Mount the device filesystem at /dev, bridging built-in virtual devices
/// with HAL-registered hardware devices.
pub fn mount_devfs() {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().expect("VFS not initialized");
    let mut devfs = DevFs::new();
    devfs.populate_from_hal();
    state.devfs = Some(devfs);
    state.mount_points.push(MountPoint {
        path: String::from("/dev"),
        fs_type: FsType::DevFs,
        device_id: 0,
    });
    crate::serial_verbose_println!("  Mounted DevFs at '/dev'");
}

/// Synchronize HAL-backed /dev entries without renumbering surviving nodes.
#[cfg(target_arch = "x86_64")]
pub(crate) fn refresh_devfs() {
    let mut vfs = vfs_lock();
    if let Some(devfs) = vfs.as_mut().and_then(|state| state.devfs.as_mut()) {
        devfs.populate_from_hal();
    }
}

/// Enable the OverlayFS: writable RAM layer over the ISO 9660 root filesystem.
/// Call this after mounting ISO 9660 as root (CD-ROM boot without a disk filesystem).
pub fn enable_overlay() {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().expect("VFS not initialized");
    if state.iso9660_fs.is_some() && state.overlay_fs.is_none() {
        state.overlay_fs = Some(OverlayFs::new());
        crate::serial_println!("[VFS] OverlayFS enabled (RAM overlay over ISO 9660)");
    }
}

/// Check if the overlay filesystem is active.
pub fn has_overlay() -> bool {
    let vfs = vfs_lock();
    if let Some(ref state) = *vfs {
        state.overlay_fs.is_some()
    } else {
        false
    }
}

/// Open a file by path with the given flags. Returns a file descriptor on success.
pub fn open(path: &str, flags: FileFlags) -> Result<FileDescriptor, FsError> {
    open_routed(path, flags, None, 0)
}

/// Open the file behind a shared mapping to write its pages back. The path
/// comes from an open file, which has passed all checks. `on_disk` tells that
/// it is the place on the disk already, which can be the hidden object of a
/// hard link. The mounts of the process do not know such a path.
pub(crate) fn open_mapped(path: &str, on_disk: bool, flags: FileFlags) -> Result<FileDescriptor, FsError> {
    if on_disk || links::object(path) { open_backing(path, flags, None, 0) } else { open(path, flags) }
}

/// Use the requested mode only in the filesystem's create branch. An
/// O_CREAT open of an existing entry must leave its permissions untouched.
pub(crate) fn open_posix(
    path: &str, flags: FileFlags, mode: Option<u16>,
) -> Result<FileDescriptor, FsError> {
    use crate::fs::permissions::{PERM_MODIFY, PERM_READ};
    let mut required = if flags.read { PERM_READ } else { 0 };
    if flags.write || flags.truncate {
        required |= PERM_MODIFY;
    }
    open_routed(path, flags, mode, required)
}

/// Part of `required`: files with native rights are checked as well.
const NATIVE_RIGHTS: u16 = 1 << 15;

/// Open a file that the caller may read, whatever kind of rights it has. A
/// link counts as the file it leads to, and the path is resolved only once.
pub(crate) fn open_readable(path: &str) -> Result<FileDescriptor, FsError> {
    open_routed(path, FileFlags::READ_ONLY, None, crate::fs::permissions::PERM_READ | NATIVE_RIGHTS)
}

fn open_routed(
    path: &str, flags: FileFlags, mode: Option<u16>, required: u16,
) -> Result<FileDescriptor, FsError> {
    confined::open(path, &flags)?;
    confinement::open(path, flags.write || flags.create || flags.truncate || flags.append)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.open(rel, path, flags, mode);
    }
    let path = if flags.create || flags.write || flags.truncate {
        route.writable(path)?
    } else {
        route.backing(path)?
    };
    if flags.write || flags.create || flags.truncate || flags.append { protected::change(path)?; }
    foreign::open(path, flags)?;
    let slot = links::following(path, |target| {
        let slot = open_backing(target, flags, mode, required)?;
        if target != path {
            // Still private to this call.
            let mut vfs = vfs_lock();
            let state = vfs.as_mut().ok_or(FsError::IoError)?;
            let file = state.open_files[slot as usize].as_mut().ok_or(FsError::BadFd)?;
            file.link = Some(links::LinkName { path: String::from(path), gone: false });
        }
        Ok(slot)
    })?;
    if let tmpfs::Route::Disk { pin, .. } = route {
        // The global slot is still private until the caller publishes it.
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        let file = state.open_files[slot as usize].as_mut().ok_or(FsError::BadFd)?;
        file.mount_pin = Some(pin);
    }
    Ok(slot)
}

fn open_backing(
    path: &str, flags: FileFlags, mode: Option<u16>, required: u16,
) -> Result<FileDescriptor, FsError> {
    if let Some((drive, rest)) = fat_drive::volume(path) {
        return fat_drive::open(&drive, path, rest, flags);
    }
    if let Some((driver, rel)) = esp::volume(path) {
        return esp::open(&driver, path, rel, flags);
    }
    sync_open_exfat_path(path, false)?;
    if let Some(plan) = prepare_detached_open(path, flags)? {
        let _name = name_gate(path);
        let _file = if flags.truncate { extent::gate(path) } else { extent::gate_beside_overwriters(path) };
        let result = execute_detached_open(plan, mode, required)?;
        #[cfg(feature = "kunit")]
        extent_test::pause();
        return insert_detached_open(result);
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    if state.free_slots.is_empty() && state.open_files.len() >= MAX_OPEN_FILES {
        return Err(FsError::TooManyOpenFiles);
    }

    // --- DevFs path ---
    if is_dev_path(path) {
        let name = dev_name(path);
        if name.is_empty() {
            return Err(FsError::IsADirectory);
        }
        let devfs = state.devfs.as_ref().ok_or(FsError::NotFound)?;
        let idx = devfs.lookup(name).ok_or(FsError::NotFound)?;

        let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;

        let file = OpenFile {
            dos_attrs: 0,
            mount_pin: None,
            path_retired: false,
            link: None,
            mode: 0,
            times: FileTimes::default(),
            fd: slot_id,
            path: String::from(path),
            file_type: FileType::Device,
            flags,
            position: 0,
            size: 0,
            fs_id: 1, // DevFs
            inode: idx as u32,
            parent_cluster: 0,
            refcount: 1,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            #[cfg(target_arch = "x86_64")]
            shm: None,
            tmpfs: None,
            readahead: ReadAheadState::new(0),
        };

        state.open_files[slot_id as usize] = Some(file);
        return Ok(slot_id);
    }

    // --- Mount point path (e.g. /mnt/cdrom0/..., /mnt/share/...) ---
    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        match mnt_fs_type {
            FsType::Iso9660 => {
                if let Some(ref iso) = state.iso9660_fs {
                    let (inode, file_type, size) = iso.lookup(relative_path)?;
                    let size = size as u64;
                    let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
                    let file = OpenFile {
                        dos_attrs: 0,
                        mount_pin: None,
                        path_retired: false,
                        link: None,
                        mode: 0,
                        times: FileTimes::default(),
                        fd: slot_id,
                        path: String::from(path),
                        file_type,
                        flags,
                        position: 0,
                        size,
                        fs_id: 2, // ISO 9660
                        inode,
                        parent_cluster: 0,
                        refcount: 1,
                        seek_cache_offset: 0,
                        seek_cache_cluster: 0,
                        entry_dirty: false,
                        append_buffer_offset: 0,
                        append_buffer: Vec::new(),
                        advisory_lock: None,
                        lock_cookie: 0,
                        ofd_locks: Vec::new(),
                        listing: None,
                        #[cfg(target_arch = "x86_64")]
                        shm: None,
                        tmpfs: None,
                        readahead: ReadAheadState::new(0),
                    };
                    state.open_files[slot_id as usize] = Some(file);
                    return Ok(slot_id);
                }
                return Err(FsError::NotFound);
            }
            FsType::Ntfs => {
                if state.ntfs_fs.is_some() {
                    if flags.write || flags.create || flags.truncate || flags.append {
                        return Err(FsError::PermissionDenied);
                    }
                    let (inode, file_type, size) = {
                        let ntfs = state.ntfs_fs.as_ref().unwrap().lock_inner();
                        ntfs.lookup(relative_path)?
                    };
                    let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
                    let file = OpenFile {
                        dos_attrs: 0,
                        mount_pin: None,
                        path_retired: false,
                        link: None,
                        mode: 0,
                        times: FileTimes::default(),
                        fd: slot_id,
                        path: String::from(path),
                        file_type,
                        flags,
                        position: 0,
                        size,
                        fs_id: 4, // NTFS
                        inode,
                        parent_cluster: 0,
                        refcount: 1,
                        seek_cache_offset: 0,
                        seek_cache_cluster: 0,
                        entry_dirty: false,
                        append_buffer_offset: 0,
                        append_buffer: Vec::new(),
                        advisory_lock: None,
                        lock_cookie: 0,
                        ofd_locks: Vec::new(),
                        listing: None,
                        #[cfg(target_arch = "x86_64")]
                        shm: None,
                        tmpfs: None,
                        readahead: ReadAheadState::new(0),
                    };
                    state.open_files[slot_id as usize] = Some(file);
                    return Ok(slot_id);
                }
                return Err(FsError::NotFound);
            }
            FsType::ExFat => {
                let mount_path_owned = String::from(mount_path);
                let exfat = state
                    .mounted_exfat
                    .iter_mut()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, fs)| fs)
                    .ok_or(FsError::IoError)?;
                let mut exfat = exfat.lock_inner();
                let lookup_result = if flags.write || flags.create || flags.truncate {
                    exfat.lookup_with_metadata(relative_path)
                } else {
                    resolve_exfat_path(&exfat, relative_path, true)
                };
                let (inode, file_type, size, parent_cluster, times) = match lookup_result {
                    Ok(r) => {
                        r.check_open_access(required)?;
                        let ResolvedEntry { inode, file_type, size, times, .. } = r;
                        if flags.truncate && flags.write {
                            let (parent_path, filename) = split_parent_name(relative_path)?;
                            let (pr_inode, _, _) = exfat.lookup(parent_path)?;
                            let (pc, _) = crate::fs::exfat::decode_inode(pr_inode);
                            exfat.truncate_file(pc, filename)?;
                            (0u32, file_type, 0u64, pc, FileTimes::default())
                        } else {
                            let pc = if flags.write {
                                let (parent_path, _) = split_parent_name(relative_path)?;
                                exfat
                                    .lookup(parent_path)
                                    .map(|(i, _, _)| crate::fs::exfat::decode_inode(i).0)
                                    .unwrap_or(0)
                            } else {
                                0
                            };
                            (inode, file_type, size, pc, times)
                        }
                    }
                    Err(FsError::NotFound) if flags.create => {
                        let (parent_path, filename) = split_parent_name(relative_path)?;
                        let folder = exfat.lookup_with_metadata(parent_path).map_err(FsError::as_parent)?;
                        let pc = exfat.folder_for_new(&folder, filename)?;
                        exfat.create_file_with_mode(pc, filename, mode)?;
                        (0u32, FileType::Regular, 0u64, pc, FileTimes::default())
                    }
                    Err(e) => return Err(e),
                };
                drop(exfat);
                let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
                let position = if flags.append { size } else { 0 };
                let file = OpenFile {
                    dos_attrs: 0,
                    mount_pin: None,
                    path_retired: false,
                    link: None,
                    mode: 0,
                    times,
                    fd: slot_id,
                    path: String::from(path),
                    file_type,
                    flags,
                    position,
                    size,
                    fs_id: 6, // Mounted exFAT
                    inode,
                    parent_cluster,
                    refcount: 1,
                    seek_cache_offset: 0,
                    seek_cache_cluster: 0,
                    entry_dirty: false,
                    append_buffer_offset: 0,
                    append_buffer: Vec::new(),
                    advisory_lock: None,
                    lock_cookie: 0,
                    ofd_locks: Vec::new(),
                    listing: None,
                    #[cfg(target_arch = "x86_64")]
                    shm: None,
                    tmpfs: None,
                    readahead: ReadAheadState::new(position),
                };
                state.open_files[slot_id as usize] = Some(file);
                return Ok(slot_id);
            }
            FsType::CoreFs => {
                let driver = state
                    .corefs_for_mount(mount_path)
                    .ok_or(FsError::NotFound)?;
                let q = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                let lookup_result = Filesystem::lookup(driver, q);
                let (inode, file_type, size) = match lookup_result {
                    Ok(r) => {
                        if flags.truncate && flags.write {
                            driver.truncate_file(r.0, 0)?;
                            (r.0, r.1, 0)
                        } else {
                            r
                        }
                    }
                    Err(FsError::NotFound) if flags.create => {
                        // Split into parent + name and create via driver.
                        let rel = q.trim_end_matches('/');
                        let (parent, name) = match rel.rfind('/') {
                            Some(0) => ("/", &rel[1..]),
                            Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                            None => ("/", rel),
                        };
                        let (parent_inode, parent_type, _) = Filesystem::lookup(driver, parent)?;
                        if parent_type != FileType::Directory {
                            return Err(FsError::NotADirectory);
                        }
                        let new_inode =
                            Filesystem::create_with_mode(driver, parent_inode, name, FileType::Regular, mode)?;
                        (new_inode, FileType::Regular, 0)
                    }
                    Err(e) => return Err(e),
                };
                let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
                let position = if flags.append { size } else { 0 };
                let file = OpenFile {
                    dos_attrs: 0,
                    mount_pin: None,
                    path_retired: false,
                    link: None,
                    mode: 0,
                    times: FileTimes::default(),
                    fd: slot_id,
                    path: String::from(path),
                    file_type,
                    flags,
                    position,
                    size,
                    fs_id: 8, // CoreFS
                    inode,
                    parent_cluster: 0,
                    refcount: 1,
                    seek_cache_offset: 0,
                    seek_cache_cluster: 0,
                    entry_dirty: false,
                    append_buffer_offset: 0,
                    append_buffer: Vec::new(),
                    advisory_lock: None,
                    lock_cookie: 0,
                    ofd_locks: Vec::new(),
                    listing: None,
                    #[cfg(target_arch = "x86_64")]
                    shm: None,
                    tmpfs: None,
                    readahead: ReadAheadState::new(position),
                };
                state.open_files[slot_id as usize] = Some(file);
                return Ok(slot_id);
            }
            FsType::Fuse => {
                let mount_path_owned = String::from(mount_path);
                let rel_owned = String::from(relative_path);
                let path_owned = String::from(path);
                return fuse_open_entry(state, &mount_path_owned, &rel_owned, flags, &path_owned, mode);
            }
            FsType::Smb => {
                let mount_path_owned = String::from(mount_path);
                let relative_path_owned = String::from(relative_path);
                let smb = state
                    .smbfs
                    .iter_mut()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, s)| s)
                    .ok_or(FsError::IoError)?;
                let lookup_result = smb.lookup(&relative_path_owned);
                let (inode, file_type, size) = match lookup_result {
                    Ok(r) => r,
                    Err(FsError::NotFound) if flags.create => {
                        // Create file on the SMB share
                        let rel = relative_path_owned.trim_end_matches('/');
                        let (parent, name) = match rel.rfind('/') {
                            Some(0) => ("/", &rel[1..]),
                            Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                            None => ("/", rel),
                        };
                        let (parent_inode, _, _) = smb.lookup(parent)?;
                        let new_inode = smb.create_entry(parent_inode, name, FileType::Regular)?;
                        (new_inode, FileType::Regular, 0)
                    }
                    Err(e) => return Err(e),
                };
                let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
                let file = OpenFile {
                    dos_attrs: 0,
                    mount_pin: None,
                    path_retired: false,
                    link: None,
                    mode: 0,
                    times: FileTimes::default(),
                    fd: slot_id,
                    path: String::from(path),
                    file_type,
                    flags,
                    position: 0,
                    size,
                    fs_id: 5, // SMB
                    inode,
                    parent_cluster: 0,
                    refcount: 1,
                    seek_cache_offset: 0,
                    seek_cache_cluster: 0,
                    entry_dirty: false,
                    append_buffer_offset: 0,
                    append_buffer: Vec::new(),
                    advisory_lock: None,
                    lock_cookie: 0,
                    ofd_locks: Vec::new(),
                    listing: None,
                    #[cfg(target_arch = "x86_64")]
                    shm: None,
                    tmpfs: None,
                    readahead: ReadAheadState::new(0),
                };
                state.open_files[slot_id as usize] = Some(file);
                return Ok(slot_id);
            }
            _ => {
                return Err(FsError::NotFound);
            }
        }
    }

    // --- exFAT path (primary OS filesystem, with symlink resolution) ---
    if state.exfat_fs.is_some() {
        let (inode, file_type, size, parent_cluster, times) = {
            let exfat_drv = state.exfat_fs.as_ref().unwrap();
            let mut exfat_guard = exfat_drv.lock_inner();
            let exfat = &mut *exfat_guard;
            // Resolve symlinks in the path before opening
            let lookup_result = if flags.write || flags.append || flags.create || flags.truncate {
                path::write_parent(exfat, path, "")
            } else {
                resolve_exfat_path(exfat, path, true)
            };
            match lookup_result {
                Ok(r) => {
                    if flags.truncate && flags.write {
                        let (parent_path, filename) = split_parent_name(path)?;
                        let pr = path::write_parent(exfat, parent_path, filename)?;
                        let (pc, _) = crate::fs::exfat::decode_inode(pr.inode);
                        exfat.truncate_file(pc, filename)?;
                        (0u32, r.file_type, 0u64, pc, FileTimes::default())
                    } else {
                        let parent_cluster = if flags.write {
                            let (parent_path, _) = split_parent_name(path)?;
                            resolve_exfat_path(exfat, parent_path, true)
                                .map(|pr| crate::fs::exfat::decode_inode(pr.inode).0)
                                .unwrap_or(0)
                        } else {
                            0
                        };
                        (r.inode, r.file_type, r.size, parent_cluster, r.times)
                    }
                }
                Err(FsError::NotFound) if flags.create => {
                    let (parent_path, filename) = split_parent_name(path)?;
                    let pr = path::write_parent(exfat, parent_path, filename)?;
                    let pc = exfat.folder_for_new(&pr, filename)?;
                    exfat.create_file_with_mode(pc, filename, mode)?;
                    (0u32, FileType::Regular, 0u64, pc, FileTimes::default())
                }
                Err(e) => return Err(e),
            }
        };

        let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
        let position = if flags.append { size } else { 0 };
        let file = OpenFile {
            dos_attrs: 0,
            mount_pin: None,
            path_retired: false,
            link: None,
            mode: 0,
            times,
            fd: slot_id,
            path: String::from(path),
            file_type,
            flags,
            position,
            size,
            fs_id: 3, // exFAT
            inode,
            parent_cluster,
            refcount: 1,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            #[cfg(target_arch = "x86_64")]
            shm: None,
            tmpfs: None,
            readahead: ReadAheadState::new(position),
        };
        state.open_files[slot_id as usize] = Some(file);
        return Ok(slot_id);
    }

    // --- FAT16 path (fallback / secondary mounts) ---
    if state.fat_fs.is_some() {
        let (inode, file_type, size, parent_cluster) = {
            let fat_drv = state.fat_fs.as_ref().unwrap();
            let mut fat_guard = fat_drv.lock_inner();
            let fat = &mut *fat_guard;
            let lookup_result = fat.lookup(path);
            match lookup_result {
                Ok((inode, file_type, size)) => {
                    // File exists
                    if flags.truncate && flags.write {
                        let (parent_path, filename) = split_parent_name(path)?;
                        let (parent_cluster, _, _) = fat.lookup(parent_path)?;
                        fat.truncate_file(parent_cluster, filename)?;
                        (0u32, file_type, 0u64, parent_cluster)
                    } else {
                        let parent_cluster = if flags.write {
                            let (parent_path, _) = split_parent_name(path)?;
                            fat.lookup(parent_path).map(|(c, _, _)| c).unwrap_or(0)
                        } else {
                            0
                        };
                        (inode, file_type, size as u64, parent_cluster)
                    }
                }
                Err(FsError::NotFound) if flags.create => {
                    let (parent_path, filename) = split_parent_name(path)?;
                    let (parent_cluster, parent_type, _) = fat.lookup(parent_path)?;
                    if parent_type != FileType::Directory {
                        return Err(FsError::NotADirectory);
                    }
                    fat.create_file(parent_cluster, filename)?;
                    (0u32, FileType::Regular, 0u64, parent_cluster)
                }
                Err(e) => return Err(e),
            }
        };

        let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;

        let position = if flags.append { size } else { 0 };

        let file = OpenFile {
            dos_attrs: 0,
            mount_pin: None,
            path_retired: false,
            link: None,
            mode: 0,
            times: FileTimes::default(),
            fd: slot_id,
            path: String::from(path),
            file_type,
            flags,
            position,
            size,
            fs_id: 0,
            inode,
            parent_cluster,
            refcount: 1,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            #[cfg(target_arch = "x86_64")]
            shm: None,
            tmpfs: None,
            readahead: ReadAheadState::new(position),
        };

        state.open_files[slot_id as usize] = Some(file);
        return Ok(slot_id);
    }

    // --- NTFS path (read-only) ---
    if state.ntfs_fs.is_some() {
        if flags.write || flags.create || flags.truncate || flags.append {
            return Err(FsError::PermissionDenied);
        }
        let (inode, file_type, size) = {
            let ntfs = state.ntfs_fs.as_ref().unwrap().lock_inner();
            ntfs.lookup(path)?
        };
        let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
        let file = OpenFile {
            dos_attrs: 0,
            mount_pin: None,
            path_retired: false,
            link: None,
            mode: 0,
            times: FileTimes::default(),
            fd: slot_id,
            path: String::from(path),
            file_type,
            flags,
            position: 0,
            size,
            fs_id: 4, // NTFS
            inode,
            parent_cluster: 0,
            refcount: 1,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            #[cfg(target_arch = "x86_64")]
            shm: None,
            tmpfs: None,
            readahead: ReadAheadState::new(0),
        };
        state.open_files[slot_id as usize] = Some(file);
        return Ok(slot_id);
    }

    // --- CoreFS root path (Phase 6 generic dispatch) ---
    if state.corefs_driver.is_some() {
        let driver = state.corefs_driver.as_ref().unwrap().as_ref();
        let q = if path.is_empty() { "/" } else { path };
        let (inode, file_type, size) = match Filesystem::lookup(driver, q) {
            Ok(r) => {
                if flags.truncate && flags.write {
                    driver.truncate_file(r.0, 0)?;
                    (r.0, r.1, 0)
                } else {
                    r
                }
            }
            Err(FsError::NotFound) if flags.create => {
                let rel = q.trim_end_matches('/');
                let (parent, name) = match rel.rfind('/') {
                    Some(0) => ("/", &rel[1..]),
                    Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                    None => ("/", rel),
                };
                let (parent_inode, parent_type, _) = Filesystem::lookup(driver, parent)?;
                if parent_type != FileType::Directory {
                    return Err(FsError::NotADirectory);
                }
                let new_inode = Filesystem::create_with_mode(driver, parent_inode, name, FileType::Regular, mode)?;
                (new_inode, FileType::Regular, 0)
            }
            Err(e) => return Err(e),
        };
        let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
        let position = if flags.append { size } else { 0 };
        let file = OpenFile {
            dos_attrs: 0,
            mount_pin: None,
            path_retired: false,
            link: None,
            mode: 0,
            times: FileTimes::default(),
            fd: slot_id,
            path: String::from(path),
            file_type,
            flags,
            position,
            size,
            fs_id: 8, // CoreFS
            inode,
            parent_cluster: 0,
            refcount: 1,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            #[cfg(target_arch = "x86_64")]
            shm: None,
            tmpfs: None,
            readahead: ReadAheadState::new(position),
        };
        state.open_files[slot_id as usize] = Some(file);
        return Ok(slot_id);
    }

    // --- OverlayFS root (CD-ROM boot with writable RAM overlay) ---
    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_mut().ok_or(FsError::IoError)?;

        let lookup_result = overlay.lookup(iso, path);
        let (inode, file_type, size) = match lookup_result {
            Ok(r) => {
                if flags.truncate && flags.write {
                    overlay.truncate(iso, path)?;
                    let (i, ft, _) = overlay.lookup(iso, path)?;
                    (i, ft, 0u64)
                } else {
                    r
                }
            }
            Err(FsError::NotFound) if flags.create => {
                let new_inode = overlay.create_file(path)?;
                (new_inode, FileType::Regular, 0u64)
            }
            Err(e) => return Err(e),
        };

        let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
        let position = if flags.append { size } else { 0 };
        let file = OpenFile {
            dos_attrs: 0,
            mount_pin: None,
            path_retired: false,
            link: None,
            mode: 0,
            times: FileTimes::default(),
            fd: slot_id,
            path: String::from(path),
            file_type,
            flags,
            position,
            size,
            fs_id: 7, // OverlayFS
            inode,
            parent_cluster: 0,
            refcount: 1,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            #[cfg(target_arch = "x86_64")]
            shm: None,
            tmpfs: None,
            readahead: ReadAheadState::new(position),
        };
        state.open_files[slot_id as usize] = Some(file);
        return Ok(slot_id);
    }

    // --- ISO 9660 root fallback (CD-ROM boot without overlay, read-only) ---
    if let Some(ref iso) = state.iso9660_fs {
        if flags.write || flags.create || flags.truncate || flags.append {
            return Err(FsError::PermissionDenied);
        }
        let (inode, file_type, size) = iso.lookup(path)?;
        let size = size as u64;
        let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
        let file = OpenFile {
            dos_attrs: 0,
            mount_pin: None,
            path_retired: false,
            link: None,
            mode: 0,
            times: FileTimes::default(),
            fd: slot_id,
            path: String::from(path),
            file_type,
            flags,
            position: 0,
            size,
            fs_id: 2, // ISO 9660
            inode,
            parent_cluster: 0,
            refcount: 1,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            #[cfg(target_arch = "x86_64")]
            shm: None,
            tmpfs: None,
            readahead: ReadAheadState::new(0),
        };
        state.open_files[slot_id as usize] = Some(file);
        return Ok(slot_id);
    }

    Err(FsError::IoError)
}

/// Close a global open file slot (by slot_id). Decrements refcount, frees if 0.
pub fn close(slot_id: FileDescriptor) -> Result<(), FsError> {
    close_with(slot_id, true)
}

/// Close without waiting for the disk. The directory entry is up to date for
/// every reader, and `writeback_daemon` writes the caches within a second.
/// An fsync remains the way to make the contents durable.
pub(crate) fn close_deferred(slot_id: FileDescriptor) -> Result<(), FsError> {
    close_with(slot_id, false)
}

fn close_with(slot_id: FileDescriptor, durable: bool) -> Result<(), FsError> {
    let writer = slot_writer(slot_id)?;
    // sys_close has already removed the local descriptor. A writeback error
    // must reach the caller without leaking the slot or its advisory lock.
    let mut result = flush_exfat_append_locked(slot_id, &writer);
    let mut do_writeback = false;
    let mut disks_to_flush: Vec<u8> = Vec::new();
    let mut exfat_commit = false;
    let mut corefs_to_flush: Option<Arc<crate::fs::corefs::CoreFsDriver>> = None;
    let mut fuse_release: Option<(Arc<crate::fs::fuse::FuseSession>, fuse_proto::Request)> = None;
    let mut free_after_commit = false;
    {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;

        let (refcount, fs_id, was_writable) = {
            let file = state
                .open_files
                .get(slot_id as usize)
                .and_then(|e| e.as_ref())
                .ok_or(FsError::BadFd)?;
            (file.refcount, file.fs_id, file.flags.write)
        };

        if refcount > 1 {
            let file = state
                .open_files
                .get_mut(slot_id as usize)
                .and_then(|e| e.as_mut())
                .ok_or(FsError::BadFd)?;
            file.refcount -= 1;
        } else {
            if was_writable && (fs_id == 3 || fs_id == 6) {
                // A failed final append leaves the logical size ahead of the
                // written prefix. Publish only that prefix so unlink can find
                // its FAT chain. Other references retain the buffer for retry.
                let slot = slot_id as usize;
                if result.is_err() {
                    let file = state.open_files[slot].as_mut().ok_or(FsError::BadFd)?;
                    if !file.append_buffer.is_empty() {
                        file.size = file.append_buffer_offset;
                    }
                }
                exfat_commit = true;
                do_writeback = durable;
            }
            if was_writable && fs_id == 8 {
                if let Some(path) = state
                    .open_files
                    .get(slot_id as usize)
                    .and_then(|e| e.as_ref())
                    .map(|f| f.path.clone())
                {
                    if let Some(driver) = state.corefs_handle_for_path(&path) {
                        corefs_to_flush = Some(driver);
                    }
                }
            }
            if fs_id == 9 {
                // Send Release to the FUSE daemon. Failures are logged but
                // don't block slot-free — the kernel side must always
                // release the slot to avoid FD leaks.
                if let Some(Some(file)) = state.open_files.get(slot_id as usize) {
                    if let Ok((sid, session)) = fuse_session_of(file) {
                        if let Some(ino_u64) = crate::fs::fuse::inode_map::to_u64(sid, file.inode) {
                            let fh = fuse_fh_of(file);
                            fuse_release =
                                Some((session, fuse_proto::Request::Release { ino: ino_u64, fh }));
                        }
                    }
                }
            }
            // The slot is freed after the commit, without this lock in
            // between. Nobody may take a new reference to it any more.
            if let Some(file) = state.open_files[slot_id as usize].as_mut() {
                file.refcount = 0;
            }
            free_after_commit = true;
        }
    } // VFS lock released

    if exfat_commit {
        match extent::commit(slot_id as usize, durable) {
            Ok(Some((_, disk_id))) => queue_disk_flush(&mut disks_to_flush, disk_id),
            Ok(None) => {}
            Err(err) => result = result.and(Err(err)),
        }
    }
    if free_after_commit {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        state.free_slot(slot_id);
    }
    drop(writer);
    if let Some((session, req)) = fuse_release {
        let _ = crate::fs::fuse::fuse_call(&session, &req);
    }
    // Flush write-back cache outside VFS lock (may block on disk I/O)
    if do_writeback {
        flush_blockcache_for_disks(&disks_to_flush);
    }
    if let Some(driver) = corefs_to_flush {
        result = driver.flush();
    }
    result
}

/// Copy a process file table and acquire one VFS reference per inherited
/// descriptor. The VFS mutex must be acquired *before* the short FD-table
/// spinlock taken by `copy`. Once copied, a sibling may detach a descriptor
/// but cannot finish close or recycle its slot until we have pinned it.
pub(crate) fn snapshot_file_refs(
    copy: impl FnOnce() -> Option<crate::fs::fd_table::FdTable>,
) -> Option<crate::fs::fd_table::FdTable> {
    use crate::fs::fd_table::FdKind;
    let mut vfs = vfs_lock();
    let state = vfs.as_mut()?;
    let mut table = copy()?;
    table.lock_owner = 0; // record locks stay with the parent
    for (i, entry) in table.entries.iter().enumerate() {
        let FdKind::File { global_id } = entry.kind else { continue };
        let slot = state.open_files.get_mut(global_id as usize).and_then(Option::as_mut);
        if let Some(file) = slot {
            if let Some(next) = file.refcount.checked_add(1) {
                file.refcount = next;
                continue;
            }
        }
        // No other owner can disappear while the VFS mutex is held.
        // Roll back our increments, including repeated aliases.
        for pinned in &table.entries[..i] {
            if let FdKind::File { global_id } = pinned.kind {
                if let Some(file) = state.open_files[global_id as usize].as_mut() {
                    file.refcount -= 1;
                }
            }
        }
        return None;
    }
    Some(table)
}

/// Increment the reference count on a global open file slot (for dup).
pub fn incref(slot_id: u32) {
    let _ = try_incref(slot_id);
}

/// Pin a global file while transferring it between Linux descriptor tables.
/// The caller still has to recheck its local slot after acquiring this pin.
pub(crate) fn try_incref(slot_id: u32) -> bool {
    let mut vfs = vfs_lock();
    if let Some(state) = vfs.as_mut() {
        if let Some(Some(file)) = state.open_files.get_mut(slot_id as usize) {
            if let Some(next) = file.refcount.checked_add(1).filter(|_| file.refcount != 0) {
                file.refcount = next;
                return true;
            }
        }
    }
    false
}

/// Preferred userspace copy chunk for writes into this global file slot.
///
/// exFAT benefits from larger chunks because the write path can coalesce full
/// cluster runs into fewer storage commands. CoreFS deliberately stays on the
/// conservative syscall chunk size selected by `sys_write`.
pub fn preferred_write_chunk(slot_id: FileDescriptor) -> usize {
    let mut vfs = vfs_lock();
    let Some(state) = vfs.as_mut() else {
        return 16 * 1024;
    };
    match state
        .open_files
        .get(slot_id as usize)
        .and_then(|e| e.as_ref())
        .map(|f| f.fs_id)
    {
        Some(3) | Some(6) => 128 * 1024,
        _ => 16 * 1024,
    }
}

/// Drop a reference on an open file slot when nobody can receive an error:
/// a descriptor replaced by dup2, a failed call or the end of a process.
/// As with `close_deferred` nobody waits for the disk. Each file that a shell
/// redirects its output to would otherwise cost several milliseconds.
pub fn decref(slot_id: u32) {
    if let Err(err) = close_deferred(slot_id) {
        if !matches!(err, FsError::BadFd) {
            crate::serial_println!("[vfs] close failed slot={} err={:?}", slot_id, err);
        }
    }
}

fn prepare_detached_read(slot_id: FileDescriptor, len: usize) -> Result<DetachedReadPrep, FsError> {

    let (_writer, mut vfs) = ofd::lock_settled(slot_id)?;
    let (fs_id, path, position, size, inode, backend, seek_hint, readahead_state) = {
        if len == 0 {
            return Ok(DetachedReadPrep::Eof);
        }
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        let file = state
            .open_files
            .get(slot_id as usize)
            .and_then(|e| e.as_ref())
            .ok_or(FsError::BadFd)?;
        let fs_id = file.fs_id;
        let path = ReadPath::snapshot(&file.path);
        let backend = match fs_id {
            3 => {
                let driver = state
                    .exfat_fs
                    .as_ref()
                    .map(Arc::clone)
                    .ok_or(FsError::IoError)?;
                DetachedReadBackend::ExFat(driver)
            }
            6 => {
                let driver = state
                    .mounted_exfat_handle_for_path(&path)
                    .ok_or(FsError::IoError)?;
                DetachedReadBackend::ExFat(driver)
            }
            8 => {
                let driver = state
                    .corefs_handle_for_path(&path)
                    .ok_or(FsError::IoError)?;
                DetachedReadBackend::CoreFs(driver)
            }
            id @ (esp::ID | esp::UPDATE_ID) => DetachedReadBackend::Esp(esp::handle(state, id, &path)?),
            fat_drive::ID => DetachedReadBackend::Fat(fat_drive::handle(state, &path)?),
            _ => return Ok(DetachedReadPrep::Unsupported),
        };
        let seek_hint = if file.seek_cache_cluster >= 2 && file.seek_cache_offset <= file.position {
            Some((file.seek_cache_offset, file.seek_cache_cluster))
        } else {
            None
        };
        (
            fs_id,
            path,
            file.position,
            file.size,
            file.inode,
            backend,
            seek_hint,
            file.readahead,
        )
    };

    if position >= size {
        return Ok(DetachedReadPrep::Eof);
    }

    let remaining = (size - position) as usize;
    let reserved = len.min(remaining);
    let readahead = if matches!(&backend, DetachedReadBackend::ExFat(_)) {
        exfat_readahead_decision(
            readahead_state,
            position,
            size,
            reserved,
            exfat_readahead_memory_cap(),
        )
    } else {
        ExFatReadAheadDecision {
            state: readahead_state,
            prefetch: None,
            plan_len: reserved,
        }
    };

    // A cached single extent needs neither FAT traversal nor allocation.
    // Reserve its cursor while the original snapshot is still locked. Never
    // wait on the driver or do device I/O while holding the global lock.
    if let DetachedReadBackend::ExFat(driver) = &backend {
        if let Some(plan) = driver.try_inline_read_plan(
            inode, size, position, readahead.plan_len, seek_hint,
        ) {
            let file = vfs.as_mut().and_then(|state| state.open_files[slot_id as usize].as_mut())
                .ok_or(FsError::BadFd)?;
            file.position = position + reserved as u64;
            file.readahead = readahead.state;
            if plan.hint_cluster >= 2 && readahead.plan_len == reserved {
                file.seek_cache_offset = plan.hint_offset;
                file.seek_cache_cluster = plan.hint_cluster;
            }
            return Ok(DetachedReadPrep::Ready(DetachedRead {
                backend,
                exfat_plan: Some(plan),
                exfat_prefetch: readahead.prefetch,
                inode,
                position,
                size,
                reserved,
                path,
                exfat_read_hint: None,
            }));
        }
    }
    // Keep this descriptor serialized through the cursor reservation.
    // Otherwise a sibling read can advance the shared position during
    // FAT traversal and make the validation below spuriously return BadFd.
    drop(vfs);

    let (exfat_plan, exfat_read_hint) = match &backend {
        DetachedReadBackend::ExFat(driver) => {
            let exfat = driver.lock_inner();
            let read_plan =
                exfat.get_file_read_plan_range(inode, size, position, reserved, seek_hint);
            let hint = if read_plan.hint_cluster >= 2
                && seek_hint != Some((read_plan.hint_offset, read_plan.hint_cluster))
            {
                Some(ExFatReadHint {
                    offset: read_plan.hint_offset,
                    cluster: read_plan.hint_cluster,
                })
            } else {
                None
            };
            if readahead.plan_len > reserved {
                (
                    Some(exfat.get_file_read_plan_range(
                        inode,
                        size,
                        position,
                        readahead.plan_len,
                        seek_hint,
                    )),
                    hint,
                )
            } else {
                (Some(read_plan), hint)
            }
        }
        DetachedReadBackend::CoreFs(_) | DetachedReadBackend::Esp(_) | DetachedReadBackend::Fat(_) => (None, None),
    };

    {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        if file.fs_id != fs_id
            || file.inode != inode
            || file.path != *path
            || file.position != position
            || file.size != size
        {
            return Ok(DetachedReadPrep::Changed);
        }
        file.position = position.saturating_add(reserved as u64);
        if matches!(&backend, DetachedReadBackend::ExFat(_)) {
            file.readahead = readahead.state;
        }
    }

    Ok(DetachedReadPrep::Ready(DetachedRead {
        backend,
        exfat_plan,
        exfat_prefetch: readahead.prefetch,
        inode,
        position,
        size,
        reserved,
        path,
        exfat_read_hint,
    }))
}

/// Complete a short read directly from the block cache when both the
/// source and destination are resident. No I/O, allocation, or page faults
/// are allowed under the cache guard. On any miss use normal buffered I/O.
#[cfg(target_arch = "x86_64")]
pub(crate) fn try_read_user(
    slot: FileDescriptor, offset: Option<u64>, ptr: u64, len: usize,
) -> Option<usize> {
    if !(1..=4096).contains(&len) {
        return None;
    }
    // A competing resident read often releases VFS before we can even
    // stage a fallback buffer. Retry briefly on SMP, never wait for I/O
    // here. The fallback takes the regular instrumented lock after staging.
    let mut vfs = VFS.try_lock().or_else(|| {
        if crate::arch::hal::cpu_count() > 1 {
            for _ in 0..12 {
                core::hint::spin_loop();
                if let Some(guard) = VFS.try_lock() {
                    return Some(guard);
                }
            }
        }
        None
    })?;
    // A detached writer can own the cursor while outside VFS. Defer to
    // the serialized path in that case. Otherwise a new writer must take
    // this same VFS lock before it can observe or change the position.
    if offset.is_none() && SLOT_WRITERS.get(slot as usize)?.is_held() {
        return None;
    }
    let state = vfs.as_mut()?;
    let file = state.open_files.get(slot as usize)?.as_ref()?;
    if file.fs_id != 3 || state.pending_for(&file.path).next().is_some()
        || file_pages::stored(&file.path)
    {
        return None;
    }
    let pos = offset.unwrap_or(file.position);
    let n = len.min(file.size.saturating_sub(pos) as usize);
    if n == 0 {
        return Some(0);
    }
    let next = if offset.is_none() {
        let mut next = file.readahead;
        if pos != next.next_offset || pos + n as u64 == file.size {
            // No speculative window for a discontinuity or the last byte.
            next.reset(pos + n as u64);
        } else {
            let decision = exfat_readahead_decision(
                next, pos, file.size, n, exfat_readahead_memory_cap(),
            );
            if decision.prefetch.is_some() {
                return None;
            }
            next = decision.state;
        }
        Some(next)
    } else {
        None
    };
    let hint = (file.seek_cache_offset, file.seek_cache_cluster);
    let (base, cluster) = state.exfat_fs.as_ref()?.try_resident_read(
        file.inode, pos, n, hint, |bytes| crate::memory::virtual_mem::try_copy_to_resident_user(ptr, bytes),
    )?;
    if let Some(next) = next {
        let file = state.open_files[slot as usize].as_mut()?;
        file.position += n as u64;
        file.readahead = next;
        file.seek_cache_offset = base;
        file.seek_cache_cluster = cluster;
    }
    Some(n)
}

/// Positional reads and mmap must observe buffered writes through other
/// handles, even if the reader itself is clean. Keep the lock for the
/// snapshot when no writer needs flushing. A flush can take the slot writer
/// mutex, so release the global lock first and revalidate the path on return.
fn positional_read_lock(slot_id: FileDescriptor) -> Result<VfsLockGuard, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    let file = state.open_files.get(slot_id as usize)
        .and_then(Option::as_ref).ok_or(FsError::BadFd)?;
    if state.pending_for(&file.path).next().is_none() {
        return Ok(vfs);
    }
    let path = ReadPath::snapshot(&file.path);
    drop(vfs);
    sync_open_exfat_path(&path, false)?;
    let vfs = vfs_lock();
    let file = vfs.as_ref().and_then(|state| state.open_files.get(slot_id as usize))
        .and_then(Option::as_ref).ok_or(FsError::BadFd)?;
    if file.path != *path {
        return Err(FsError::Busy);
    }
    Ok(vfs)
}

fn prepare_detached_read_at(
    vfs: VfsLockGuard,
    slot_id: FileDescriptor,
    offset: u64,
    len: usize,
) -> Result<DetachedReadPrep, FsError> {
    let (path, size, inode, backend, seek_hint) = {
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        let file = state
            .open_files
            .get(slot_id as usize)
            .and_then(|e| e.as_ref())
            .ok_or(FsError::BadFd)?;
        let path = ReadPath::snapshot(&file.path);
        let backend = match file.fs_id {
            3 => {
                let driver = state
                    .exfat_fs
                    .as_ref()
                    .map(Arc::clone)
                    .ok_or(FsError::IoError)?;
                DetachedReadBackend::ExFat(driver)
            }
            6 => {
                let driver = state
                    .mounted_exfat_handle_for_path(&path)
                    .ok_or(FsError::IoError)?;
                DetachedReadBackend::ExFat(driver)
            }
            8 => {
                let driver = state
                    .corefs_handle_for_path(&path)
                    .ok_or(FsError::IoError)?;
                DetachedReadBackend::CoreFs(driver)
            }
            id @ (esp::ID | esp::UPDATE_ID) => DetachedReadBackend::Esp(esp::handle(state, id, &path)?),
            fat_drive::ID => DetachedReadBackend::Fat(fat_drive::handle(state, &path)?),
            _ => return Ok(DetachedReadPrep::Unsupported),
        };
        // Sequential pread/mmap chunks must not walk the FAT from the
        // beginning on every read. A positional read leaves f_pos alone.
        let hint = (file.seek_cache_cluster >= 2 && file.seek_cache_offset <= offset)
            .then_some((file.seek_cache_offset, file.seek_cache_cluster));
        (path, file.size, file.inode, backend, hint)
    };

    drop(vfs);
    if offset >= size {
        return Ok(DetachedReadPrep::Eof);
    }

    let reserved = len.min((size - offset).min(usize::MAX as u64) as usize);
    let exfat_plan = match &backend {
        DetachedReadBackend::ExFat(driver) => {
            let exfat = driver.lock_inner();
            Some(exfat.get_file_read_plan_range(inode, size, offset, reserved, seek_hint))
        }
        DetachedReadBackend::CoreFs(_) | DetachedReadBackend::Esp(_) | DetachedReadBackend::Fat(_) => None,
    };

    let exfat_read_hint = exfat_plan.as_ref().and_then(|plan| {
        (plan.hint_cluster >= 2 && seek_hint != Some((plan.hint_offset, plan.hint_cluster))).then_some(ExFatReadHint {
            offset: plan.hint_offset,
            cluster: plan.hint_cluster,
        })
    });
    Ok(DetachedReadPrep::Ready(DetachedRead {
        backend,
        exfat_plan,
        exfat_prefetch: None,
        inode,
        position: offset,
        size,
        reserved,
        path,
        exfat_read_hint,
    }))
}

fn finish_detached_read(
    slot_id: FileDescriptor,
    plan: &DetachedRead,
    result: Result<usize, FsError>,
) -> Result<usize, FsError> {
    let bytes_read = match result {
        Ok(n) => n,
        Err(err) => {
            rollback_detached_read(slot_id, plan, plan.reserved);
            return Err(err);
        }
    };

    let unread = plan.reserved.saturating_sub(bytes_read);
    if unread > 0 && detached_read_file_changed(slot_id, plan) {
        rollback_detached_read(slot_id, plan, unread);
        return Err(FsError::IoError);
    }
    if unread == 0 {
        if let Some(hint) = plan.exfat_read_hint {
            update_detached_read_hint(slot_id, plan, hint);
        }
        return Ok(bytes_read);
    }
    rollback_detached_read(slot_id, plan, unread);
    Ok(bytes_read)
}

fn update_detached_read_hint(slot_id: FileDescriptor, plan: &DetachedRead, hint: ExFatReadHint) {
    let mut vfs = vfs_lock();
    let Some(state) = vfs.as_mut() else {
        return;
    };
    let Some(Some(file)) = state.open_files.get_mut(slot_id as usize) else {
        return;
    };
    if file.inode != plan.inode
        || !open_path_matches_after_exfat_rename(file, &plan.path, plan.inode)
        || file.size != plan.size
    {
        return;
    }
    file.seek_cache_offset = hint.offset;
    file.seek_cache_cluster = hint.cluster;
}

fn execute_detached_read(plan: &DetachedRead, buf: &mut [u8]) -> Result<usize, FsError> {
    if let Some(exfat_plan) = &plan.exfat_plan {
        let bytes_read =
            exfat_plan.execute_range(plan.position, &mut buf[..plan.reserved])?;
        if bytes_read == plan.reserved {
            if let Some(prefetch) = plan.exfat_prefetch {
                exfat_plan.prefetch_range(prefetch.offset, prefetch.len);
            }
        }
        return Ok(bytes_read);
    }

    let mut total = 0usize;
    while total < plan.reserved {
        let offset = plan.position.saturating_add(total as u64);
        let chunk = &mut buf[total..plan.reserved];
        let n = match &plan.backend {
            DetachedReadBackend::Fat(drive) => drive.lock().read(plan.inode, plan.size as u32, offset, chunk),
            DetachedReadBackend::Esp(driver) => {
                let driver = driver.lock();
                let fs = driver.reader();
                let rel = esp::relative(&plan.path)?;
                if fs.lookup(rel)?.0 != plan.inode {
                    return Err(FsError::BadFd);
                }
                fs.read_file(plan.inode, offset as u32, chunk)
            }
            DetachedReadBackend::CoreFs(driver) => {
                Filesystem::read(driver.as_ref(), plan.inode, offset, chunk)
            }
            DetachedReadBackend::ExFat(driver) => {
                Filesystem::read(driver.as_ref(), plan.inode, offset, chunk)
            }
        }?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n.min(chunk.len()));
    }
    Ok(total)
}

fn rollback_detached_read(slot_id: FileDescriptor, plan: &DetachedRead, amount: usize) {
    if amount == 0 {
        return;
    }

    let mut vfs = vfs_lock();
    let Some(state) = vfs.as_mut() else {
        return;
    };
    let Some(Some(file)) = state.open_files.get_mut(slot_id as usize) else {
        return;
    };
    if file.inode != plan.inode
        || !open_path_matches_after_exfat_rename(file, &plan.path, plan.inode)
    {
        return;
    }
    file.position = file.position.saturating_sub(amount as u64);
    file.readahead.reset(file.position);
}

fn detached_read_file_changed(slot_id: FileDescriptor, plan: &DetachedRead) -> bool {
    let vfs = vfs_lock();
    let Some(state) = vfs.as_ref() else {
        return true;
    };
    let Some(Some(file)) = state.open_files.get(slot_id as usize) else {
        return true;
    };
    file.inode != plan.inode
        || !open_path_matches_after_exfat_rename(file, &plan.path, plan.inode)
        || file.size != plan.size
}

fn prepare_detached_write(
    slot_id: FileDescriptor,
    len: usize,
    offset: Option<u64>,
    extend: bool,
) -> Result<DetachedWritePrep, FsError> {
    if len == 0 {
        return Ok(DetachedWritePrep::Empty);
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if extent::removed(state, slot_id) {
        return Ok(DetachedWritePrep::Removed);
    }
    if offset.is_none() {
        if let Some(peer) = extent::to_end(state, slot_id) {
            return Ok(DetachedWritePrep::Peer(peer));
        }
    }
    let (
        fs_id,
        path,
        inode,
        size,
        position,
        parent_cluster,
        seek_cache_offset,
        seek_cache_cluster,
        sync_write,
    ) = {
        let file = state
            .open_files
            .get(slot_id as usize)
            .and_then(|e| e.as_ref())
            .ok_or(FsError::BadFd)?;
        if !file.flags.write {
            return Err(FsError::PermissionDenied);
        }
        (
            file.fs_id,
            file.path.clone(),
            file.inode,
            file.size,
            offset.unwrap_or(file.position),
            file.parent_cluster,
            file.seek_cache_offset,
            file.seek_cache_cluster,
            file.flags.sync,
        )
    };

    let backend = match fs_id {
        3 => {
            let driver = state
                .exfat_fs
                .as_ref()
                .map(Arc::clone)
                .ok_or(FsError::IoError)?;
            DetachedWriteBackend::ExFat(driver)
        }
        6 => {
            let driver = state
                .mounted_exfat_handle_for_path(&path)
                .ok_or(FsError::IoError)?;
            DetachedWriteBackend::ExFat(driver)
        }
        8 => {
            let driver = state
                .corefs_handle_for_path(&path)
                .ok_or(FsError::IoError)?;
            DetachedWriteBackend::CoreFs(driver)
        }
        id @ (esp::ID | esp::UPDATE_ID) => DetachedWriteBackend::Esp(esp::handle(state, id, &path)?),
        _ => return Ok(DetachedWritePrep::Unsupported),
    };

    let file = state
        .open_files
        .get_mut(slot_id as usize)
        .and_then(|e| e.as_mut())
        .ok_or(FsError::BadFd)?;
    if file.fs_id != fs_id || file.inode != inode || file.path != path || (offset.is_none() && file.position != position)
    {
        return Err(FsError::BadFd);
    }
    if offset.is_some() {
        // These never move the shared seek cursor. Mapped ones cannot extend
        // the file either.
        if !matches!(fs_id, 3 | 6 | 8) {
            return Ok(DetachedWritePrep::Unsupported);
        }
        if !extend && position.saturating_add(len as u64) > size {
            return Err(FsError::IoError);
        }
    } else {
        file.position = position.saturating_add(len as u64);
        file.readahead.reset(file.position);
    }

    let seek_hint = if seek_cache_cluster >= 2 && seek_cache_offset <= position {
        Some((seek_cache_offset, seek_cache_cluster))
    } else {
        None
    };

    Ok(DetachedWritePrep::Ready(DetachedWrite {
        positioned: offset.is_some(),
        backend,
        fs_id,
        inode,
        old_inode: inode,
        old_size: size,
        position,
        reserved: len,
        path,
        parent_cluster,
        seek_hint,
        sync_write,
    }))
}

impl DetachedWrite {
    /// Whole sectors within the file keep its size and clusters, so that
    /// several of these writes can go on at once.
    fn overwrites(&self) -> bool {
        matches!(self.backend, DetachedWriteBackend::ExFat(_))
            && self.position % 512 == 0
            && self.reserved % 512 == 0
            && self.reserved as u64 <= self.old_size.saturating_sub(self.position)
    }
}

/// Write to a file that was removed after the write began. Its content goes on
/// in memory if a Linux program removed it. This needs the VFS, but no gate and
/// no slot, so it is safe to wait for that here.
fn write_removed(slot: FileDescriptor, buf: &[u8], offset: Option<u64>) -> Result<usize, FsError> {
    #[cfg(target_arch = "x86_64")]
    {
        shm::leaving(slot);
        if let Some(result) = shm::io(slot, offset, buf.as_ptr() as *mut u8, buf.len(), true) { return result; }
    }
    let _ = (slot, buf, offset);
    Err(FsError::BadFd)
}

/// Everything from reading the size to publishing the new one is one step.
fn write_detached(slot: FileDescriptor, buf: &[u8], offset: Option<u64>, extend: bool) -> Result<DetachedWritten, FsError> {
    let mut gate = extent::gate_of(slot)?;
    let plan = match prepare_detached_write(slot, buf.len(), offset, extend)? {
        DetachedWritePrep::Empty => return Ok(DetachedWritten::Bytes(0)),
        DetachedWritePrep::Unsupported => return Ok(DetachedWritten::Unsupported),
        DetachedWritePrep::Peer(peer) => return Ok(DetachedWritten::Peer(peer)),
        DetachedWritePrep::Removed => {
            drop(gate);
            return write_removed(slot, buf, offset).map(DetachedWritten::Bytes);
        }
        DetachedWritePrep::Ready(plan) => plan,
    };
    let mut place = None;
    if let Some(held) = &gate {
        if plan.overwrites() {
            place = held.overwrite();
        } else {
            held.settle_overwriters();
        }
    }
    if place.is_some() {
        gate = None;
    }
    #[cfg(feature = "kunit")]
    extent_test::pause();
    let result = execute_detached_write(&plan, buf);
    let written = finish_detached_write(slot, &plan, result);
    // Bringing the directory entry up to date takes the gate again.
    drop((place, gate));
    let written = written?;
    if matches!(plan.backend, DetachedWriteBackend::ExFat(_)) {
        if plan.sync_write {
            sync_exfat_commit(slot)?;
        } else {
            maybe_flush_exfat_metadata_periodic();
        }
    }
    Ok(DetachedWritten::Bytes(written))
}

fn execute_detached_write(
    plan: &DetachedWrite,
    buf: &[u8],
) -> Result<DetachedWriteResult, FsError> {
    match &plan.backend {
        DetachedWriteBackend::Esp(driver) => {
            let rel = esp::relative(&plan.path)?;
            let inode = driver.lock().append(rel, plan.inode, plan.position, buf)?;
            Ok(DetachedWriteResult::Esp { inode })
        }
        DetachedWriteBackend::CoreFs(driver) => {
            let bytes_written = Filesystem::write(driver.as_ref(), plan.inode, plan.position, buf)?;
            Ok(DetachedWriteResult::CoreFs { bytes_written })
        }
        DetachedWriteBackend::ExFat(driver) => {
            if plan.overwrites() {
                // Discover just the overwritten clusters outside the global VFS
                // lock. Keep the final cluster as a hint for sequential writes.
                let write_plan = driver.lock_inner().get_file_read_plan_range(
                    plan.old_inode, plan.old_size, plan.position, buf.len(), plan.seek_hint,
                );
                #[cfg(feature = "kunit")]
                extent_test::planned();
                let result = write_plan.execute_write_range(plan.position, buf);
                driver.lock_inner().invalidate_overwrite(&write_plan);
                result?;
                return Ok(DetachedWriteResult::ExFat(DetachedExFatWriteResult {
                    new_cluster: plan.old_inode,
                    new_size: plan.old_size,
                    hint_offset: write_plan.hint_offset,
                    hint_cluster: write_plan.hint_cluster,
                }));
            }
            let mut exfat = driver.lock_inner();
            let (new_cluster, new_size, hint_offset, hint_cluster) = exfat.write_file_with_hint(
                plan.old_inode,
                plan.position,
                buf,
                plan.old_size,
                plan.seek_hint,
            )?;
            Ok(DetachedWriteResult::ExFat(DetachedExFatWriteResult {
                new_cluster,
                new_size,
                hint_offset,
                hint_cluster,
            }))
        }
    }
}

fn finish_detached_write(
    slot_id: FileDescriptor,
    plan: &DetachedWrite,
    result: Result<DetachedWriteResult, FsError>,
) -> Result<usize, FsError> {
    let result = match result {
        Ok(result) => result,
        Err(err) => {
            rollback_detached_write(slot_id, plan, plan.reserved);
            return Err(err);
        }
    };

    match result {
        DetachedWriteResult::Esp { inode } => {
            let mut vfs = vfs_lock();
            let file = vfs
                .as_mut()
                .and_then(|s| s.open_files.get_mut(slot_id as usize))
                .and_then(Option::as_mut)
                .ok_or(FsError::BadFd)?;
            if file.fs_id != plan.fs_id || file.inode != plan.inode || file.path != plan.path {
                return Err(FsError::BadFd);
            }
            file.size = plan.position + plan.reserved as u64;
            file.inode = inode;
            Ok(plan.reserved)
        }
        DetachedWriteResult::CoreFs { bytes_written } => {
            let unread = plan.reserved.saturating_sub(bytes_written);
            if unread > 0 {
                rollback_detached_write(slot_id, plan, unread);
            }
            {
                let mut vfs = vfs_lock();
                let state = vfs.as_mut().ok_or(FsError::IoError)?;
                let file = state
                    .open_files
                    .get_mut(slot_id as usize)
                    .and_then(|e| e.as_mut())
                    .ok_or(FsError::BadFd)?;
                if file.fs_id != plan.fs_id || file.inode != plan.inode || file.path != plan.path {
                    return Err(FsError::BadFd);
                }
                let written_end = plan.position.saturating_add(bytes_written as u64);
                file.size = core::cmp::max(file.size, core::cmp::max(plan.old_size, written_end));
            }
            if plan.sync_write {
                if let DetachedWriteBackend::CoreFs(driver) = &plan.backend {
                    driver.flush()?;
                }
            }
            Ok(bytes_written)
        }
        DetachedWriteResult::ExFat(exfat_result) => {
            finish_detached_exfat_write(slot_id, plan, exfat_result)
        }
    }
}

fn finish_detached_exfat_write(
    slot_id: FileDescriptor,
    plan: &DetachedWrite,
    result: DetachedExFatWriteResult,
) -> Result<usize, FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let file = state
        .open_files
        .get_mut(slot_id as usize)
        .and_then(|e| e.as_mut())
        .ok_or(FsError::BadFd)?;
    if file.fs_id != plan.fs_id
        || !open_path_matches_after_exfat_rename(file, &plan.path, plan.old_inode)
    {
        return Err(FsError::BadFd);
    }
    if plan.overwrites() {
        // Without the gate, others may have changed the file meanwhile.
        if file.inode == plan.old_inode && file.size >= plan.old_size {
            file.seek_cache_offset = result.hint_offset;
            file.seek_cache_cluster = result.hint_cluster;
        }
        return Ok(plan.reserved);
    }
    file.inode = result.new_cluster;
    file.size = result.new_size;
    file.seek_cache_offset = result.hint_offset;
    file.seek_cache_cluster = result.hint_cluster;
    if result.new_cluster != plan.old_inode || result.new_size != plan.old_size {
        file.entry_dirty = true;
        extent::publish(state, slot_id as usize, plan.old_inode);
    }
    Ok(plan.reserved)
}

fn snapshot_exfat_append_flush(
    state: &VfsState,
    slot_id: usize,
    mut data: Vec<u8>,
) -> Result<Option<PendingExFatAppendFlush>, FsError> {
    let file = state
        .open_files
        .get(slot_id)
        .and_then(|e| e.as_ref())
        .ok_or(FsError::BadFd)?;
    if file.append_buffer.is_empty() {
        return Ok(None);
    }
    let backend = match file.fs_id {
        3 => {
            let driver = state
                .exfat_fs
                .as_ref()
                .map(Arc::clone)
                .ok_or(FsError::IoError)?;
            DetachedWriteBackend::ExFat(driver)
        }
        6 => {
            let driver = state
                .mounted_exfat_handle_for_path(&file.path)
                .ok_or(FsError::IoError)?;
            DetachedWriteBackend::ExFat(driver)
        }
        _ => return Ok(None),
    };
    let seek_hint =
        if file.seek_cache_cluster >= 2 && file.seek_cache_offset <= file.append_buffer_offset {
            Some((file.seek_cache_offset, file.seek_cache_cluster))
        } else {
            None
        };
    if file.append_buffer.len() > data.capacity() {
        return Err(FsError::Busy);
    }
    data.extend_from_slice(&file.append_buffer);
    Ok(Some(PendingExFatAppendFlush {
        backend,
        fs_id: file.fs_id,
        path: file.path.clone(),
        old_inode: file.inode,
        old_size: file.append_buffer_offset,
        offset: file.append_buffer_offset,
        seek_hint,
        data,
    }))
}

fn execute_exfat_append_flush(
    pending: &PendingExFatAppendFlush,
) -> Result<DetachedExFatWriteResult, FsError> {
    match &pending.backend {
        DetachedWriteBackend::ExFat(driver) => {
            let mut exfat = driver.lock_inner();
            let (new_cluster, new_size, hint_offset, hint_cluster) = exfat.write_file_with_hint(
                pending.old_inode,
                pending.offset,
                &pending.data,
                pending.old_size,
                pending.seek_hint,
            )?;
            Ok(DetachedExFatWriteResult {
                new_cluster,
                new_size,
                hint_offset,
                hint_cluster,
            })
        }
        DetachedWriteBackend::CoreFs(_) | DetachedWriteBackend::Esp(_) => Err(FsError::IoError),
    }
}

fn finish_exfat_append_flush(
    slot_id: FileDescriptor,
    pending: &PendingExFatAppendFlush,
    result: DetachedExFatWriteResult,
) -> Result<(), FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let file = state
        .open_files
        .get_mut(slot_id as usize)
        .and_then(|e| e.as_mut())
        .ok_or(FsError::BadFd)?;
    if file.fs_id != pending.fs_id
        || !open_path_matches_after_exfat_rename(file, &pending.path, pending.old_inode)
        || file.append_buffer_offset != pending.offset
        || file.append_buffer.len() != pending.data.len()
    {
        return Err(FsError::BadFd);
    }
    file.inode = result.new_cluster;
    file.size = core::cmp::max(file.size, result.new_size);
    file.seek_cache_offset = result.hint_offset;
    file.seek_cache_cluster = result.hint_cluster;
    if result.new_cluster != pending.old_inode || result.new_size != pending.old_size {
        file.entry_dirty = true;
    }
    file.append_buffer.clear();
    file.append_buffer_offset = file.size;
    extent::publish(state, slot_id as usize, pending.old_inode);
    Ok(())
}

// Reuse the metadata lock on a clean slot. Keep writer-before-VFS lock
// ordering and release the global lock before flushing buffered data.
fn lock_after_append(slot_id: FileDescriptor, writer: &SlotWriter) -> Result<VfsLockGuard, FsError> {
    let vfs = vfs_lock();
    let file = vfs.as_ref().ok_or(FsError::IoError)?.open_files
        .get(slot_id as usize).and_then(Option::as_ref).ok_or(FsError::BadFd)?;
    if file.append_buffer.is_empty() {
        return Ok(vfs);
    }
    drop(vfs);
    flush_exfat_append_locked(slot_id, writer)?;
    Ok(vfs_lock())
}

fn flush_exfat_append_buffer(slot_id: FileDescriptor) -> Result<(), FsError> {
    let writer = slot_writer(slot_id)?;
    flush_exfat_append_locked(slot_id, &writer)
}

fn flush_exfat_append_locked(
    slot_id: FileDescriptor,
    _writer: &SlotWriter,
) -> Result<(), FsError> {
    // The slot writer stays held across both snapshots. Keep the
    // authoritative buffer intact until the disk write succeeds.
    let bytes = {
        let vfs = vfs_lock();
        vfs.as_ref().ok_or(FsError::IoError)?.open_files
            .get(slot_id as usize).and_then(Option::as_ref)
            .ok_or(FsError::BadFd)?.append_buffer.len()
    };
    if bytes == 0 {
        return Ok(());
    }
    // A snapshot can span 256 KiB. Allocate the backing storage
    // without holding the global metadata mutex.
    let mut data = Vec::new();
    data.try_reserve_exact(bytes).map_err(|_| FsError::NoSpace)?;
    let gate = extent::gate_of(slot_id)?;
    if let Some(gate) = &gate { gate.settle_overwriters(); }
    let pending = {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        if extent::removed(state, slot_id) {
            // There is no place for this data any more.
            if let Some(Some(file)) = state.open_files.get_mut(slot_id as usize) { file.append_buffer.clear(); }
            return Ok(());
        }
        snapshot_exfat_append_flush(state, slot_id as usize, data)?
    };
    let Some(pending) = pending else {
        return Ok(());
    };
    #[cfg(feature = "kunit")]
    extent_test::pause();
    let result = execute_exfat_append_flush(&pending)?;
    finish_exfat_append_flush(slot_id, &pending, result)
}

/// What still fits into a partly filled append buffer, if `len` is more.
/// Data of O_APPEND writers stays in one piece, others append to that file too.
fn append_room(slot_id: FileDescriptor, len: usize) -> Option<usize> {
    let vfs = vfs_lock();
    let file = vfs.as_ref()?.open_files.get(slot_id as usize)?.as_ref()?;
    let used = file.append_buffer.len();
    if used == 0 || file.flags.append {
        return None;
    }
    let room = append_limit(file.append_buffer_offset).checked_sub(used)?;
    (room != 0 && room < len && len - room <= EXFAT_APPEND_BUFFER_MAX / 2).then_some(room)
}

fn prepare_exfat_append_buffer_write(
    slot_id: FileDescriptor,
    buf: &[u8],
    writer: &SlotWriter,
) -> Result<ExFatAppendBufferWrite, FsError> {
    if buf.is_empty() {
        return Ok(ExFatAppendBufferWrite::NotApplicable);
    }

    // The slot writer serializes this descriptor across the allocation.
    // Recheck position and extent after reacquiring VFS (a peer can grow EOF).
    let mut spare = Vec::new();
    // The end of the file must stay the same until the data is in the buffer.
    let gate = extent::gate_to_append(slot_id)?;
    let flush_after = loop {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        if gate.is_some() && !extent::may_buffer(state, slot_id) || extent::removed(state, slot_id) {
            return Ok(ExFatAppendBufferWrite::NotApplicable);
        }
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        let is_exfat_append = (file.fs_id == 3 || file.fs_id == 6)
            && file.flags.write
            && !file.flags.sync
            && file.file_type != FileType::Directory
            && file.position == file.size;
        let limit = append_limit(if file.append_buffer.is_empty() {
            file.position
        } else {
            file.append_buffer_offset
        });
        let append_buffer_would_fit = file.append_buffer.len().saturating_add(buf.len()) <= limit;
        let can_append_existing = !file.append_buffer.is_empty()
            && is_exfat_append
            && file.append_buffer_offset + file.append_buffer.len() as u64 == file.position
            && append_buffer_would_fit;
        if !file.append_buffer.is_empty() && !can_append_existing {
            return Ok(ExFatAppendBufferWrite::NeedsFlush);
        }
        if !(file.fs_id == 3 || file.fs_id == 6)
            || !file.flags.write
            || file.flags.sync
            || file.file_type == FileType::Directory
            || file.position != file.size
            || buf.len() > EXFAT_APPEND_BUFFER_MAX
            || (!file.append_buffer.is_empty()
                && file.append_buffer_offset + file.append_buffer.len() as u64 != file.position)
            || !append_buffer_would_fit
        {
            return Ok(ExFatAppendBufferWrite::NotApplicable);
        }
        let required = file.append_buffer.len() + buf.len();
        if file.append_buffer.capacity() < required {
            if spare.capacity() < required {
                let capacity = required.max(8).next_power_of_two();
                drop(vfs);
                spare.try_reserve_exact(capacity).map_err(|_| FsError::NoSpace)?;
                continue;
            }
            spare.extend_from_slice(&file.append_buffer);
            core::mem::swap(&mut file.append_buffer, &mut spare);
        }
        if file.append_buffer.is_empty() {
            state.pending_exfat.mark(slot_id as usize);
            file.append_buffer_offset = file.position;
        }
        file.append_buffer.extend_from_slice(buf);
        file.position = file.position.saturating_add(buf.len() as u64);
        file.size = file.size.max(file.position);
        file.readahead.reset(file.position);
        break file.append_buffer.len() >= limit;
    };
    drop(gate);
    // Free the replaced allocation outside VFS, before allocating a flush snapshot.
    drop(spare);

    if flush_after {
        flush_exfat_append_locked(slot_id, writer)?;
    }
    Ok(ExFatAppendBufferWrite::Buffered(buf.len()))
}

fn rollback_detached_write(slot_id: FileDescriptor, plan: &DetachedWrite, amount: usize) {
    if plan.positioned || amount == 0 {
        return;
    }

    let mut vfs = vfs_lock();
    let Some(state) = vfs.as_mut() else {
        return;
    };
    let Some(Some(file)) = state.open_files.get_mut(slot_id as usize) else {
        return;
    };
    if file.fs_id != plan.fs_id
        || !open_path_matches_after_exfat_rename(file, &plan.path, plan.old_inode)
    {
        return;
    }
    file.position = file.position.saturating_sub(amount as u64);
    file.readahead.reset(file.position);
}

fn maybe_flush_exfat_metadata_periodic() {
    let wc = WRITE_COUNTER.fetch_add(1, Ordering::Relaxed);
    if wc % FLUSH_INTERVAL != FLUSH_INTERVAL - 1 {
        return;
    }

    // As in sync_all_inner, retain the drivers, not the global metadata
    // mutex, while waiting for the filesystem and writing FAT/bitmap sectors.
    let (root, mounted) = {
        let vfs = vfs_lock();
        let Some(state) = vfs.as_ref() else { return };
        let mounted: Vec<_> = state.mounted_exfat.iter()
            .map(|(_, driver)| Arc::clone(driver)).collect();
        (state.exfat_fs.clone(), mounted)
    };
    for driver in root.into_iter().chain(mounted) {
        let mut exfat = driver.lock_inner();
        if exfat.metadata_dirty {
            let _ = exfat.flush_metadata();
        }
    }
}

/// Read bytes from an open file into `buf`. `slot_id` is the global open_files index.
/// Returns the number of bytes read (0 at EOF).
pub fn read(slot_id: FileDescriptor, buf: &mut [u8]) -> Result<usize, FsError> {
    let n = read_disk(slot_id, buf)?;
    #[cfg(target_arch = "x86_64")]
    file_pages::read(slot_id, None, &mut buf[..n]);
    Ok(n)
}

fn read_disk(slot_id: FileDescriptor, buf: &mut [u8]) -> Result<usize, FsError> {
    let mut attempts = 0;
    loop {
        match try_read_disk(slot_id, buf) {
            Err(FsError::Busy) => crate::task::scheduler::contention_backoff(&mut attempts),
            result => return result,
        }
    }
}

/// `Busy`: the file was replaced or changed meanwhile, start again.
fn try_read_disk(slot_id: FileDescriptor, buf: &mut [u8]) -> Result<usize, FsError> {
    #[cfg(target_arch = "x86_64")]
    let before = shm::leaving(slot_id);
    if let Some(file) = tmpfs::get(slot_id) { return file.read(None, buf); }
    #[cfg(target_arch = "x86_64")]
    if let Some(result) = shm::io(slot_id, None, buf.as_mut_ptr(), buf.len(), false) { return result; }
    match prepare_detached_read(slot_id, buf.len())? {
        DetachedReadPrep::Eof => return Ok(0),
        DetachedReadPrep::Changed => return Err(FsError::Busy),
        DetachedReadPrep::Ready(plan) => {
            let result = execute_detached_read(&plan, buf);
            #[cfg(target_arch = "x86_64")]
            if shm::leaving(slot_id) != before {
                rollback_detached_read(slot_id, &plan, plan.reserved);
                return Err(FsError::Busy);
            }
            return finish_detached_read(slot_id, &plan, result);
        }
        #[cfg(target_arch = "x86_64")]
        DetachedReadPrep::Unsupported if shm::leaving(slot_id) != before => return Err(FsError::Busy),
        DetachedReadPrep::Unsupported => {}
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // Direct index lookup
    let file = state
        .open_files
        .get_mut(slot_id as usize)
        .and_then(|e| e.as_mut())
        .ok_or(FsError::BadFd)?;

    // --- DevFs file ---
    if file.fs_id == 1 {
        let name = dev_name(&file.path);
        let devfs = state.devfs.as_ref().ok_or(FsError::IoError)?;
        return devfs.read(name, buf).ok_or(FsError::IoError);
    }

    // --- Mounted exFAT file ---
    if file.fs_id == 6 {
        if file.position >= file.size {
            return Ok(0);
        }
        let remaining = (file.size - file.position) as usize;
        let to_read = buf.len().min(remaining);
        let file_path = file.path.clone();
        let file_inode = file.inode;
        let file_position = file.position;
        let exfat = state
            .mounted_exfat
            .iter()
            .find(|(p, _)| on_volume(&file_path, p.as_str()))
            .map(|(_, fs)| fs)
            .ok_or(FsError::IoError)?;
        let exfat = exfat.lock_inner();
        let bytes_read = exfat.read_file(file_inode, file_position, &mut buf[..to_read])?;
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += bytes_read as u64;
        return Ok(bytes_read);
    }

    // --- OverlayFS file (RAM + ISO 9660) ---
    if file.fs_id == 7 {
        if file.position >= file.size {
            return Ok(0);
        }
        let remaining = (file.size - file.position) as usize;
        let to_read = buf.len().min(remaining);
        let file_inode = file.inode;
        let file_position = file.position;
        let file_size = file.size;
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_ref().ok_or(FsError::IoError)?;
        let bytes_read = overlay.read_file(
            iso,
            file_inode,
            file_position,
            &mut buf[..to_read],
            file_size,
        )?;
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += bytes_read as u64;
        return Ok(bytes_read);
    }

    // --- ISO 9660 file ---
    if file.fs_id == 2 {
        if file.position >= file.size {
            return Ok(0);
        }
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        // ISO 9660 on-disk sizes are 32-bit — position/size came from the ISO
        // lookup, so these casts are lossless.
        let bytes_read = iso.read_file(file.inode, file.position as u32, buf, file.size as u32)?;
        file.position += bytes_read as u64;
        return Ok(bytes_read);
    }

    // --- NTFS file (read-only) ---
    if file.fs_id == 4 {
        if file.position >= file.size {
            return Ok(0);
        }
        let remaining = (file.size - file.position) as usize;
        let to_read = buf.len().min(remaining);
        let ntfs_drv = state.ntfs_fs.as_ref().ok_or(FsError::IoError)?;
        let ntfs_guard = ntfs_drv.lock_inner();
        let ntfs = &*ntfs_guard;
        let bytes_read = ntfs.read_file(file.inode, file.position, &mut buf[..to_read])?;
        file.position += bytes_read as u64;
        return Ok(bytes_read);
    }

    // --- CoreFS file ---
    if file.fs_id == 8 {
        if file.position >= file.size {
            return Ok(0);
        }
        let remaining = (file.size - file.position) as usize;
        let to_read = buf.len().min(remaining);
        let file_inode = file.inode;
        let file_position = file.position;
        let file_path = file.path.clone();
        let driver = state.corefs_for_path(&file_path).ok_or(FsError::IoError)?;
        let bytes_read = Filesystem::read(driver, file_inode, file_position, &mut buf[..to_read])?;
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += bytes_read as u64;
        return Ok(bytes_read);
    }

    // --- FUSE file ---
    if file.fs_id == 9 {
        if file.position >= file.size {
            return Ok(0);
        }
        let remaining = (file.size - file.position) as usize;
        let to_read = buf.len().min(remaining);
        let (sid, session) = fuse_session_of(file)?;
        let inode_u64 =
            crate::fs::fuse::inode_map::to_u64(sid, file.inode).ok_or(FsError::IoError)?;
        let fh = fuse_fh_of(file);
        let req = fuse_proto::Request::Read {
            ino: inode_u64,
            fh,
            offset: file.position,
            size: to_read as u32,
        };
        let reply = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
        let data = match reply {
            fuse_proto::Reply::Read { data } => data,
            _ => return Err(FsError::IoError),
        };
        let n = core::cmp::min(data.len(), buf.len());
        buf[..n].copy_from_slice(&data[..n]);
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += n as u64;
        return Ok(n);
    }

    // --- SMB file (network) ---
    if file.fs_id == 5 {
        if file.position >= file.size {
            return Ok(0);
        }
        let remaining = (file.size - file.position) as usize;
        let to_read = buf.len().min(remaining);
        let file_inode = file.inode;
        let file_position = file.position;
        let file_path = file.path.clone();
        let smb = state
            .smbfs
            .iter_mut()
            .find(|(p, _)| on_volume(&file_path, p.as_str()))
            .map(|(_, s)| s)
            .ok_or(FsError::IoError)?;
        let bytes_read = smb.read_file(file_inode, file_position, &mut buf[..to_read])?;
        // Re-borrow file after mutable smb use
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += bytes_read as u64;
        return Ok(bytes_read);
    }

    // --- exFAT / FAT file ---
    if file.position >= file.size {
        return Ok(0); // EOF
    }

    let remaining = (file.size - file.position) as usize;
    let to_read = buf.len().min(remaining);

    let bytes_read = if file.fs_id == 3 {
        let exfat_drv = state.exfat_fs.as_ref().ok_or(FsError::IoError)?;
        let exfat_guard = exfat_drv.lock_inner();
        let exfat = &*exfat_guard;
        exfat.read_file(file.inode, file.position, &mut buf[..to_read])?
    } else if let Some(fat_drv) = state.fat_fs.as_ref() {
        let fat_guard = fat_drv.lock_inner();
        let fat = &*fat_guard;
        // FAT on-disk sizes are 32-bit — position < size <= u32::MAX here.
        fat.read_file(file.inode, file.position as u32, &mut buf[..to_read])?
    } else {
        return Err(FsError::IoError);
    };

    file.position += bytes_read as u64;
    Ok(bytes_read)
}

/// Read bytes from an open file at a fixed offset without changing its seek position.
pub fn read_at(slot_id: FileDescriptor, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
    let n = read_disk_at(slot_id, offset, buf)?;
    #[cfg(target_arch = "x86_64")]
    file_pages::read(slot_id, Some(offset), &mut buf[..n]);
    Ok(n)
}

fn read_disk_at(slot_id: FileDescriptor, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
    let mut attempts = 0;
    loop {
        #[cfg(target_arch = "x86_64")]
        let before = shm::leaving(slot_id);
        let result = try_read_disk_at(slot_id, offset, buf);
        #[cfg(target_arch = "x86_64")]
        let same = shm::leaving(slot_id) == before;
        #[cfg(not(target_arch = "x86_64"))]
        let same = true;
        if same && !matches!(result, Err(FsError::Busy)) {
            return result;
        }
        crate::task::scheduler::contention_backoff(&mut attempts);
    }
}

fn try_read_disk_at(slot_id: FileDescriptor, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
    if let Some(file) = tmpfs::get(slot_id) { return file.read(Some(offset), buf); }
    #[cfg(target_arch = "x86_64")]
    if let Some(result) = shm::io(slot_id, Some(offset), buf.as_mut_ptr(), buf.len(), false) { return result; }
    if buf.is_empty() {
        return Ok(0);
    }
    let vfs = positional_read_lock(slot_id)?;
    // Executable images on live installer media are pinned by a VFS
    // handle and loaded with positional I/O. ISO9660 and its writable
    // overlay do not produce detached exFAT/CoreFS read plans. Use their
    // normal read dispatch under the VFS lock without moving f_pos.
    {
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        let file = state.open_files[slot_id as usize].as_ref().ok_or(FsError::BadFd)?;
        if matches!(file.fs_id, 2 | 7) {
            if offset >= file.size {
                return Ok(0);
            }
            let len = buf.len().min((file.size - offset).min(usize::MAX as u64) as usize);
            let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
            if file.fs_id == 7 {
                let overlay = state.overlay_fs.as_ref().ok_or(FsError::IoError)?;
                return overlay.read_file(iso, file.inode, offset, &mut buf[..len], file.size);
            }
            return iso.read_file(file.inode, offset as u32, &mut buf[..len], file.size as u32);
        }
    }
    // A small positional read on the root exFAT volume needs no cursor
    // reservation or rollback. Use a self-contained plan, without copying
    // a path or taking a driver reference for every single page.
    #[cfg(target_arch = "x86_64")]
    if buf.len() <= 4096 {
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        let file = state.open_files[slot_id as usize].as_ref().ok_or(FsError::BadFd)?;
        if file.fs_id == 3 {
            if offset >= file.size {
                return Ok(0);
            }
            let driver = state.exfat_fs.as_ref().ok_or(FsError::IoError)?;
            let len = buf.len().min((file.size - offset) as usize);
            let hint = (file.seek_cache_cluster >= 2 && file.seek_cache_offset <= offset)
                .then_some((file.seek_cache_offset, file.seek_cache_cluster));
            if let Some(plan) = driver.try_inline_read_plan(file.inode, file.size, offset, len, hint) {
                drop(vfs);
                return plan.read_at(offset, &mut buf[..len]);
            }
        }
    }
    match prepare_detached_read_at(vfs, slot_id, offset, buf.len())? {
        DetachedReadPrep::Eof => Ok(0),
        DetachedReadPrep::Ready(plan) => {
            #[cfg(target_arch = "x86_64")]
            let n = match &plan.exfat_plan {
                Some(exfat) => exfat.read_at(plan.position, &mut buf[..plan.reserved])?,
                None => execute_detached_read(&plan, buf)?,
            };
            #[cfg(not(target_arch = "x86_64"))]
            let n = execute_detached_read(&plan, buf)?;
            if n == plan.reserved {
                if let Some(hint) = plan.exfat_read_hint {
                    update_detached_read_hint(slot_id, &plan, hint);
                }
            }
            Ok(n)
        }
        DetachedReadPrep::Changed => Err(FsError::Busy),
        DetachedReadPrep::Unsupported => Err(FsError::NotSupported),
    }
}

/// Write bytes from `buf` to an open file. `slot_id` is the global open_files index.
/// Returns the number of bytes written.
/// O_APPEND: reposition the handle to the CURRENT end of file before the
/// write. POSIX requires every append-mode write to land atomically at EOF —
/// the position set at open() time goes stale as soon as any other handle
/// (or this one) extends the file. The effective EOF accounts for the sizes
/// and unflushed append buffers of ALL open handles on the same path; the
/// whole adjustment runs under the VFS lock, making it atomic with respect
/// to every other write going through this VFS.
/// Returns a peer whose buffer has to be written first, see `write_back`.
fn seek_append_handle_to_eof(slot_id: FileDescriptor) -> Result<Option<FileDescriptor>, FsError> {
    let mut vfs = vfs_lock();
    let Some(state) = vfs.as_mut() else {
        return Ok(None);
    };
    let peer = ofd::unwritten_peer(state, slot_id);
    let (path, fs_id, own_size) = {
        let Some(Some(file)) = state.open_files.get(slot_id as usize) else {
            return Ok(None);
        };
        if !file.flags.append {
            return Ok(peer);
        }
        (file.path.clone(), file.fs_id, file.size)
    };
    let mut eof = own_size;
    for entry in state.open_files.iter().flatten() {
        if entry.fs_id == fs_id && entry.path == path {
            let buffered_end = entry
                .append_buffer_offset
                .saturating_add(entry.append_buffer.len() as u64);
            eof = eof.max(entry.size).max(buffered_end);
        }
    }
    if let Some(Some(file)) = state.open_files.get_mut(slot_id as usize) {
        if file.position != eof {
            file.position = eof;
            file.readahead.reset(eof);
        }
    }
    Ok(peer)
}

/// Persist an existing mapped range without seeking the open file.
#[cfg(target_arch = "x86_64")]
pub(crate) fn write_mapped(slot: FileDescriptor, offset: u64, buf: &[u8]) -> Result<usize, FsError> {
    let writer = slot_writer(slot)?;
    protected::descriptor(slot)?;
    flush_exfat_append_locked(slot, &writer)?;
    match write_detached(slot, buf, Some(offset), false)? {
        DetachedWritten::Bytes(written) => Ok(written),
        _ => Err(FsError::IoError),
    }
}

pub fn write(slot_id: FileDescriptor, buf: &[u8]) -> Result<usize, FsError> {
    let n = write_back(slot_id, buf)?;
    #[cfg(target_arch = "x86_64")]
    file_pages::written(slot_id, None, &buf[..n]);
    Ok(n)
}

/// Write without telling shared mappings of the file, for what comes from one.
pub(crate) fn write_back(slot_id: FileDescriptor, buf: &[u8]) -> Result<usize, FsError> {
    if let Some(file) = tmpfs::get(slot_id) { return file.write(None, buf); }
    #[cfg(target_arch = "x86_64")]
    if let Some(result) = shm::io(slot_id, None, buf.as_ptr() as *mut u8, buf.len(), true) { return result; }
    let mut writer = slot_writer(slot_id)?;
    protected::descriptor(slot_id)?;
    // Data that a peer still holds in its buffer was written before this.
    // Never wait for a peer while holding the own writer.
    for _ in 0..8 {
        let Some(peer) = seek_append_handle_to_eof(slot_id)? else { break };
        drop(writer);
        let flushed = flush_exfat_append_buffer(peer);
        writer = slot_writer(slot_id)?;
        if flushed.is_err() {
            break;
        }
    }
    #[cfg(feature = "kunit")]
    extent_test::pause();
    // Fill the buffer to its end first if the data does not fit.
    if let Some(room) = append_room(slot_id, buf.len()) {
        if let ExFatAppendBufferWrite::Buffered(first) =
            prepare_exfat_append_buffer_write(slot_id, &buf[..room], &writer)?
        {
            return Ok(match prepare_exfat_append_buffer_write(slot_id, &buf[room..], &writer) {
                Ok(ExFatAppendBufferWrite::Buffered(rest)) => first + rest,
                // A short write. The caller sees the error with the next one.
                _ => first,
            });
        }
    }
    match prepare_exfat_append_buffer_write(slot_id, buf, &writer)? {
        ExFatAppendBufferWrite::Buffered(buffered) => return Ok(buffered),
        ExFatAppendBufferWrite::NeedsFlush => {
            flush_exfat_append_locked(slot_id, &writer)?;
            if let ExFatAppendBufferWrite::Buffered(buffered) =
                prepare_exfat_append_buffer_write(slot_id, buf, &writer)?
            {
                return Ok(buffered);
            }
        }
        ExFatAppendBufferWrite::NotApplicable => {}
    }
    loop {
        match write_detached(slot_id, buf, None, true)? {
            DetachedWritten::Bytes(written) => return Ok(written),
            DetachedWritten::Unsupported => break,
            // Others can start to buffer until the gate is held.
            DetachedWritten::Peer(peer) => {
                drop(writer);
                match flush_exfat_append_buffer(peer) {
                    // It was closed meanwhile, which has written its data.
                    Ok(_) | Err(FsError::BadFd) => {}
                    Err(err) => return Err(err),
                }
                writer = slot_writer(slot_id)?;
            }
        }
    }

    drop(writer);
    write_attached(slot_id, buf, None)
}

/// Write at `offset`. The position of the file neither matters nor changes,
/// so several of these can go on at once through one description.
pub(crate) fn write_at(slot_id: FileDescriptor, offset: u64, buf: &[u8]) -> Result<usize, FsError> {
    // Like Linux, append no matter where the caller wants the data.
    if tmpfs::get(slot_id).is_none() && get_fd_flags(slot_id)?.append {
        let position = lseek(slot_id, 0, 1)?;
        let written = write(slot_id, buf);
        let _ = lseek(slot_id, position as i64, 0);
        return written;
    }
    let n = write_back_at(slot_id, offset, buf)?;
    #[cfg(target_arch = "x86_64")]
    file_pages::written(slot_id, Some(offset), &buf[..n]);
    Ok(n)
}

/// `write_at` for data that comes from a shared mapping of the file.
pub(crate) fn write_back_at(slot_id: FileDescriptor, offset: u64, buf: &[u8]) -> Result<usize, FsError> {
    if let Some(file) = tmpfs::get(slot_id) { return file.write(Some(offset), buf); }
    #[cfg(target_arch = "x86_64")]
    if let Some(result) = shm::io(slot_id, Some(offset), buf.as_ptr() as *mut u8, buf.len(), true) { return result; }
    // Data in a buffer, also in that of a peer, was written before this and
    // counts for the size of the file.
    let (writer, vfs) = ofd::lock_settled(slot_id)?;
    drop(vfs);
    protected::descriptor(slot_id)?;
    #[cfg(feature = "kunit")]
    extent_test::pause();
    match write_detached(slot_id, buf, Some(offset), true)? {
        DetachedWritten::Bytes(written) => Ok(written),
        DetachedWritten::Unsupported | DetachedWritten::Peer(_) => {
            drop(writer);
            write_attached(slot_id, buf, Some(offset))
        }
    }
}

/// Write through a file system that needs the VFS lock all the time.
fn write_attached(slot_id: FileDescriptor, buf: &[u8], offset: Option<u64>) -> Result<usize, FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let Some(offset) = offset else {
        let mut disks = Vec::new();
        let written = write_locked(state, slot_id, buf, &mut disks);
        drop(vfs);
        return finish_attached(written, &disks);
    };
    // Nobody else sees the other position while the lock is held.
    let file = state.open_files.get_mut(slot_id as usize).and_then(Option::as_mut).ok_or(FsError::BadFd)?;
    let position = core::mem::replace(&mut file.position, offset);
    let mut disks = Vec::new();
    let written = write_locked(state, slot_id, buf, &mut disks);
    if let Some(Some(file)) = state.open_files.get_mut(slot_id as usize) {
        file.position = position;
        file.readahead.reset(position);
    }
    drop(vfs);
    finish_attached(written, &disks)
}

fn finish_attached(written: Result<usize, FsError>, disks: &[u8]) -> Result<usize, FsError> {
    // Without a disk the second one would flush all of them.
    if !disks.is_empty() {
        flush_blockcache_for_disks(disks);
        flush_hardware_for_disks(disks);
    }
    let written = written?;
    maybe_flush_exfat_metadata_periodic();
    Ok(written)
}

fn write_locked(
    state: &mut VfsState,
    slot_id: FileDescriptor,
    buf: &[u8],
    disks: &mut Vec<u8>,
) -> Result<usize, FsError> {
    // Direct index lookup
    let file = state
        .open_files
        .get_mut(slot_id as usize)
        .and_then(|e| e.as_mut())
        .ok_or(FsError::BadFd)?;

    if !file.flags.write {
        return Err(FsError::PermissionDenied);
    }

    // --- DevFs file ---
    if file.fs_id == 1 {
        let name = dev_name(&file.path);
        let devfs = state.devfs.as_ref().ok_or(FsError::IoError)?;
        return devfs.write(name, buf).ok_or(FsError::IoError);
    }

    // --- NTFS is read-only ---
    if file.fs_id == 4 {
        return Err(FsError::PermissionDenied);
    }

    // --- OverlayFS file (copy-on-write to RAM) ---
    if file.fs_id == 7 {
        let old_inode = file.inode;
        let old_size = file.size;
        let position = file.position;
        let file_path = file.path.clone();
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_mut().ok_or(FsError::IoError)?;
        let (new_inode, new_size) =
            overlay.write_file(iso, old_inode, position, buf, old_size, &file_path)?;
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.inode = new_inode;
        file.size = new_size;
        file.position = position + buf.len() as u64;
        file.readahead.reset(file.position);
        return Ok(buf.len());
    }

    // --- Mounted exFAT file ---
    if file.fs_id == 6 {
        let old_inode = file.inode;
        let old_size = file.size;
        let position = file.position;
        let file_path = file.path.clone();
        let hint = if file.seek_cache_cluster >= 2 && file.seek_cache_offset <= position {
            Some((file.seek_cache_offset, file.seek_cache_cluster))
        } else {
            None
        };
        let sync_write = file.flags.sync;
        let exfat = state
            .mounted_exfat
            .iter_mut()
            .find(|(p, _)| on_volume(&file_path, p.as_str()))
            .map(|(_, fs)| fs)
            .ok_or(FsError::IoError)?;
        let mut exfat = exfat.lock_inner();
        let (new_cluster, new_size, hint_offset, hint_cluster) =
            exfat.write_file_with_hint(old_inode, position, buf, old_size, hint)?;
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.inode = new_cluster;
        file.size = new_size;
        file.position = position + buf.len() as u64;
        file.readahead.reset(file.position);
        file.seek_cache_offset = hint_offset;
        file.seek_cache_cluster = hint_cluster;
        if new_cluster != old_inode || new_size != old_size {
            file.entry_dirty = true;
        }
        drop(exfat);
        if new_cluster != old_inode || new_size != old_size { extent::publish(state, slot_id as usize, old_inode); }
        if sync_write {
            if let Some(disk_id) = commit_open_exfat_entry(state, slot_id as usize, true)? {
                queue_disk_flush(disks, disk_id);
            }
        }
        return Ok(buf.len());
    }

    // --- CoreFS file ---
    if file.fs_id == 8 {
        let file_inode = file.inode;
        let file_position = file.position;
        let sync_write = file.flags.sync;
        let file_path = file.path.clone();
        let driver = state.corefs_for_path(&file_path).ok_or(FsError::IoError)?;
        let bytes_written = Filesystem::write(driver, file_inode, file_position, buf)?;
        // Re-query the driver for the updated size — the write may have
        // extended the file beyond its previous end.
        let new_size = {
            let mount_rel = find_submount(&file_path, &state.mount_points)
                .map(|(_, rel, _)| String::from(rel))
                .unwrap_or_else(|| String::from("/"));
            let driver = state.corefs_for_path(&file_path).ok_or(FsError::IoError)?;
            let prev_size = state
                .open_files
                .get(slot_id as usize)
                .and_then(|e| e.as_ref())
                .map(|f| f.size)
                .unwrap_or(0);
            Filesystem::lookup(driver, &mount_rel)
                .map(|(_, _, s)| s)
                .unwrap_or(prev_size)
        };
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += bytes_written as u64;
        file.size = core::cmp::max(new_size, file.position);
        file.readahead.reset(file.position);
        if sync_write {
            let driver = state.corefs_for_path(&file_path).ok_or(FsError::IoError)?;
            driver.flush()?;
        }
        return Ok(bytes_written);
    }

    // --- FUSE file ---
    if file.fs_id == 9 {
        let (sid, session) = fuse_session_of(file)?;
        let inode_u64 =
            crate::fs::fuse::inode_map::to_u64(sid, file.inode).ok_or(FsError::IoError)?;
        let fh = fuse_fh_of(file);
        let req = fuse_proto::Request::Write {
            ino: inode_u64,
            fh,
            offset: file.position,
            data: buf.to_vec(),
        };
        let reply = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
        let written = match reply {
            fuse_proto::Reply::Write { written } => written as usize,
            _ => return Err(FsError::IoError),
        };
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += written as u64;
        if file.position > file.size {
            file.size = file.position;
        }
        file.readahead.reset(file.position);
        return Ok(written);
    }

    // --- SMB file (network) ---
    if file.fs_id == 5 {
        let file_inode = file.inode;
        let file_position = file.position;
        let file_path = file.path.clone();
        let smb = state
            .smbfs
            .iter_mut()
            .find(|(p, _)| on_volume(&file_path, p.as_str()))
            .map(|(_, s)| s)
            .ok_or(FsError::IoError)?;
        let bytes_written = smb.write_file(file_inode, file_position, buf)?;
        // Re-borrow file after mutable smb use
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.position += bytes_written as u64;
        if file.position > file.size {
            file.size = file.position;
        }
        file.readahead.reset(file.position);
        return Ok(bytes_written);
    }

    // --- exFAT / FAT file ---
    let old_inode = file.inode;
    let old_size = file.size;
    let position = file.position;
    let parent_cluster = file.parent_cluster;
    let fs_id = file.fs_id;

    // Extract filename from path for directory entry update
    let path_clone = file.path.clone();
    let filename = path_clone.rsplit('/').next().unwrap_or("");

    let hint = if file.seek_cache_cluster >= 2 && file.seek_cache_offset <= position {
        Some((file.seek_cache_offset, file.seek_cache_cluster))
    } else {
        None
    };
    let sync_write = file.flags.sync;

    if fs_id == 3 {
        let (new_cluster, new_size, hint_offset, hint_cluster) = {
            let exfat_drv = state.exfat_fs.as_ref().ok_or(FsError::IoError)?;
            let mut exfat = exfat_drv.lock_inner();
            exfat.write_file_with_hint(old_inode, position, buf, old_size, hint)?
        };
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.inode = new_cluster;
        file.size = new_size;
        file.position = position + buf.len() as u64;
        file.readahead.reset(file.position);
        file.seek_cache_offset = hint_offset;
        file.seek_cache_cluster = hint_cluster;
        if new_cluster != old_inode || new_size != old_size {
            file.entry_dirty = true;
            extent::publish(state, slot_id as usize, old_inode);
        }
        if sync_write {
            if let Some(disk_id) = commit_open_exfat_entry(state, slot_id as usize, true)? {
                queue_disk_flush(disks, disk_id);
            }
        }
    } else {
        let fat_drv = state.fat_fs.as_ref().ok_or(FsError::IoError)?;
        let mut fat_guard = fat_drv.lock_inner();
        let fat = &mut *fat_guard;
        // FAT on-disk file sizes are 32-bit (max 4 GiB) — reject writes that
        // would start beyond what the on-disk format can address.
        if position > u32::MAX as u64 || old_size > u32::MAX as u64 {
            return Err(FsError::NoSpace);
        }
        let (new_cluster, new_size) = fat.write_file(old_inode, position as u32, buf, old_size as u32)?;
        if new_cluster != old_inode || new_size as u64 != old_size {
            fat.update_entry(parent_cluster, filename, new_size, new_cluster)?;
        }
        let file = state
            .open_files
            .get_mut(slot_id as usize)
            .and_then(|e| e.as_mut())
            .ok_or(FsError::BadFd)?;
        file.inode = new_cluster;
        file.size = new_size as u64;
        file.position = position + buf.len() as u64;
        file.readahead.reset(file.position);
    }

    Ok(buf.len())
}

/// Read directory entries at a given path.
pub fn read_dir(path: &str) -> Result<Vec<DirEntry>, FsError> {
    confined::read(path)?;
    confinement::read(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.readdir(rel);
    }
    let path = route.backing(path)?;
    foreign::read(path)?;
    if let Some((drive, rest)) = fat_drive::volume(path) {
        return fat_drive::read_dir(&drive, rest);
    }
    if let Some((driver, rel)) = esp::volume(path) {
        return esp::read_dir(&driver, rel);
    }
    if let Some(plan) = prepare_detached_read_dir(path)? {
        return execute_detached_read_dir(plan);
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // --- /dev directory ---
    if path == "/dev" || path == "/dev/" {
        let devfs = state.devfs.as_ref().ok_or(FsError::NotFound)?;
        return Ok(devfs.list());
    }

    // --- /mnt listing ---
    if path == "/mnt" || path == "/mnt/" {
        let mut entries = Vec::new();
        for mp in &state.mount_points {
            if mp.path.starts_with("/mnt/") {
                let name = &mp.path[5..]; // strip "/mnt/"
                if !name.contains('/') && !name.is_empty() {
                    entries.push(DirEntry {
                        mtime: 0,
                        dos_attrs: 0,
                        name: String::from(name),
                        file_type: FileType::Directory,
                        size: 0,
                        is_symlink: false,
                        uid: 0,
                        gid: 0,
                        mode: 0xFFF,
                    });
                }
            }
        }
        return Ok(entries);
    }

    // --- Mount point path (e.g. /mnt/cdrom0/..., /mnt/share/...) ---
    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        match mnt_fs_type {
            FsType::Iso9660 => {
                if let Some(ref iso) = state.iso9660_fs {
                    let (lba, file_type, size) = iso.lookup(relative_path)?;
                    if file_type != FileType::Directory {
                        return Err(FsError::NotADirectory);
                    }
                    return iso.read_dir(lba, size);
                }
                return Err(FsError::NotFound);
            }
            FsType::Ntfs => {
                if let Some(ntfs_drv) = state.ntfs_fs.as_ref() {
                    let ntfs_guard = ntfs_drv.lock_inner();
                    let ntfs = &*ntfs_guard;
                    let (mft_rec, file_type, _size) = ntfs.lookup(relative_path)?;
                    if file_type != FileType::Directory {
                        return Err(FsError::NotADirectory);
                    }
                    return ntfs.read_dir(mft_rec as u64);
                }
                return Err(FsError::NotFound);
            }
            FsType::ExFat => {
                let mount_path_owned = String::from(mount_path);
                let exfat = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, fs)| fs)
                    .ok_or(FsError::IoError)?;
                let exfat = exfat.lock_inner();
                let (inode, file_type, _size) = exfat.lookup(relative_path)?;
                if file_type != FileType::Directory {
                    return Err(FsError::NotADirectory);
                }
                let (cluster, _) = crate::fs::exfat::decode_inode(inode);
                return exfat.read_dir(cluster);
            }
            FsType::Smb => {
                let mount_path_owned = String::from(mount_path);
                let smb = state
                    .smbfs
                    .iter_mut()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, s)| s)
                    .ok_or(FsError::IoError)?;
                let (inode, file_type, _size) = smb.lookup(relative_path)?;
                if file_type != FileType::Directory {
                    return Err(FsError::NotADirectory);
                }
                return smb.read_dir(inode);
            }
            FsType::CoreFs => {
                let driver = state
                    .corefs_for_mount(mount_path)
                    .ok_or(FsError::NotFound)?;
                let q = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                let (inode, file_type, _size) = Filesystem::lookup(driver, q)?;
                if file_type != FileType::Directory {
                    return Err(FsError::NotADirectory);
                }
                return Filesystem::readdir(driver, inode);
            }
            FsType::Fuse => {
                let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
                let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
                let (_attr, _vfs_u32, ino_u64) =
                    fuse_resolve_path(&session, session_id, relative_path)?;
                let req = fuse_proto::Request::Readdir {
                    ino: ino_u64,
                    offset: 0,
                };
                let reply = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
                let entries = match reply {
                    fuse_proto::Reply::Readdir(v) => v,
                    _ => return Err(FsError::IoError),
                };
                let mut out = Vec::with_capacity(entries.len());
                for e in entries {
                    out.push(DirEntry {
                        mtime: 0,
                        dos_attrs: 0,
                        name: e.name,
                        file_type: crate::fs::fuse::attr_kind_to_file_type(e.kind),
                        size: 0,
                        is_symlink: e.kind == 3,
                        uid: 0,
                        gid: 0,
                        mode: 0o755,
                    });
                }
                return Ok(out);
            }
            _ => {
                return Err(FsError::NotFound);
            }
        }
    }

    // --- exFAT path (primary, with symlink resolution) ---
    if let Some(exfat_drv) = state.exfat_fs.as_ref() {
        let exfat_guard = exfat_drv.lock_inner();
        let exfat = &*exfat_guard;
        let r = resolve_exfat_path(exfat, path, true)?;
        if r.file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let (cluster, _contiguous) = crate::fs::exfat::decode_inode(r.inode);
        let mut entries = exfat.read_dir(cluster)?;

        if path == "/" {
            add_virtual_root_entries(state, &mut entries);
        }
        return Ok(entries);
    }

    // --- NTFS path (read-only) ---
    if let Some(ntfs_drv) = state.ntfs_fs.as_ref() {
        let ntfs_guard = ntfs_drv.lock_inner();
        let ntfs = &*ntfs_guard;
        let (mft_rec, file_type, _size) = ntfs.lookup(path)?;
        if file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let mut entries = ntfs.read_dir(mft_rec as u64)?;
        if path == "/" {
            add_virtual_root_entries(state, &mut entries);
        }
        return Ok(entries);
    }

    // --- FAT16 path (fallback) ---
    if let Some(fat_drv) = state.fat_fs.as_ref() {
        let fat_guard = fat_drv.lock_inner();
        let fat = &*fat_guard;
        let (cluster, file_type, _size) = fat.lookup(path)?;
        if file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let mut entries = fat.read_dir(cluster)?;
        if path == "/" {
            add_virtual_root_entries(state, &mut entries);
        }
        return Ok(entries);
    }

    // --- CoreFS root path (Phase 6 generic dispatch) ---
    if let Some(driver) = state.corefs_driver.as_ref() {
        let driver = driver.as_ref();
        let q = if path.is_empty() { "/" } else { path };
        let (inode, file_type, _size) = Filesystem::lookup(driver, q)?;
        if file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let mut entries = Filesystem::readdir(driver, inode)?;
        if path == "/" {
            add_virtual_root_entries(state, &mut entries);
        }
        return Ok(entries);
    }

    // --- OverlayFS root (CD-ROM boot with writable RAM overlay) ---
    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_ref().ok_or(FsError::IoError)?;
        let mut entries = overlay.read_dir(iso, path)?;
        if path == "/" {
            add_virtual_root_entries(state, &mut entries);
        }
        return Ok(entries);
    }

    // --- ISO 9660 root fallback (CD-ROM boot without overlay, read-only) ---
    if let Some(ref iso) = state.iso9660_fs {
        let (lba, file_type, size) = iso.lookup(path)?;
        if file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let mut entries = iso.read_dir(lba, size)?;
        if path == "/" {
            add_virtual_root_entries(state, &mut entries);
        }
        return Ok(entries);
    }

    Err(FsError::NotFound)
}

/// Add virtual directory entries (dev, mnt) to root directory listing.
fn add_virtual_root_entries(state: &VfsState, entries: &mut Vec<DirEntry>) {
    add_virtual_root_entries_snapshot(
        state.devfs.is_some(),
        state
            .mount_points
            .iter()
            .any(|mp| mp.path.starts_with("/mnt/")),
        state.esp.is_some(),
        entries,
    );
}

fn add_virtual_root_entries_snapshot(
    add_dev: bool,
    add_mnt: bool,
    add_boot: bool,
    entries: &mut Vec<DirEntry>,
) {
    if add_boot && !entries.iter().any(|e| e.name == "boot") {
        entries.push(DirEntry {
            mtime: 0,
            dos_attrs: 0,
            name: String::from("boot"),
            file_type: FileType::Directory,
            size: 0,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0o755,
        });
    }
    if add_dev {
        entries.push(DirEntry {
            mtime: 0,
            dos_attrs: 0,
            name: String::from("dev"),
            file_type: FileType::Directory,
            size: 0,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0xFFF,
        });
    }
    if add_mnt {
        entries.push(DirEntry {
            mtime: 0,
            dos_attrs: 0,
            name: String::from("mnt"),
            file_type: FileType::Directory,
            size: 0,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0xFFF,
        });
    }
}

/// Read an entire file into a Vec<u8>.
///
/// exFAT directory traversal may read cold directory clusters and sleep
/// on storage. Keep an Arc to the selected volume while looking up the
/// path, so other filesystem operations can still acquire the VFS mutex.
pub fn read_file_to_vec(path: &str) -> Result<Vec<u8>, FsError> {
    confined::read(path)?;
    confinement::read(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.node(rel)?.read_all();
    }
    let path = route.backing(path)?;
    foreign::read(path)?;
    if let Some((drive, rest)) = fat_drive::volume(path) {
        return fat_drive::read_all(&drive, rest);
    }
    if let Some((driver, rel)) = esp::volume(path) {
        return esp::read_all(&driver, rel);
    }
    links::following(path, read_backing)
}

fn read_backing(path: &str) -> Result<Vec<u8>, FsError> {
    use crate::fs::exfat::ExFatReadPlan;
    use crate::fs::fat::FileReadPlan;
    use crate::fs::ntfs::NtfsReadPlan;

    enum ReadPlan {
        Fat(FileReadPlan),
        ExFat(ExFatReadPlan),
        Ntfs(NtfsReadPlan),
        CoreFs {
            driver: Arc<crate::fs::corefs::CoreFsDriver>,
            inode: u32,
            size: u64,
        },
    }

    // Device files are streaming — can't read to vec
    if is_dev_path(path) {
        return Err(FsError::PermissionDenied);
    }

    sync_open_exfat_path(path, false)?;

    // Try mount point path (e.g. /mnt/cdrom0/..., /mnt/share/...)
    {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        if let Some((mount_path, relative_path, mnt_fs_type)) =
            find_submount(path, &state.mount_points)
        {
            match mnt_fs_type {
                FsType::Iso9660 => {
                    if let Some(ref iso) = state.iso9660_fs {
                        return iso.read_file_to_vec(relative_path);
                    }
                    return Err(FsError::NotFound);
                }
                FsType::ExFat => {
                    let mount_path_owned = String::from(mount_path);
                    let exfat = state
                        .mounted_exfat
                        .iter()
                        .find(|(p, _)| *p == mount_path_owned)
                        .map(|(_, fs)| Arc::clone(fs))
                        .ok_or(FsError::IoError)?;
                    let relative_path = String::from(relative_path);
                    drop(vfs);
                    let exfat = exfat.lock_inner();
                    let r = resolve_exfat_path(&exfat, &relative_path, true)?;
                    let inode = r.inode;
                    let file_type = r.file_type;
                    let size = r.size;
                    if file_type == FileType::Directory {
                        return Err(FsError::IsADirectory);
                    }
                    let mut buf = alloc::vec![0u8; size as usize];
                    let n = exfat.read_file(inode, 0, &mut buf)?;
                    buf.truncate(n);
                    return Ok(buf);
                }
                FsType::Smb => {
                    let mount_path_owned = String::from(mount_path);
                    let smb = state
                        .smbfs
                        .iter_mut()
                        .find(|(p, _)| *p == mount_path_owned)
                        .map(|(_, s)| s)
                        .ok_or(FsError::IoError)?;
                    let (inode, file_type, size) = smb.lookup(relative_path)?;
                    if file_type == FileType::Directory {
                        return Err(FsError::IsADirectory);
                    }
                    let mut buf = alloc::vec![0u8; size as usize];
                    let n = smb.read_file(inode, 0, &mut buf)?;
                    buf.truncate(n);
                    return Ok(buf);
                }
                _ => return Err(FsError::NotFound),
            }
        }
    }

    // Select the root volume and build a bounded read plan.
    let plan = {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        if let Some(exfat_drv) = state.exfat_fs.as_ref().map(Arc::clone) {
            drop(vfs);
            let exfat_guard = exfat_drv.lock_inner();
            let exfat = &*exfat_guard;
            let r = resolve_exfat_path(exfat, path, true)?;
            if r.file_type == FileType::Directory {
                return Err(FsError::IsADirectory);
            }
            ReadPlan::ExFat(exfat.get_file_read_plan(r.inode, r.size))
        } else if let Some(ntfs_drv) = state.ntfs_fs.as_ref() {
            let ntfs_guard = ntfs_drv.lock_inner();
            let ntfs = &*ntfs_guard;
            let (mft_rec, file_type, size) = ntfs.lookup(path)?;
            if file_type == FileType::Directory {
                return Err(FsError::IsADirectory);
            }
            ReadPlan::Ntfs(ntfs.get_file_read_plan(mft_rec, size))
        } else if let Some(fat_drv) = state.fat_fs.as_ref() {
            let fat_guard = fat_drv.lock_inner();
            let fat = &*fat_guard;
            let (cluster, file_type, size) = fat.lookup(path)?;
            if file_type == FileType::Directory {
                return Err(FsError::IsADirectory);
            }
            ReadPlan::Fat(fat.get_file_read_plan(cluster, size))
        } else if let Some(driver) = state.corefs_driver.as_ref() {
            let driver = Arc::clone(driver);
            let q = if path.is_empty() { "/" } else { path };
            let (inode, file_type, size) = Filesystem::lookup(driver.as_ref(), q)?;
            if file_type == FileType::Directory {
                return Err(FsError::IsADirectory);
            }
            ReadPlan::CoreFs {
                driver,
                inode,
                size,
            }
        } else if let Some(ref iso) = state.iso9660_fs {
            return iso.read_file_to_vec(path);
        } else {
            return Err(FsError::NotFound);
        }
    };

    // The volume and VFS locks have both been released.
    let result = match plan {
        ReadPlan::Fat(p) => p.execute(),
        ReadPlan::ExFat(p) => p.execute(),
        ReadPlan::Ntfs(p) => p.execute(),
        ReadPlan::CoreFs {
            driver,
            inode,
            size,
        } => {
            let mut buf = alloc::vec![0u8; size as usize];
            let n = Filesystem::read(driver.as_ref(), inode, 0, &mut buf)?;
            buf.truncate(n);
            Ok(buf)
        }
    };
    result
}

/// Delete a file, directory, or symlink at the given path.
/// Symlinks are deleted without following (only the link is removed).
pub fn delete(path: &str) -> Result<(), FsError> {
    confined::change(path)?;
    confinement::change(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.delete(rel);
    }
    let path = route.writable(path)?;
    protected::change(path)?;
    foreign::delete(path)?;
    let _change = file_bind::changing(path, None)?;
    if let Some((driver, rel)) = esp::volume(path) {
        return driver.lock().delete(rel);
    }
    if is_dev_path(path) {
        return Err(FsError::PermissionDenied);
    }
    sync_open_exfat_path(path, false)?;
    if let Some(plan) = prepare_detached_delete(path)? {
        let exfat = matches!(&plan.backend, DetachedDeleteBackend::ExFat(_));
        let _gate = extent::gate(path);
        execute_detached_delete(plan)?;
        if exfat {
            #[cfg(target_arch = "x86_64")]
            file_pages::removed(path);
            if let Some(state) = vfs_lock().as_mut() {
                for file in state.open_files.iter_mut().flatten() {
                    if matches!(file.fs_id, 3 | 6) && file.path == path {
                        file.path_retired = true;
                    }
                }
                links::name_deleted(state, path);
            }
        }
        return Ok(());
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // --- Mount point path (SMB / CoreFS delete) ---
    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        if mnt_fs_type == FsType::CoreFs {
            let driver = state
                .corefs_for_mount(mount_path)
                .ok_or(FsError::NotFound)?;
            let rel = if relative_path.is_empty() {
                "/"
            } else {
                relative_path
            };
            let rel = rel.trim_end_matches('/');
            let (parent, name) = match rel.rfind('/') {
                Some(0) => ("/", &rel[1..]),
                Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                None => ("/", rel),
            };
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let (parent_inode, parent_type, _) = Filesystem::lookup(driver, parent)?;
            if parent_type != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            return Filesystem::delete(driver, parent_inode, name);
        }
        if mnt_fs_type == FsType::Fuse {
            let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
            let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
            let (parent_rel, name) = fuse_split_parent_name(relative_path)?;
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let (_p_attr, _p_u32, parent_u64) =
                fuse_resolve_path(&session, session_id, parent_rel)?;
            // Resolve the child entry to pick Unlink vs. Rmdir based on type.
            let child_attr = {
                let req = fuse_proto::Request::Lookup {
                    parent: parent_u64,
                    name: String::from(name),
                };
                match crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)? {
                    fuse_proto::Reply::Lookup(a) => a,
                    _ => return Err(FsError::IoError),
                }
            };
            let req = if child_attr.kind == 2 {
                fuse_proto::Request::Rmdir {
                    parent: parent_u64,
                    name: String::from(name),
                }
            } else {
                fuse_proto::Request::Unlink {
                    parent: parent_u64,
                    name: String::from(name),
                }
            };
            let _ = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            return Ok(());
        }
        if mnt_fs_type == FsType::Smb {
            let mount_path_owned = String::from(mount_path);
            let rel_parent_name = {
                let rel = relative_path.trim_end_matches('/');
                match rel.rfind('/') {
                    Some(0) => ("/", &rel[1..]),
                    Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                    None => ("/", rel),
                }
            };
            let smb = state
                .smbfs
                .iter_mut()
                .find(|(p, _)| *p == mount_path_owned)
                .map(|(_, s)| s)
                .ok_or(FsError::IoError)?;
            let (parent_inode, _, _) = smb.lookup(rel_parent_name.0)?;
            return smb.delete_entry(parent_inode, rel_parent_name.1);
        }
        return Err(FsError::PermissionDenied);
    }

    // --- OverlayFS delete (whiteout for ISO files) ---
    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_mut().ok_or(FsError::IoError)?;
        return overlay.delete(iso, path);
    }

    // --- Generic root-FS dispatch via Filesystem trait (Phase 6 Step 6). ---
    let driver = state.root_fs().ok_or(FsError::IoError)?;
    let (parent_path, filename) = split_parent_name(path)?;
    let (parent_inode, _, _) = driver.lookup(parent_path)?;
    driver.delete(parent_inode, filename)
}

/// Rename (move) a file or directory from old_path to new_path.
pub fn rename(old_path: &str, new_path: &str) -> Result<(), FsError> {
    confined::change(old_path)?;
    confinement::change(old_path)?;
    confined::change(new_path)?;
    confinement::change(new_path)?;
    let routes = (tmpfs::route(old_path), tmpfs::route(new_path));
    let (old_path, new_path) = match &routes {
        (tmpfs::Route::Ram(a, old), tmpfs::Route::Ram(b, new)) if Arc::ptr_eq(a, b) => return a.rename(old, new),
        (tmpfs::Route::Ram(..), _) | (_, tmpfs::Route::Ram(..)) => return Err(FsError::NotSupported),
        (a, b) => (a.writable(old_path)?, b.writable(new_path)?),
    };
    protected::change(old_path)?;
    protected::change(new_path)?;
    foreign::rename(old_path, new_path)?;
    let _change = file_bind::changing(old_path, Some(new_path))?;
    if esp::rename(old_path, new_path)?.is_some() {
        return Ok(());
    }
    if is_dev_path(old_path) || is_dev_path(new_path) {
        return Err(FsError::PermissionDenied);
    }
    if let Some(result) = links::rename(old_path, new_path) {
        return result;
    }
    sync_open_exfat_path(old_path, false)?;
    sync_open_exfat_path(new_path, false)?;
    if let Some(plan) = prepare_detached_rename(old_path, new_path)? {
        let _gate = extent::gates(old_path, new_path);
        execute_detached_rename(plan)?;
        retarget_open_exfat_paths_after_rename(old_path, new_path);
        return Ok(());
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // CoreFS rename/move — currently supported only when source and target
    // live on the same CoreFS mount.
    let corefs_old = find_submount(old_path, &state.mount_points)
        .filter(|(_, _, t)| *t == FsType::CoreFs)
        .map(|(mp, rel, _)| (String::from(mp), String::from(rel)));
    let corefs_new = find_submount(new_path, &state.mount_points)
        .filter(|(_, _, t)| *t == FsType::CoreFs)
        .map(|(mp, rel, _)| (String::from(mp), String::from(rel)));
    match (corefs_old, corefs_new) {
        (Some((mp_old, rel_old)), Some((mp_new, rel_new))) if mp_old == mp_new => {
            let driver = state.corefs_for_mount(&mp_old).ok_or(FsError::NotFound)?;
            fn split_rel(rel: &str) -> Result<(String, String), FsError> {
                let rel_owned: String = if rel.is_empty() {
                    String::from("/")
                } else {
                    String::from(rel)
                };
                let trimmed = rel_owned.trim_end_matches('/');
                let (p, n): (String, String) = match trimmed.rfind('/') {
                    Some(0) => (String::from("/"), String::from(&trimmed[1..])),
                    Some(pos) => (
                        String::from(&trimmed[..pos]),
                        String::from(&trimmed[pos + 1..]),
                    ),
                    None => (String::from("/"), String::from(trimmed)),
                };
                if n.is_empty() {
                    return Err(FsError::InvalidPath);
                }
                Ok((p, n))
            }
            let (op, on) = split_rel(&rel_old)?;
            let (np, nn) = split_rel(&rel_new)?;
            let (old_parent_ino, _, _) = Filesystem::lookup(driver, &op)?;
            let (new_parent_ino, _, _) = Filesystem::lookup(driver, &np)?;
            driver.rename_entry(old_parent_ino, &on, new_parent_ino, &nn)?;
            drop(vfs);
            retarget_open_exfat_paths_after_rename(old_path, new_path);
            return Ok(());
        }
        (Some(_), Some(_)) => return Err(FsError::PermissionDenied), // cross-mount
        (Some(_), None) | (None, Some(_)) => return Err(FsError::PermissionDenied),
        _ => {}
    }

    // --- FUSE rename (same-mount only) -----------------------------------
    let fuse_old = find_submount(old_path, &state.mount_points)
        .filter(|(_, _, t)| *t == FsType::Fuse)
        .map(|(mp, rel, _)| (String::from(mp), String::from(rel)));
    let fuse_new = find_submount(new_path, &state.mount_points)
        .filter(|(_, _, t)| *t == FsType::Fuse)
        .map(|(mp, rel, _)| (String::from(mp), String::from(rel)));
    match (fuse_old, fuse_new) {
        (Some((mp_old, rel_old)), Some((mp_new, rel_new))) if mp_old == mp_new => {
            let session_id = fuse_session_id_for(state, &mp_old).ok_or(FsError::IoError)?;
            let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
            let (op_rel, on_owned) = {
                let (p, n) = fuse_split_parent_name(&rel_old)?;
                (String::from(p), String::from(n))
            };
            let (np_rel, nn_owned) = {
                let (p, n) = fuse_split_parent_name(&rel_new)?;
                (String::from(p), String::from(n))
            };
            if on_owned.is_empty() || nn_owned.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let (_oa, _ou, old_parent_u64) = fuse_resolve_path(&session, session_id, &op_rel)?;
            let (_na, _nu, new_parent_u64) = fuse_resolve_path(&session, session_id, &np_rel)?;
            let req = fuse_proto::Request::Rename {
                parent: old_parent_u64,
                old_name: on_owned,
                new_parent: new_parent_u64,
                new_name: nn_owned,
            };
            let _ = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            drop(vfs);
            retarget_open_exfat_paths_after_rename(old_path, new_path);
            return Ok(());
        }
        (Some(_), Some(_)) => return Err(FsError::PermissionDenied), // cross-mount
        (Some(_), None) | (None, Some(_)) => return Err(FsError::PermissionDenied),
        _ => {}
    }

    // --- OverlayFS rename ---
    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_mut().ok_or(FsError::IoError)?;
        overlay.rename(iso, old_path, new_path)?;
        drop(vfs);
        retarget_open_exfat_paths_after_rename(old_path, new_path);
        return Ok(());
    }

    // --- Generic root-FS dispatch via Filesystem trait (Phase 6 Step 6). ---
    state
        .root_fs()
        .ok_or(FsError::IoError)?
        .rename(old_path, new_path)?;
    drop(vfs);
    retarget_open_exfat_paths_after_rename(old_path, new_path);
    Ok(())
}

/// Create a directory at the given path.
pub fn mkdir(path: &str) -> Result<(), FsError> {
    mkdir_with_mode(path, None)
}

pub(crate) fn mkdir_with_mode(path: &str, mode: Option<u16>) -> Result<(), FsError> {
    confined::change(path)?;
    confinement::change(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.mkdir(rel, mode);
    }
    let path = route.writable(path)?;
    protected::change(path)?;
    foreign::create(path)?;
    if esp::volume(path).is_some() {
        return Err(FsError::PermissionDenied);
    }
    if is_dev_path(path) {
        return Err(FsError::PermissionDenied);
    }
    if let Some(plan) = prepare_detached_mkdir(path)? {
        return execute_detached_mkdir(plan, mode);
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // --- Mount point path (e.g. /mnt/target/...) ---
    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        if mnt_fs_type == FsType::CoreFs {
            let driver = state
                .corefs_for_mount(mount_path)
                .ok_or(FsError::NotFound)?;
            let rel = if relative_path.is_empty() {
                "/"
            } else {
                relative_path
            };
            let rel = rel.trim_end_matches('/');
            let (parent, name) = match rel.rfind('/') {
                Some(0) => ("/", &rel[1..]),
                Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                None => ("/", rel),
            };
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let (parent_inode, parent_type, _) = Filesystem::lookup(driver, parent)?;
            if parent_type != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            Filesystem::create_with_mode(driver, parent_inode, name, FileType::Directory, mode)?;
            return Ok(());
        }
        if mnt_fs_type == FsType::Fuse {
            let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
            let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
            let (parent_rel, name) = fuse_split_parent_name(relative_path)?;
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let (_p_attr, _p_u32, parent_u64) =
                fuse_resolve_path(&session, session_id, parent_rel)?;
            let req = fuse_proto::Request::Mkdir {
                parent: parent_u64,
                name: String::from(name),
                mode: mode.and_then(crate::fs::permissions::posix::decode).unwrap_or(0o755) as u32,
            };
            let _ = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            return Ok(());
        }
        if mnt_fs_type == FsType::ExFat {
            let mount_path_owned = String::from(mount_path);
            let (parent_rel, dirname) = split_parent_name(relative_path)?;
            let exfat = state
                .mounted_exfat
                .iter_mut()
                .find(|(p, _)| *p == mount_path_owned)
                .map(|(_, fs)| fs)
                .ok_or(FsError::IoError)?;
            return exfat.mkdir_at(parent_rel, dirname, mode);
        }
        return Err(FsError::PermissionDenied); // read-only mount points
    }

    // --- OverlayFS mkdir (writable RAM overlay) ---
    if state.overlay_fs.is_some() {
        let overlay = state.overlay_fs.as_mut().ok_or(FsError::IoError)?;
        return overlay.mkdir(path);
    }

    // --- Generic root-FS dispatch via Filesystem trait (Phase 6 Step 6).
    //
    // Previously this had per-FS branches for CoreFS / exFAT / FAT; the
    // exFAT branch followed intermediate symlinks in the parent via
    // `resolve_exfat_path`, the others did not.  Trait lookup is a plain
    // path walk for all four root FSes — mkdir through a symlinked
    // parent on exFAT is no longer auto-resolved (unusual in practice,
    // callers can resolve the path first if they need it).
    let driver = state.root_fs().ok_or(FsError::IoError)?;
    let (parent_path, dirname) = split_parent_name(path)?;
    let (parent_inode, parent_type, _) = driver.lookup(parent_path)?;
    if parent_type != FileType::Directory {
        return Err(FsError::NotADirectory);
    }
    driver.create_with_mode(parent_inode, dirname, FileType::Directory, mode)?;
    Ok(())
}

/// The entries of an open directory as they were when it was last read from the
/// start. Positions in them stay valid while files are created and removed.
pub(crate) fn listing(slot_id: FileDescriptor) -> Option<Arc<crate::fs::file::Listing>> {
    vfs_lock().as_ref()?.open_files.get(slot_id as usize)?.as_ref()?.listing.clone()
}

pub(crate) fn set_listing(slot_id: FileDescriptor, entries: Arc<crate::fs::file::Listing>) {
    let old = {
        let mut vfs = vfs_lock();
        let Some(state) = vfs.as_mut() else { return };
        let Some(file) = state.open_files.get_mut(slot_id as usize).and_then(Option::as_mut) else { return };
        file.listing.replace(entries)
    };
    drop(old); // Not under the lock, it can hold thousands of names.
}

/// Seek within an open file. A clean seek needs only the metadata lock.
/// A writer outside VFS may own the cursor, so serialize with it before
/// flushing a buffered append. Never wait for a slot while holding VFS.
pub fn lseek(slot_id: FileDescriptor, offset: i64, whence: u32) -> Result<u64, FsError> {
    let slot = slot_id as usize;
    let gate = SLOT_WRITERS.get(slot).ok_or(FsError::BadFd)?;
    if let Some(mut vfs) = VFS.try_lock() {
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        let file = state.open_files.get_mut(slot).and_then(Option::as_mut).ok_or(FsError::BadFd)?;
        // A tmpfs mount anywhere in the system must not force a second
        // global lock acquisition on every unrelated disk seek. Keep the
        // handle alive, but release VFS before taking its position lock.
        if let Some(handle) = file.tmpfs.clone() {
            drop(vfs);
            return handle.seek(offset, whence);
        }
        if whence != 2 && !gate.is_held() && file.append_buffer.is_empty() {
            return seek_locked(file, offset, whence);
        }
    }

    let (writer, mut vfs) = ofd::lock_settled(slot_id)?;
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let file = state.open_files.get_mut(slot).and_then(Option::as_mut).ok_or(FsError::BadFd)?;
    if let Some(handle) = file.tmpfs.clone() {
        drop(vfs);
        drop(writer);
        return handle.seek(offset, whence);
    }
    seek_locked(file, offset, whence)
}

#[inline]
fn seek_locked(file: &mut OpenFile, offset: i64, whence: u32) -> Result<u64, FsError> {
    // Device files don't support seeking
    if file.fs_id == 1 {
        return Ok(0);
    }

    let base: i64 = match whence {
        0 => 0,                    // SEEK_SET
        1 => file.position as i64, // SEEK_CUR
        2 => file.size as i64,     // SEEK_END
        _ => return Err(FsError::InvalidPath),
    };
    let new_pos = base.checked_add(offset).ok_or(FsError::InvalidPath)?;
    if new_pos < 0 {
        return Err(FsError::InvalidPath);
    }
    let new_pos = new_pos as u64;

    if file.position != new_pos {
        // Preserve the expected offset so the predictor sees the discontinuity.
        file.readahead.reset(file.position);
        file.position = new_pos;
    }
    Ok(new_pos)
}

/// Get file type and size by path, following symlinks.
pub fn stat(path: &str) -> Result<StatResult, FsError> {
    stat_inner(path, true)
}

/// Get file type and size by path WITHOUT following the final symlink.
pub fn lstat(path: &str) -> Result<StatResult, FsError> {
    stat_inner(path, false)
}

fn stat_inner(path: &str, follow_last: bool) -> Result<StatResult, FsError> {
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return Ok(volume.node(rel)?.stat());
    }
    let path = route.backing(path)?;
    if let Some((drive, rest)) = fat_drive::volume(path) {
        return fat_drive::stat(&drive, rest);
    }
    if let Some((driver, rel)) = esp::volume(path) {
        return esp::stat(&driver, rel);
    }
    links::following(path, |path| stat_backing(path, follow_last))
}

fn stat_backing(path: &str, follow_last: bool) -> Result<StatResult, FsError> {
    // Scan pending writers and select the backend in one critical section.
    // Dirty files take the full synchronization path outside the mutex.
    let plan = {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        if state.pending_for(path).next().is_some() {
            drop(vfs);
            sync_open_exfat_path(path, false)?;
            prepare_detached_stat(path, follow_last)
        } else {
            stat_plan(state, path, follow_last)
        }
    };
    if let Some(plan) = plan {
        return execute_detached_stat(&plan);
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    let default_stat = |ft, sz, sym| StatResult {
        dos_attrs: 0,
        file_type: ft,
        size: sz,
        is_symlink: sym,
        uid: 0,
        gid: 0,
        mode: 0xFFF,
        times: FileTimes::default(),
    };

    // --- DevFs path ---
    if is_dev_path(path) {
        let name = dev_name(path);
        if name.is_empty() {
            return Ok(default_stat(FileType::Directory, 0, false));
        }
        let devfs = state.devfs.as_ref().ok_or(FsError::NotFound)?;
        if devfs.lookup(name).is_some() {
            return Ok(default_stat(FileType::Device, 0, false));
        }
        return Err(FsError::NotFound);
    }

    // Virtual directory paths
    if path == "/" {
        return Ok(default_stat(FileType::Directory, 0, false));
    }
    if path == "/mnt" || path == "/mnt/" {
        return Ok(default_stat(FileType::Directory, 0, false));
    }
    if path == "/dev" || path == "/dev/" {
        return Ok(default_stat(FileType::Directory, 0, false));
    }

    // --- Mount point path ---
    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        match mnt_fs_type {
            FsType::Iso9660 => {
                if let Some(ref iso) = state.iso9660_fs {
                    let (_inode, file_type, size) = iso.lookup(relative_path)?;
                    return Ok(default_stat(file_type, size as u64, false));
                }
                return Err(FsError::NotFound);
            }
            FsType::Ntfs => {
                if let Some(ntfs_drv) = state.ntfs_fs.as_ref() {
                    let ntfs_guard = ntfs_drv.lock_inner();
                    let ntfs = &*ntfs_guard;
                    let (_inode, file_type, size) = ntfs.lookup(relative_path)?;
                    return Ok(default_stat(file_type, size, false));
                }
                return Err(FsError::NotFound);
            }
            FsType::ExFat => {
                let mount_path_owned = String::from(mount_path);
                let exfat = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, fs)| fs)
                    .ok_or(FsError::IoError)?;
                let exfat = exfat.lock_inner();
                let r = resolve_exfat_path(&exfat, relative_path, follow_last)?;
                return Ok(StatResult {
                    dos_attrs: r.dos_attrs,
                    file_type: r.file_type,
                    size: r.size,
                    is_symlink: r.is_symlink,
                    uid: r.uid,
                    gid: r.gid,
                    mode: r.mode,
                    times: r.times,
                });
            }
            FsType::Smb => {
                let mount_path_owned = String::from(mount_path);
                let smb = state
                    .smbfs
                    .iter_mut()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, s)| s)
                    .ok_or(FsError::IoError)?;
                let (_inode, file_type, size) = smb.lookup(relative_path)?;
                return Ok(default_stat(file_type, size, false));
            }
            FsType::CoreFs => {
                let driver = state
                    .corefs_for_mount(mount_path)
                    .ok_or(FsError::NotFound)?;
                // Rewrite relative_path so that the CoreFsDriver's internal
                // path layout ("/foo/bar") matches — CoreFS stores everything
                // under "/", so the relative-to-mount path already starts
                // with '/'. If the caller asked for the mount root itself,
                // map to "/".
                let q = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                return Filesystem::stat(driver, q);
            }
            FsType::Fuse => {
                let session_id = state
                    .mount_points
                    .iter()
                    .find(|m| m.path == mount_path)
                    .map(|m| m.device_id)
                    .ok_or(FsError::IoError)?;
                let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
                let (attr, _, _) = fuse_resolve_path(&session, session_id, relative_path)?;
                return Ok(StatResult {
                    dos_attrs: 0,
                    file_type: crate::fs::fuse::attr_kind_to_file_type(attr.kind),
                    size: attr.size,
                    is_symlink: attr.kind == 3,
                    uid: attr.uid as u16,
                    gid: attr.gid as u16,
                    mode: crate::fs::permissions::posix::encode(
                        attr.mode as u16,
                        crate::fs::fuse::attr_kind_to_file_type(attr.kind) == FileType::Directory,
                    ),
                    times: (attr.mtime_secs as u32).into(),
                });
            }
            _ => return Err(FsError::NotFound),
        }
    }

    // --- exFAT path (with symlink resolution) ---
    if let Some(exfat_drv) = state.exfat_fs.as_ref() {
        let exfat_guard = exfat_drv.lock_inner();
        let exfat = &*exfat_guard;
        let r = resolve_exfat_path(exfat, path, follow_last)?;
        return Ok(StatResult {
            dos_attrs: r.dos_attrs,
            file_type: r.file_type,
            size: r.size,
            is_symlink: r.is_symlink,
            uid: r.uid,
            gid: r.gid,
            mode: r.mode,
            times: r.times,
        });
    }
    if let Some(ntfs_drv) = state.ntfs_fs.as_ref() {
        let ntfs_guard = ntfs_drv.lock_inner();
        let ntfs = &*ntfs_guard;
        let (file_type, size, _created, modified, _accessed) = ntfs.stat_path(path)?;
        return Ok(StatResult {
            dos_attrs: 0,
            file_type,
            size,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0o555,
            times: modified.into(),
        });
    }
    if let Some(fat_drv) = state.fat_fs.as_ref() {
        let fat_guard = fat_drv.lock_inner();
        let fat = &*fat_guard;
        let (_inode, file_type, size, mtime) = fat.stat_path(path)?;
        return Ok(StatResult {
            dos_attrs: 0,
            file_type,
            size: size as u64,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0xFFF,
            times: mtime.into(),
        });
    }

    // --- CoreFS root path (Phase 6 generic dispatch) ---
    if let Some(driver) = state.corefs_driver.as_ref() {
        let driver = driver.as_ref();
        let q = if path.is_empty() { "/" } else { path };
        return Filesystem::stat(driver, q);
    }

    // --- OverlayFS root (CD-ROM boot with writable RAM overlay) ---
    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_ref().ok_or(FsError::IoError)?;
        let (file_type, size) = overlay.stat(iso, path)?;
        return Ok(StatResult {
            dos_attrs: 0,
            file_type,
            size,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0xFFF,
            times: FileTimes::default(),
        });
    }

    // --- ISO 9660 root fallback (CD-ROM boot without overlay, read-only) ---
    if let Some(ref iso) = state.iso9660_fs {
        let (_inode, file_type, size) = iso.lookup(path)?;
        return Ok(StatResult {
            dos_attrs: 0,
            file_type,
            size: size as u64,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0o555,
            times: FileTimes::default(),
        });
    }

    Err(FsError::NotFound)
}

/// Get file info by slot_id (global open_files index).
/// Returns (file_type, size, position, mtime).
pub fn fstat(slot_id: FileDescriptor) -> Result<(FileType, u64, u64, u32), FsError> {
    fstat_with_metadata(slot_id).map(|(ty, size, pos, times, _)| (ty, size, pos, times.mtime))
}

pub(crate) fn fstat_with_metadata(slot_id: FileDescriptor) -> Result<(FileType, u64, u64, FileTimes, u16), FsError> {
    fstat_with_dos(slot_id).map(|(ty, size, pos, times, mode, _)| (ty, size, pos, times, mode))
}

pub(crate) fn fstat_with_dos(slot_id: FileDescriptor) -> Result<(FileType, u64, u64, FileTimes, u16, u8), FsError> {
    if let Some(file) = tmpfs::get(slot_id) {
        let (ty, size, pos, times, mode) = file.metadata();
        return Ok((ty, size, pos, times, mode, 0));
    }
    let mut vfs = vfs_lock();
    if let Some(peer) = vfs.as_ref().and_then(|state| ofd::unwritten_peer(state, slot_id)) {
        drop(vfs);
        let _ = flush_exfat_append_buffer(peer);
        vfs = vfs_lock();
    }
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    let file = state
        .open_files
        .get(slot_id as usize)
        .and_then(|e| e.as_ref())
        .ok_or(FsError::BadFd)?;

    let ft = file.file_type;
    let sz = file.size;
    let pos = file.position;

    // fstat(fd) is a very hot Linux path.  Do not re-walk the pathname for
    // mtime here: apt/dpkg call fstat constantly, and the old path-based mtime
    // lookup held the global VFS lock during disk I/O. Path stat/lstat still
    // returns filesystem mtimes; fstat reports the cheap open-file snapshot.
    Ok((ft, sz, pos, file.times, file.mode, file.dos_attrs))
}

/// Get the path associated with an open file descriptor.
pub fn get_fd_path(slot_id: FileDescriptor) -> Result<alloc::string::String, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    let file = state
        .open_files
        .get(slot_id as usize)
        .and_then(|e| e.as_ref())
        .ok_or(FsError::BadFd)?;
    // A replacement may already occupy the old name. Never use that
    // pathname to reopen or mutate the object behind a detached descriptor.
    if file.name_gone() {
        return Err(FsError::NotFound);
    }
    let path = String::from(file.name());
    let tmp = file.tmpfs.clone();
    let pin = file.mount_pin.clone();
    drop(vfs);
    if let Some(handle) = tmp {
        if !tmpfs::node(&path).is_some_and(|node| Arc::ptr_eq(&node, &handle.node)) {
            return crate::syscall::linux::stacked_name(&path, &handle.node).ok_or(FsError::NotFound);
        }
    } else {
        return tmpfs::disk_name(path, pin);
    }
    Ok(path)
}

/// Byte offset where native exFAT name comparison begins. Mount names
/// themselves and namespace redirects still use exact path matching.
pub(crate) fn exfat_name_start(path: &str) -> Option<usize> {
    if !matches!(tmpfs::route(path), tmpfs::Route::Native) {
        return None;
    }
    let guard = vfs_lock();
    let state = guard.as_ref()?;
    match find_submount(path, &state.mount_points) {
        Some((mount, _, FsType::ExFat)) => Some(mount.len()),
        Some(_) => None,
        None => (state.root_fs_type == Some(FsType::ExFat)).then_some(0),
    }
}

// A completed native mount or unmount changes the interpretation of
// both resolved names and misses, including symlinks into the volume.
static MOUNT_GENERATION: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub(crate) fn mount_generation() -> u64 {
    MOUNT_GENERATION.load(core::sync::atomic::Ordering::Acquire)
}

static NEXT_COOKIE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

/// Identify the open file description, not its reusable slot or path.
/// The cookie is shared by dup and fork and retired with the description.
pub(crate) fn file_mapping_source(slot: FileDescriptor) -> Option<(alloc::string::String, u64, bool)> {
    let mut vfs = vfs_lock();
    let file = vfs.as_mut()?.open_files.get_mut(slot as usize)?.as_mut()?;
    if file.refcount == 0 { return None; }
    if file.lock_cookie == 0 {
        file.lock_cookie = NEXT_COOKIE.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    Some((String::from(file.name()), file.lock_cookie, file.flags.write))
}

/// Temporarily retain the same description when extending an existing
/// mapping. Never reopen by path (it might designate a different file).
pub(crate) fn pin_file_mapping(cookie: u64) -> Option<FileDescriptor> {
    if cookie == 0 { return None; }
    let mut vfs = vfs_lock();
    for (i, slot) in vfs.as_mut()?.open_files.iter_mut().enumerate() {
        let Some(file) = slot else { continue };
        if file.refcount != 0 && file.lock_cookie == cookie {
            file.refcount = file.refcount.checked_add(1)?;
            return Some(i as FileDescriptor);
        }
    }
    None
}

pub(crate) fn file_mapping_cookie(slot: FileDescriptor) -> Option<u64> {
    let vfs = vfs_lock();
    let file = vfs.as_ref()?.open_files.get(slot as usize)?.as_ref()?;
    (file.refcount != 0 && file.lock_cookie != 0).then_some(file.lock_cookie)
}

/// Attempt one flock operation without sleeping while VFS is held.
/// A blocked conversion drops the previous lock before waiting, allowing
/// two readers to upgrade without deadlocking. Empty exFAT files have no
/// start cluster yet, so use the normalized path for them as well.
pub fn try_file_lock(
    slot: FileDescriptor,
    exclusive: Option<bool>,
    cookie: &mut u64,
) -> Result<bool, FsError> {
    use core::sync::atomic::Ordering;
    let mut vfs = vfs_lock();
    let files = &mut vfs.as_mut().ok_or(FsError::IoError)?.open_files;
    let index = slot as usize;
    let file = files.get(index).and_then(Option::as_ref).ok_or(FsError::BadFd)?;
    if file.refcount == 0 || (*cookie != 0 && file.lock_cookie != *cookie) {
        return Err(FsError::BadFd);
    }
    if file.advisory_lock == exclusive {
        return Ok(true);
    }
    let conflict = exclusive.is_some_and(|write| {
        files.iter().enumerate().any(|(i, other)| {
            let Some(other) = other else { return false };
            i != index && other.refcount != 0 && file.fs_id == other.fs_id
                && other.advisory_lock.is_some_and(|locked| locked || write)
                && (file.path == other.path || (matches!(file.fs_id, 3 | 6)
                    && file.path.eq_ignore_ascii_case(&other.path)))
        })
    });
    let target = files[index].as_mut().ok_or(FsError::BadFd)?;
    if conflict {
        target.advisory_lock = None;
        if target.lock_cookie == 0 {
            target.lock_cookie = NEXT_COOKIE.fetch_add(1, Ordering::Relaxed);
        }
        *cookie = target.lock_cookie;
    } else {
        target.advisory_lock = exclusive;
    }
    Ok(!conflict)
}

/// Get the open-mode flags associated with a global VFS file descriptor.
pub fn get_fd_flags(slot_id: FileDescriptor) -> Result<FileFlags, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    let file = state
        .open_files
        .get(slot_id as usize)
        .and_then(|e| e.as_ref())
        .ok_or(FsError::BadFd)?;
    Ok(file.flags)
}

/// F_SETFL can switch O_APPEND of an open file description.
pub(crate) fn set_fd_append(slot_id: FileDescriptor, append: bool) {
    if let Some(Some(file)) = vfs_lock().as_mut().and_then(|s| s.open_files.get_mut(slot_id as usize)) {
        file.flags.append = append;
    }
}

/// Reserve a private stream on the root exFAT volume. Check for aliases by
/// cluster as well as by name before granting exclusive use to the pager.
/// The returned pin prevents delete, truncate or rename during page I/O.
pub(crate) fn reserve_swap(
    path: &str,
    bytes: u64,
    prepare: bool,
) -> Result<crate::fs::exfat::SwapExtent, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    if state.root_fs_type != Some(FsType::ExFat)
        || find_submount(path, &state.mount_points).is_some()
    {
        return Err(FsError::NotSupported);
    }
    let driver = state.exfat_fs.clone().ok_or(FsError::IoError)?;
    let mut fs = driver.lock_inner();
    let (parent, name) = split_parent_name(path)?;
    let (inode, kind, _) = fs.lookup(parent)?;
    if kind != FileType::Directory {
        return Err(FsError::NotADirectory);
    }
    let pc = crate::fs::exfat::decode_inode(inode).0;
    let first = match fs.lookup_in_dir(pc, name) {
        Ok((inode, FileType::Regular, size, false, uid, ..)) => {
            let first = crate::fs::exfat::decode_inode(inode).0;
            if !prepare && !fs.is_unwritten(first) {
                // A normal swapon must never convert or resize a user file.
                return Err(FsError::NotSupported);
            }
            if uid != 0 || (!prepare && size != bytes) {
                return Err(FsError::PermissionDenied);
            }
            first
        }
        Ok(_) => return Err(FsError::PermissionDenied),
        Err(FsError::NotFound) if prepare => {
            fs.create_entry(pc, name, false, 0, 0, false)?;
            0
        }
        Err(err) => return Err(err),
    };
    if state.open_files.iter().flatten().any(|f| {
        f.fs_id == 3 && (f.path.eq_ignore_ascii_case(path)
            || (first >= 2 && crate::fs::exfat::decode_inode(f.inode).0 == first))
    }) {
        return Err(FsError::PermissionDenied);
    }
    // The exFAT mutex serializes open/rename/delete against installing
    // the pin. No reason to block unrelated filesystems during allocation
    // or the two persistence barriers.
    SWAP_RESERVATION.fetch_add(1, Ordering::Release);
    drop(vfs);
    fs.reserve_swap(Arc::clone(&driver), pc, name, bytes)
}

/// Truncate a file to zero length.
pub fn truncate(path: &str) -> Result<(), FsError> {
    truncate_to(path, 0)
}

/// Resize a file to `new_size` bytes where the backing filesystem supports it.
pub fn truncate_to(path: &str, new_size: u64) -> Result<(), FsError> {
    confinement::change(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        let node = volume.writable_node(rel)?;
        node.check(2)?;
        return node.truncate(new_size);
    }
    let path = route.writable(path)?;
    protected::change(path)?;
    foreign::modify(path)?;
    if esp::volume(path).is_some() {
        return Err(FsError::PermissionDenied);
    }
    if is_dev_path(path) {
        return Err(FsError::PermissionDenied);
    }
    links::following(path, |path| truncate_backing(path, new_size))
}

fn truncate_backing(path: &str, new_size: u64) -> Result<(), FsError> {
    resize_backing(path, new_size)?;
    #[cfg(target_arch = "x86_64")]
    file_pages::truncated(path, new_size);
    Ok(())
}

fn resize_backing(path: &str, new_size: u64) -> Result<(), FsError> {
    // Flush every open writer's append buffer for this path BEFORE mutating the
    // directory entry / FAT chain — exactly as rename/stat/read_at already do.
    // Without this, a writer that still holds an unflushed append buffer (with a
    // pre-truncate inode/size) flushes AFTER the truncate into now-freed /
    // reallocated clusters, leaving the file unreadable. Must run before
    // vfs_lock: sync_open_exfat_path acquires the VFS lock internally.
    sync_open_exfat_path(path, false)?;
    if let Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path: relative, .. })
        = prepare_detached_stat(path, true)
    {
        let _gate = extent::gate(path);
        extent::settle(path)?;
        // Resolve the current directory entry even after rename. Large
        // zero-fill writes must not hold the global VFS lock.
        let (inode, times) = {
            let mut exfat = driver.lock_inner();
            let (parent_path, filename) = split_parent_name(&relative)?;
            let parent = path::write_parent(&exfat, parent_path, filename)?;
            if parent.file_type != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            let pc = crate::fs::exfat::decode_inode(parent.inode).0;
            exfat.truncate_file_to(pc, filename, new_size)?;
            let (inode, _, _, _, _, _, _, times, _) = exfat.lookup_in_dir(pc, filename)?;
            (inode, times)
        };
        // Both path and descriptor forms change every open description,
        // keeping each file offset unchanged, including beyond a new EOF.
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        extent::resized(state, path, inode, new_size, times);
        return Ok(());
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // Mounted filesystems with driver-specific resize support.
    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        if mnt_fs_type == FsType::CoreFs {
            let driver = state
                .corefs_for_mount(mount_path)
                .ok_or(FsError::NotFound)?;
            let rel = if relative_path.is_empty() {
                "/"
            } else {
                relative_path
            };
            let (inode, ft, _sz) = Filesystem::lookup(driver, rel)?;
            if ft == FileType::Directory {
                return Err(FsError::IsADirectory);
            }
            return driver.truncate_file(inode, new_size);
        }
        if mnt_fs_type == FsType::Fuse {
            let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
            let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
            let (attr, _u32, ino_u64) = fuse_resolve_path(&session, session_id, relative_path)?;
            if attr.kind == 2 {
                return Err(FsError::IsADirectory);
            }
            let req = fuse_proto::Request::Setattr {
                ino: ino_u64,
                attr: fuse_proto::PartialAttr {
                    size: Some(new_size),
                    ..Default::default()
                },
            };
            let _ = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            return Ok(());
        }
        if new_size != 0 {
            return Err(FsError::NotSupported);
        }
    }

    // --- OverlayFS truncate ---
    if state.overlay_fs.is_some() && state.iso9660_fs.is_some() {
        if new_size != 0 {
            return Err(FsError::NotSupported);
        }
        let iso = state.iso9660_fs.as_ref().ok_or(FsError::IoError)?;
        let overlay = state.overlay_fs.as_mut().ok_or(FsError::IoError)?;
        return overlay.truncate(iso, path);
    }

    // --- Generic root-FS dispatch (Phase 6 Step 6). ---
    let root = state.root_fs().ok_or(FsError::IoError)?;
    if new_size == 0 {
        return root.truncate_by_path(path);
    }
    let (inode, file_type, _) = root.lookup(path)?;
    if file_type == FileType::Directory {
        return Err(FsError::IsADirectory);
    }
    root.truncate(inode, new_size)
}

/// Resize an open file description.
pub fn ftruncate_to(slot_id: FileDescriptor, new_size: u64) -> Result<(), FsError> {
    if let Some(file) = tmpfs::get(slot_id) { return file.truncate(new_size); }
    #[cfg(target_arch = "x86_64")]
    if let Some((obj, flags)) = shm::get(slot_id) {
        if !flags.write { return Err(FsError::PermissionDenied); }
        return obj.truncate(new_size);
    }
    let (path, fs_id, pin) = {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        let file = state
            .open_files
            .get(slot_id as usize)
            .and_then(|e| e.as_ref())
            .ok_or(FsError::BadFd)?;
        if file.file_type == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        if !file.flags.write {
            return Err(FsError::BadFd);
        }
        if file.path_retired { return Err(FsError::NotFound); }
        if file.link.is_some() {
            // The object outlives this name and cannot be reached by path.
            let object = file.path.clone();
            drop(vfs);
            protected::descriptor(slot_id)?;
            return truncate_backing(&object, new_size);
        }
        (file.path.clone(), file.fs_id, file.mount_pin.clone())
    };

    truncate_to(&tmpfs::disk_name(path.clone(), pin)?, new_size)?;
    if matches!(fs_id, 3 | 6) {
        return Ok(()); // Already updated all matching descriptions.
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let file = state
        .open_files
        .get_mut(slot_id as usize)
        .and_then(|e| e.as_mut())
        .ok_or(FsError::BadFd)?;
    if file.path != path {
        return Ok(());
    }
    file.size = new_size;
    file.readahead.reset(file.position);
    if new_size == 0 && fs_id == 0 {
        file.inode = 0;
        file.seek_cache_offset = 0;
        file.seek_cache_cluster = 0;
        file.entry_dirty = false;
    }
    Ok(())
}

/// Resolve a mount device spec to a BlockDevice.
///
/// Accepts either a decimal device ID (e.g. `"3"` from SYS_DISK_LIST) or a
/// device path (e.g. `"/dev/sda1"`, `"/dev/hd0p1"`).
fn resolve_mount_device(
    device: &str,
) -> Result<crate::drivers::storage::blockdev::BlockDevice, FsError> {
    use crate::drivers::storage::blockdev;
    if device.starts_with("/dev/") {
        let (disk_id, partition) = blockdev::parse_device_path(device).ok_or_else(|| {
            crate::serial_verbose_println!("  mount_fs: invalid device path '{}'", device);
            FsError::InvalidPath
        })?;
        blockdev::find_device(disk_id, partition).ok_or_else(|| {
            crate::serial_verbose_println!("  mount_fs: device '{}' not found", device);
            FsError::NotFound
        })
    } else {
        let dev_id: u8 = device.parse::<u8>().map_err(|_| {
            crate::serial_verbose_println!(
                "  mount_fs: invalid device '{}' (expected numeric device_id or /dev/ path)",
                device
            );
            FsError::InvalidPath
        })?;
        blockdev::get_device(dev_id).ok_or_else(|| {
            crate::serial_verbose_println!("  mount_fs: device {} not found", dev_id);
            FsError::NotFound
        })
    }
}

/// Publish only a fully authenticated, signed tree. Network setup runs
/// outside the global VFS lock. The user cannot supply a local mount path.
pub fn mount_private_smb(root: &str, smb: SmbFs) -> Result<(), FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if state
        .mount_points
        .iter()
        .any(|mp| on_volume(&mp.path, root))
    {
        drop(vfs);
        smb.disconnect();
        return Err(FsError::AlreadyExists);
    }
    state.mount_points.push(MountPoint {
        path: String::from(root),
        fs_type: FsType::Smb,
        device_id: 0,
    });
    state.smbfs.push((String::from(root), smb));
    Ok(())
}

/// Mount a filesystem at the given path from userspace (syscall handler).
///
/// `mount_path`: where to mount (e.g. "/mnt/cdrom0")
/// `device`: device ID ("3"), device path ("/dev/sda1"), or "//ip/share" (SMB)
/// `fs_type_id`: 0=FAT, 1=ISO9660, 4=NTFS, 5=SMB, 6=CoreFS, 7=exFAT
///
/// Returns Ok(()) on success.
pub fn mount_fs(mount_path: &str, device: &str, fs_type_id: u32) -> Result<(), FsError> {
    protected::mount(mount_path)?;
    mount_fs_inner(mount_path, device, fs_type_id)?;
    MOUNT_GENERATION.fetch_add(1, core::sync::atomic::Ordering::Release);
    Ok(())
}

fn mount_fs_inner(mount_path: &str, device: &str, fs_type_id: u32) -> Result<(), FsError> {
    if on_volume(mount_path, esp::UPDATE) {
        #[cfg(target_arch = "x86_64")]
        if mount_path == esp::UPDATE && fs_type_id == 0 {
            return esp::mount_update(device);
        }
        return Err(FsError::PermissionDenied);
    }
    if fs_type_id==9||fs_type_id==10{return crate::drivers::storage::network_block::mount(mount_path,device,fs_type_id);}
    if mount_path.starts_with("/Volumes/SMB-private-") {
        return Err(FsError::PermissionDenied);
    }
    if fs_type_id == 8 {
        return tmpfs::squashfs::mount(mount_path, device);
    }
    if tmpfs::squashfs::route(mount_path).is_some() {
        return Err(FsError::Busy);
    }
    if esp::volume(mount_path).is_some() {
        return Err(FsError::PermissionDenied);
    }
    if fs_type_id == 0 {
        let device = resolve_mount_device(device)?;
        let mut boot = [0u8; 512];
        if device.read_sector(0, &mut boot) && &boot[3..11] != b"EXFAT   " {
            #[cfg(target_arch = "x86_64")]
            let _guard = crate::drivers::storage::blockdev::try_change(device.disk_id)
                .ok_or(FsError::PermissionDenied)?;
            return fat_drive::mount(mount_path, device);
        }
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // Check for duplicate mount point
    for mp in &state.mount_points {
        if mp.path == mount_path {
            return Err(FsError::AlreadyExists);
        }
    }

    match fs_type_id {
        0 | 7 => {
            // exFAT/FAT mount by device ID ("3") or device path ("/dev/sda1")
            let bdev = resolve_mount_device(device)?;
            #[cfg(target_arch = "x86_64")]
            let _guard = crate::drivers::storage::blockdev::try_change(bdev.disk_id)
                .ok_or(FsError::PermissionDenied)?;
            let dev_id = bdev.id;
            if state.mount_points.iter().any(|mp| {
                matches!(mp.fs_type, FsType::ExFat | FsType::CoreFs)
                    && if mp.path == "/" {
                        root_blockdev_id() == Some(dev_id)
                    } else {
                        mp.device_id == dev_id as u32
                    }
            }) {
                return Err(FsError::AlreadyExists);
            }
            let start_lba = u32::try_from(bdev.start_lba).map_err(|_| FsError::IoError)?;
            crate::serial_verbose_println!(
                "  mount_fs: exFAT device={} disk={} start_lba={}",
                dev_id,
                bdev.disk_id,
                start_lba
            );
            match ExFatFs::new(bdev.disk_id as u32, start_lba) {
                Ok(exfat) => {
                    state.mounted_exfat.push((
                        String::from(mount_path),
                        Arc::new(ExFatFsDriver::new(exfat)),
                    ));
                    state.mount_points.push(MountPoint {
                        path: String::from(mount_path),
                        fs_type: FsType::ExFat,
                        device_id: dev_id as u32,
                    });
                    crate::serial_verbose_println!("  Mounted exFAT at '{}'", mount_path);
                    Ok(())
                }
                Err(e) => {
                    crate::serial_verbose_println!("  mount_fs: ExFatFs::new() failed: {:?}", e);
                    Err(e)
                }
            }
        }
        1 => {
            // The ISO backend is shared; an installer mounted from disk
            // cannot also serve an optical mount.
            if state.iso9660_fs.as_ref().is_some_and(Iso9660Fs::is_raw_disk) {
                return Err(FsError::Busy);
            }
            // ISO 9660 (CD-ROM)
            if state.iso9660_fs.is_some() {
                // Already have an ISO fs instance — just add mount point
            } else {
                match Iso9660Fs::new() {
                    Ok(iso) => {
                        state.iso9660_fs = Some(iso);
                    }
                    Err(e) => return Err(e),
                }
            }
            state.mount_points.push(MountPoint {
                path: String::from(mount_path),
                fs_type: FsType::Iso9660,
                device_id: u32::MAX,
            });
            crate::serial_verbose_println!("  Mounted ISO 9660 at '{}'", mount_path);
            Ok(())
        }
        4 => {
            // NTFS (read-only)
            if state.ntfs_fs.is_some() {
                // Already have an NTFS instance — just add mount point
            } else {
                match NtfsFs::new(0, root_partition_lba()) {
                    Ok(ntfs) => {
                        state.ntfs_fs = Some(NtfsFsDriver::new(ntfs));
                    }
                    Err(e) => return Err(e),
                }
            }
            state.mount_points.push(MountPoint {
                path: String::from(mount_path),
                fs_type: FsType::Ntfs,
                device_id: 0,
            });
            crate::serial_verbose_println!("  Mounted NTFS (read-only) at '{}'", mount_path);
            Ok(())
        }
        5 => {
            // SMB (network filesystem)
            // device = "//server_ip/share_name"
            // Must drop VFS lock before TCP connect (TCP uses poll which might need VFS)
            drop(vfs);
            let smb = SmbFs::connect(device)?;
            // Re-acquire lock to update state
            let mut vfs = vfs_lock();
            let state = vfs.as_mut().ok_or(FsError::IoError)?;
            // Re-check for duplicate (could have been added while lock was dropped)
            for mp in &state.mount_points {
                if mp.path == mount_path {
                    smb.disconnect();
                    return Err(FsError::AlreadyExists);
                }
            }
            state.mount_points.push(MountPoint {
                path: String::from(mount_path),
                fs_type: FsType::Smb,
                device_id: 0,
            });
            state.smbfs.push((String::from(mount_path), smb));
            crate::serial_verbose_println!("  Mounted SMB at '{}'", mount_path);
            Ok(())
        }
        6 => {
            // CoreFS mount by device ID ("3") or device path ("/dev/sda1")
            let bdev = resolve_mount_device(device)?;
            #[cfg(target_arch = "x86_64")]
            let _guard = crate::drivers::storage::blockdev::try_change(bdev.disk_id)
                .ok_or(FsError::PermissionDenied)?;
            let dev_id = bdev.id;
            if state.mount_points.iter().any(|mp| {
                matches!(mp.fs_type, FsType::ExFat | FsType::CoreFs)
                    && if mp.path == "/" {
                        root_blockdev_id() == Some(dev_id)
                    } else {
                        mp.device_id == dev_id as u32
                    }
            }) {
                return Err(FsError::AlreadyExists);
            }
            // Partition-only: whole-disk devices cannot be CoreFS-mounted
            if bdev.partition.is_none() {
                crate::serial_verbose_println!(
                    "  mount_fs: device {} is a whole disk, not a partition",
                    dev_id
                );
                return Err(FsError::InvalidPath);
            }
            let start_lba = u32::try_from(bdev.start_lba).map_err(|_| FsError::IoError)?;
            let size_sectors = bdev.size_sectors;
            // Probe for CoreFS superblock magic
            if !crate::fs::corefs::detect(bdev.disk_id, start_lba) {
                crate::serial_verbose_println!(
                    "  mount_fs: device {} (disk={} lba={}) has no CoreFS signature",
                    dev_id,
                    bdev.disk_id,
                    start_lba
                );
                return Err(FsError::InvalidPath);
            }
            // Reject duplicate mount at the same path; multiple CoreFS
            // partitions at distinct paths are allowed (mounted_corefs Vec).
            if state.mount_points.iter().any(|mp| mp.path == mount_path) {
                crate::serial_verbose_println!("  mount_fs: already mounted at '{}'", mount_path);
                return Err(FsError::AlreadyExists);
            }
            // Drop VFS lock — mount_corefs acquires it internally
            drop(vfs);
            mount_corefs(
                mount_path,
                bdev.disk_id,
                start_lba,
                size_sectors,
                dev_id as u32,
            )
        }
        _ => Err(FsError::InvalidPath),
    }
}

/// Flush metadata for a specific open file to disk (fsync semantics).
/// Ensures all deferred FAT/bitmap writes for the file's filesystem are persisted.
pub fn fsync(slot_id: FileDescriptor) -> Result<(), FsError> {
    sync_file(slot_id)
}

/// Flush file data (and the metadata required to reach it) durably to disk.
/// POSIX fdatasync must not return before the data is on persistent media,
/// so the device hardware write cache is flushed here as well — skipping it
/// would let a power loss discard data that the caller was promised is safe.
pub fn fdatasync(slot_id: FileDescriptor) -> Result<(), FsError> {
    sync_file(slot_id)
}

fn sync_file(slot_id: FileDescriptor) -> Result<(), FsError> {
    if tmpfs::get(slot_id).is_some() { return Ok(()); }
    #[cfg(target_arch = "x86_64")]
    if shm::get(slot_id).is_some() { return Ok(()); }
    let writer = slot_writer(slot_id)?;
    flush_exfat_append_locked(slot_id, &writer)?;
    let mut exfat_commit = false;
    let mut corefs_to_flush: Option<Arc<crate::fs::corefs::CoreFsDriver>> = None;
    {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;

        let file = state
            .open_files
            .get(slot_id as usize)
            .and_then(|e| e.as_ref())
            .ok_or(FsError::BadFd)?;

        match file.fs_id {
            3 | 6 => {
                exfat_commit = true;
            }
            8 => {
                corefs_to_flush = Some(
                    state
                        .corefs_handle_for_path(&file.path)
                        .ok_or(FsError::IoError)?,
                );
            }
            esp::ID | esp::UPDATE_ID => {
                let volume = esp::handle(state, file.fs_id, &file.path)?;
                drop(vfs);
                let result = volume.lock().flush();
                return result;
            }
            _ => {} // Other filesystems flush synchronously already
        }
    }

    if exfat_commit {
        return sync_exfat_commit(slot_id);
    }
    if let Some(driver) = corefs_to_flush {
        driver.flush()?;
    }
    crate::drivers::storage::flush();
    Ok(())
}

fn sync_all_inner(flush_hardware: bool) {
    let mut disks_to_flush: Vec<u8> = Vec::new();
    let mut pending_slots = Vec::new();
    let mut exfat_drivers: Vec<Arc<ExFatFsDriver>> = Vec::new();
    let mut corefs_drivers: Vec<Arc<crate::fs::corefs::CoreFsDriver>> = Vec::new();
    {
        let mut vfs = vfs_lock();
        let Some(state) = vfs.as_mut() else {
            return;
        };
        for (idx, slot) in state.open_files.iter().enumerate() {
            if let Some(file) = slot {
                if matches!(file.fs_id, 3 | 6)
                    && (file.entry_dirty || (flush_hardware && !file.append_buffer.is_empty()))
                {
                    pending_slots.push(idx);
                }
            }
        }
        if let Some(exfat_drv) = state.exfat_fs.as_ref() {
            exfat_drivers.push(Arc::clone(exfat_drv));
        }
        for (_path, exfat) in &state.mounted_exfat {
            exfat_drivers.push(Arc::clone(exfat));
        }
        if let Some(driver) = state.corefs_driver.as_ref() {
            corefs_drivers.push(Arc::clone(driver));
        }
        for (_, driver) in &state.mounted_corefs {
            corefs_drivers.push(Arc::clone(driver));
        }
    }

    // A snapshot taken above could be stale by the time another CPU
    // completes close or a larger write. Capture it only after admission.
    for idx in pending_slots {
        let writer = SLOT_WRITERS[idx].lock();
        if flush_hardware && flush_exfat_append_locked(idx as u32, &writer).is_err() {
            continue;
        }
        {
            let vfs = vfs_lock();
            let Some(state) = vfs.as_ref() else { return };
            let Some(Some(file)) = state.open_files.get(idx) else { continue };
            // Never publish the buffered end of file before its data.
            if !file.entry_dirty || !file.append_buffer.is_empty() {
                continue;
            }
        }
        if let Ok(Some((commit, disk_id))) = extent::commit(idx, false) {
            queue_disk_flush(&mut disks_to_flush, disk_id);
            let mut vfs = vfs_lock();
            if let Some(state) = vfs.as_mut() {
                mark_detached_exfat_commit_clean(state, idx, &commit);
            }
        }
    }
    links::maintain(flush_hardware);
    for driver in exfat_drivers {
        let mut exfat = driver.lock_inner();
        let _ = exfat.flush_metadata();
        queue_disk_flush(&mut disks_to_flush, exfat.device_id as u8);
    }
    for driver in corefs_drivers {
        let _ = driver.flush();
    }
    // Flush write-back block cache to disk (coalesced writes)
    flush_blockcache_for_disks(&disks_to_flush);
    if flush_hardware {
        // Then flush the drive's hardware write cache to persistent media.
        flush_hardware_for_disks(&disks_to_flush);
    }
}

/// Flush all dirty filesystem metadata and storage write caches.
pub fn sync_all() {
    sync_all_inner(true);
}

/// Background writeback daemon — bounds the crash-loss window for dirty data.
///
/// The write-counter based flush (`FLUSH_INTERVAL`) only fires while writes
/// keep coming; when write activity stops below the threshold, dirty FAT/
/// bitmap/directory metadata and dirty block-cache sectors would otherwise
/// sit in RAM indefinitely. This thread writes them back every
/// `WRITEBACK_PERIOD_MS` and additionally flushes the device hardware write
/// cache every `HARDWARE_FLUSH_EVERY`th cycle (`flush_disk()` is a no-op for
/// disks that saw no writes, so idle systems issue no FLUSH commands).
pub extern "C" fn writeback_daemon() {
    const WRITEBACK_PERIOD_MS: u64 = 1000;
    const HARDWARE_FLUSH_EVERY: u32 = 5;
    let mut cycle: u32 = 0;
    loop {
        let hz = crate::arch::hal::timer_frequency_hz().max(1);
        let ticks = ((WRITEBACK_PERIOD_MS * hz) / 1000).max(1) as u32;
        let now = crate::arch::hal::timer_current_ticks();
        crate::task::scheduler::sleep_until(now.wrapping_add(ticks));

        cycle = cycle.wrapping_add(1);
        let flush_hardware = cycle % HARDWARE_FLUSH_EVERY == 0;
        WRITEBACK_BUSY.store(true, Ordering::SeqCst);
        if !WRITEBACK_OVER.load(Ordering::SeqCst) {
            sync_all_inner(flush_hardware);
            #[cfg(target_arch = "x86_64")]
            mapped::sweep();
        }
        WRITEBACK_BUSY.store(false, Ordering::SeqCst);
    }
}

static WRITEBACK_BUSY: AtomicBool = AtomicBool::new(false);
static WRITEBACK_OVER: AtomicBool = AtomicBool::new(false);

/// No more background writes, and none is under way when this returns. The
/// shutdown stops all processors, and a write that never ends would keep the
/// locks its last sync needs. Gives up when a disk no longer answers.
pub fn end_writeback() {
    WRITEBACK_OVER.store(true, Ordering::SeqCst);
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    let pause = (hz / 100).max(1) as u32;
    for _ in 0..6000 {
        if !WRITEBACK_BUSY.load(Ordering::SeqCst) {
            return;
        }
        crate::task::scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(pause));
    }
    crate::serial_println!("kernel: background writes do not end");
}

pub fn sync_all_data_only() {
    sync_all_inner(false);
}

/// Component boundary matters for disk1/disk12 and disk1p1/disk1p10.
fn on_volume(path: &str, mount: &str) -> bool {
    path == mount
        || path
            .strip_prefix(mount)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Never issue device I/O while holding the global VFS lock. For safe
/// eject we require clean metadata and no open file, both before and after
/// the flush. Physical unplug only revokes the existing mounts.
#[cfg(target_arch = "x86_64")]
pub(crate) fn detach_disk(disk: u8, ids: &[u32], gone: bool) -> Option<Vec<u32>> {
    let belongs = |mp: &MountPoint| {
        matches!(mp.fs_type, FsType::ExFat | FsType::CoreFs | FsType::Fat)
            && ids.contains(&mp.device_id)
            && !matches!(mp.path.as_str(), "/" | "/boot" | "/System")
    };
    mapped::sweep();
    let (paths, exfat, corefs) = {
        let vfs = vfs_lock();
        let state = vfs.as_ref()?;
        let paths: Vec<_> = state
            .mount_points
            .iter()
            .filter(|mp| belongs(mp))
            .map(|mp| (mp.path.clone(), mp.device_id))
            .collect();
        let within = |p: &str| paths.iter().any(|(path, _)| on_volume(p, path));
        if !gone && state.open_files.iter().flatten().any(|f| within(&f.path)) {
            return None;
        }
        let exfat: Vec<_> = state
            .mounted_exfat
            .iter()
            .filter(|(p, _)| within(p))
            .map(|(_, driver)| Arc::clone(driver))
            .collect();
        let corefs: Vec<_> = state
            .mounted_corefs
            .iter()
            .filter(|(p, _)| within(p))
            .map(|(_, driver)| Arc::clone(driver))
            .collect();
        (paths, exfat, corefs)
    };
    if !gone {
        for driver in &exfat {
            driver.lock_inner().flush_metadata().ok()?;
        }
        for driver in &corefs {
            driver.flush().ok()?;
        }
        if !crate::fs::blockcache::writeback_flush_checked(disk).1
            || !crate::drivers::storage::flush_disk_checked(disk)
        {
            return None;
        }
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut()?;
    if state
        .mount_points
        .iter()
        .filter(|mp| belongs(mp))
        .map(|mp| (&mp.path, mp.device_id))
        .ne(paths.iter().map(|(p, id)| (p, *id)))
    {
        return None;
    }
    for f in state.open_files.iter_mut().flatten() {
        if paths.iter().any(|(p, _)| on_volume(&f.path, p)) {
            if !gone {
                return None;
            }
            // Keep the descriptor slot occupied until close. Never allow a
            // stale descriptor to resolve through a replacement mount.
            f.path.clear();
            f.flags.write = false;
            f.entry_dirty = false;
            f.append_buffer.clear();
        }
    }
    if paths.iter().any(|(path, _)| path == esp::UPDATE) {
        if !gone { return None; }
        state.update_esp = None;
    }
    state.mount_points.retain(|mp| !belongs(mp));
    fat_drive::forget(state, |p| paths.iter().any(|(path, _)| p == path));
    state
        .mounted_exfat
        .retain(|(p, _)| !paths.iter().any(|(path, _)| p == path));
    state
        .mounted_corefs
        .retain(|(p, _)| !paths.iter().any(|(path, _)| p == path));
    Some(paths.into_iter().map(|(_, id)| id).collect())
}

pub fn umount_fs(mount_path: &str) -> Result<(), FsError> {
    protected::mount(mount_path)?;
    #[cfg(target_arch = "x86_64")]
    mapped::sweep();
    umount_fs_inner(mount_path)?;
    MOUNT_GENERATION.fetch_add(1, core::sync::atomic::Ordering::Release);
    Ok(())
}

fn umount_fs_inner(mount_path: &str) -> Result<(), FsError> {
    if mount_path == esp::UPDATE {
        return esp::unmount_update();
    }
    if crate::drivers::storage::network_block::is_mount(mount_path){return crate::drivers::storage::network_block::unmount(mount_path);}
    if let Some(result) = tmpfs::squashfs::unmount(mount_path) {
        return result;
    }
    if esp::volume(mount_path).is_some() {
        return Err(FsError::PermissionDenied);
    }
    let uid = crate::task::scheduler::current_thread_uid();
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    if state.smbfs.iter().any(|(path,smb)| path==mount_path && !smb.visible_to(uid)) {
        return Err(FsError::PermissionDenied);
    }

    if mount_path == esp::TARGET && state.update_esp.is_some() {
        return Err(FsError::Busy);
    }
    // Don't allow unmounting root or /dev
    if mount_path == "/" || mount_path == "/dev" {
        return Err(FsError::PermissionDenied);
    }

    // A live descriptor must not resolve through a later replacement mount.
    if state
        .open_files
        .iter()
        .flatten()
        .any(|f| on_volume(&f.path, mount_path))
    {
        return Err(FsError::PermissionDenied);
    }
    // Find and remove the mount point
    let pos = state
        .mount_points
        .iter()
        .position(|mp| mp.path == mount_path);
    if let Some(idx) = pos {
        let mp = state.mount_points.remove(idx);

        // If it was ISO 9660 and no other ISO mounts remain, drop the fs instance
        if mp.fs_type == FsType::Iso9660 {
            let has_other_iso = state
                .mount_points
                .iter()
                .any(|m| m.fs_type == FsType::Iso9660);
            if !has_other_iso {
                state.iso9660_fs = None;
            }
        }

        if mp.fs_type == FsType::Fat {
            fat_drive::forget(state, |path| path == mount_path);
        }

        // If it was mounted exFAT, flush metadata and remove the fs instance
        if mp.fs_type == FsType::ExFat {
            if let Some(idx) = state
                .mounted_exfat
                .iter()
                .position(|(p, _)| p == mount_path)
            {
                // Flush any pending metadata before dropping
                let mut fs = state.mounted_exfat[idx].1.lock_inner();
                let unused = fs.orphans().to_vec();
                let _ = if unused.is_empty() { Ok(()) } else { fs.release_objects(&unused) }
                    .and_then(|_| fs.settle_links());
                let _ = fs.flush_metadata();
                drop(fs);
                state.mounted_exfat.remove(idx);
            }
        }

        // If it was CoreFS, flush pending writes and drop the driver.
        // Sub-mounts live in `mounted_corefs`; only the root mount ("/")
        // uses the typed `corefs_driver` slot.
        if mp.fs_type == FsType::CoreFs {
            if let Some(idx) = state
                .mounted_corefs
                .iter()
                .position(|(p, _)| p == mount_path)
            {
                let (_, driver) = state.mounted_corefs.remove(idx);
                let _ = driver.flush();
                crate::serial_verbose_println!("  Unmounted CoreFS '{}'", mount_path);
            } else if mount_path == "/" {
                if let Some(driver) = state.corefs_driver.take() {
                    let _ = driver.flush();
                    crate::serial_verbose_println!("  Unmounted CoreFS '/'");
                }
            }
        }

        // If it was SMB, remove and disconnect the SmbFs instance
        if mp.fs_type == FsType::Smb {
            if let Some(idx) = state.smbfs.iter().position(|(p, _)| p == mount_path) {
                let (_, smb) = state.smbfs.remove(idx);
                // Drop VFS lock before TCP close (which may do network I/O)
                drop(vfs);
                smb.disconnect();
                // Re-log after disconnect
                crate::serial_verbose_println!("  Unmounted SMB '{}'", mount_path);
                return Ok(());
            }
        }

        crate::serial_verbose_println!("  Unmounted '{}'", mount_path);
        Ok(())
    } else {
        Err(FsError::NotFound)
    }
}

/// Create a symbolic link at `link_path` pointing to `target`.
/// Only supported on exFAT filesystems.
pub fn create_symlink(link_path: &str, target: &str) -> Result<(), FsError> {
    confinement::change(link_path)?;
    let route = tmpfs::route(link_path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.symlink(rel, target);
    }
    let link_path = route.writable(link_path)?;
    protected::change(link_path)?;
    foreign::create(link_path)?;
    if esp::volume(link_path).is_some() {
        return Err(FsError::PermissionDenied);
    }
    if is_dev_path(link_path) {
        return Err(FsError::PermissionDenied);
    }
    if let Some(plan) = prepare_detached_symlink(link_path, target)? {
        return execute_detached_symlink(&plan);
    }
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;

    // CoreFS symlinks via driver.
    if let Some((mount_path, relative_path, mnt_fs_type)) =
        find_submount(link_path, &state.mount_points)
    {
        if mnt_fs_type == FsType::ExFat {
            let mount_path_owned = String::from(mount_path);
            let exfat = state
                .mounted_exfat
                .iter_mut()
                .find(|(p, _)| *p == mount_path_owned)
                .map(|(_, fs)| fs)
                .ok_or(FsError::IoError)?;
            let rel = if relative_path.is_empty() {
                "/"
            } else {
                relative_path
            };
            let rel = rel.trim_end_matches('/');
            let (parent, name) = match rel.rfind('/') {
                Some(0) => ("/", &rel[1..]),
                Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                None => ("/", rel),
            };
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let mut exfat = exfat.lock_inner();
            let pr = path::write_parent(&exfat, parent, name)?;
            let parent_cluster = exfat.folder_for_new(&pr, name)?;
            exfat.create_symlink(parent_cluster, name, target)?;
            return Ok(());
        }
        if mnt_fs_type == FsType::CoreFs {
            let driver = state
                .corefs_for_mount(mount_path)
                .ok_or(FsError::NotFound)?;
            let rel = if relative_path.is_empty() {
                "/"
            } else {
                relative_path
            };
            let rel = rel.trim_end_matches('/');
            let (parent, name) = match rel.rfind('/') {
                Some(0) => ("/", &rel[1..]),
                Some(pos) => (&rel[..pos], &rel[pos + 1..]),
                None => ("/", rel),
            };
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let (parent_inode, parent_type, _) = Filesystem::lookup(driver, parent)?;
            if parent_type != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            driver.create_symlink(parent_inode, name, target)?;
            return Ok(());
        }
        if mnt_fs_type == FsType::Fuse {
            let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
            let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
            let (parent_rel, name) = fuse_split_parent_name(relative_path)?;
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            let (_pa, _pu, parent_u64) = fuse_resolve_path(&session, session_id, parent_rel)?;
            let req = fuse_proto::Request::Symlink {
                parent: parent_u64,
                name: String::from(name),
                target: String::from(target),
            };
            let _ = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            return Ok(());
        }
    }

    // --- Generic root-FS dispatch (Phase 6 Step 6).  FAT/NTFS inherit
    // the trait default `NotSupported` since they have no symlink
    // support; ExFat and CoreFS override with actual implementations.
    state
        .root_fs()
        .ok_or(FsError::PermissionDenied)?
        .create_symlink(link_path, target)
}

fn prepare_detached_symlink(
    link_path: &str,
    target: &str,
) -> Result<Option<DetachedSymlink>, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    if let Some((mount_path, relative_path, mnt_fs_type)) =
        find_submount(link_path, &state.mount_points)
    {
        let path = if relative_path.is_empty() {
            String::from("/")
        } else {
            String::from(relative_path)
        };
        return match mnt_fs_type {
            FsType::ExFat => {
                let mount_path_owned = String::from(mount_path);
                let driver = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, fs)| Arc::clone(fs))
                    .ok_or(FsError::IoError)?;
                Ok(Some(DetachedSymlink {
                    backend: DetachedSymlinkBackend::ExFat(driver),
                    path,
                    target: String::from(target),
                }))
            }
            FsType::CoreFs => {
                let driver = state
                    .mounted_corefs
                    .iter()
                    .find(|(p, _)| p == mount_path)
                    .map(|(_, fs)| Arc::clone(fs))
                    .ok_or(FsError::NotFound)?;
                Ok(Some(DetachedSymlink {
                    backend: DetachedSymlinkBackend::CoreFs(driver),
                    path,
                    target: String::from(target),
                }))
            }
            _ => Ok(None),
        };
    }

    if state.root_fs_type == Some(FsType::ExFat) {
        let driver = state
            .exfat_fs
            .as_ref()
            .map(Arc::clone)
            .ok_or(FsError::IoError)?;
        return Ok(Some(DetachedSymlink {
            backend: DetachedSymlinkBackend::ExFat(driver),
            path: String::from(link_path),
            target: String::from(target),
        }));
    }
    if state.root_fs_type == Some(FsType::CoreFs) {
        let driver = state
            .corefs_driver
            .as_ref()
            .map(Arc::clone)
            .ok_or(FsError::IoError)?;
        return Ok(Some(DetachedSymlink {
            backend: DetachedSymlinkBackend::CoreFs(driver),
            path: String::from(link_path),
            target: String::from(target),
        }));
    }

    Ok(None)
}

fn execute_detached_symlink(plan: &DetachedSymlink) -> Result<(), FsError> {
    let rel = plan.path.trim_end_matches('/');
    let (parent, name) = match rel.rfind('/') {
        Some(0) => ("/", &rel[1..]),
        Some(pos) => (&rel[..pos], &rel[pos + 1..]),
        None => ("/", rel),
    };
    if name.is_empty() {
        return Err(FsError::InvalidPath);
    }

    match &plan.backend {
        DetachedSymlinkBackend::ExFat(driver) => {
            let mut exfat = driver.lock_inner();
            let pr = path::write_parent(&exfat, parent, name)?;
            let parent_cluster = exfat.folder_for_new(&pr, name)?;
            exfat.create_symlink(parent_cluster, name, &plan.target)
        }
        DetachedSymlinkBackend::CoreFs(driver) => {
            let (parent_inode, parent_type, _) = Filesystem::lookup(driver.as_ref(), parent)?;
            if parent_type != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            driver
                .create_symlink(parent_inode, name, &plan.target)
                .map(|_| ())
        }
    }
}

/// Read the target of a symbolic link WITHOUT following it.
/// Returns the target path string.
pub fn readlink(path: &str) -> Result<String, FsError> {
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.readlink(rel);
    }
    let path = route.backing(path)?;
    if is_dev_path(path) {
        return Err(FsError::InvalidPath);
    }
    if let Some(plan) = prepare_detached_readlink(path) {
        return execute_detached_readlink(plan).map_err(|e| match e {
            FsError::HardLink(_) => FsError::InvalidPath, // A regular file.
            other => other,
        });
    }
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;

    // FUSE mounts take precedence over legacy backends.
    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        match mnt_fs_type {
            FsType::ExFat => {
                let mount_path_owned = String::from(mount_path);
                let exfat = state
                    .mounted_exfat
                    .iter()
                    .find(|(p, _)| *p == mount_path_owned)
                    .map(|(_, fs)| fs)
                    .ok_or(FsError::IoError)?;
                let exfat = exfat.lock_inner();
                let r = resolve_exfat_path(&exfat, relative_path, false)?;
                if !r.is_symlink {
                    return Err(FsError::InvalidPath);
                }
                return exfat.readlink(r.inode, r.size);
            }
            FsType::CoreFs => {
                let driver = state
                    .corefs_for_mount(mount_path)
                    .ok_or(FsError::NotFound)?;
                let rel = if relative_path.is_empty() {
                    "/"
                } else {
                    relative_path
                };
                let st = Filesystem::stat(driver, rel)?;
                if !st.is_symlink {
                    return Err(FsError::InvalidPath);
                }
                let (inode, _, _) = Filesystem::lookup(driver, rel)?;
                return Filesystem::readlink(driver, inode);
            }
            FsType::Fuse => {
                let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
                let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
                let (attr, _u32, ino_u64) = fuse_resolve_path(&session, session_id, relative_path)?;
                if attr.kind != 3 {
                    return Err(FsError::InvalidPath);
                }
                let req = fuse_proto::Request::Readlink { ino: ino_u64 };
                let reply = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
                return match reply {
                    fuse_proto::Reply::Readlink(t) => Ok(t),
                    _ => Err(FsError::IoError),
                };
            }
            _ => {}
        }
    }

    if let Some(exfat_drv) = state.exfat_fs.as_ref() {
        let exfat_guard = exfat_drv.lock_inner();
        let exfat = &*exfat_guard;
        // Resolve all path components EXCEPT the final one
        let r = resolve_exfat_path(exfat, path, false)?;
        if !r.is_symlink {
            return Err(FsError::InvalidPath); // Not a symlink
        }
        return exfat.readlink(r.inode, r.size);
    }
    if let Some(driver) = state.corefs_driver.as_ref() {
        let driver = driver.as_ref();
        let st = Filesystem::stat(driver, path)?;
        if !st.is_symlink {
            return Err(FsError::InvalidPath);
        }
        let (inode, _, _) = Filesystem::lookup(driver, path)?;
        return Filesystem::readlink(driver, inode);
    }
    Err(FsError::PermissionDenied)
}

/// Get (uid, gid, mode) for a path. Returns defaults for non-exFAT filesystems.
pub fn get_permissions(path: &str) -> Result<(u16, u16, u16), FsError> {
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        let st = volume.node(rel)?.stat();
        return Ok((st.uid, st.gid, st.mode));
    }
    let path = route.backing(path)?;
    // Virtual paths always have root/full-access
    if path == "/dev" || path.starts_with("/dev/") || path == "/mnt" || path.starts_with("/mnt/") {
        return Ok((0, 0, 0xFFF));
    }

    // --- Generic root-FS dispatch via Filesystem::stat (Phase 6 Step 6).
    //
    // Previously: exFAT used its inherent `get_permissions(path)`, CoreFS
    // used `Filesystem::stat(path)`, FAT/NTFS fell through to defaults.
    // All three now derive from `stat(path)`, which carries uid/gid/mode
    // when the driver populates them (ExFat: dirent, CoreFS: inode
    // metadata; FAT/NTFS return the trait's `0o777` default).
    if let Some(plan) = prepare_detached_stat(path, true) {
        match execute_detached_stat(&plan) {
            Ok(st) => return Ok((st.uid, st.gid, st.mode)),
            // Never fall back to full access for a shared file.
            Err(FsError::HardLink(_)) => {
                let st = links::following(path, |path| stat_backing(path, true))?;
                return Ok((st.uid, st.gid, st.mode));
            }
            Err(_) => {}
        }
    } else {
        let q = if path.is_empty() { "/" } else { path };
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::NotFound)?;
        if let Some(driver) = state.root_fs() {
            if let Ok(st) = driver.stat(q) {
                return Ok((st.uid, st.gid, st.mode));
            }
        }
    }

    // FAT16 / other: no permission support
    Ok((0, 0, 0xFFF))
}

/// Obtain an attached exFAT path for a metadata-only descriptor operation.
pub(crate) fn path_for_times(fd: FileDescriptor, directory: bool) -> Result<String, FsError> {
    path_for_metadata(fd, directory, true)
}

/// Never apply descriptor operations to a replacement at a retired path.
pub(crate) fn path_for_metadata(fd: FileDescriptor, directory: bool, exfat_only: bool) -> Result<String, FsError> {
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    let file = state.open_files.get(fd as usize).and_then(Option::as_ref).ok_or(FsError::BadFd)?;
    if file.name_gone() {
        return Err(FsError::NotFound);
    }
    if directory && file.file_type != FileType::Directory {
        return Err(FsError::NotADirectory);
    }
    if exfat_only && !matches!(file.fs_id, 3 | 6) {
        return Err(FsError::NotSupported);
    }
    let path = String::from(file.name());
    let pin = file.mount_pin.clone();
    drop(vfs);
    tmpfs::disk_name(path, pin)
}

/// Update the directory entry itself. The caller has already resolved links
/// in its own namespace. Do not follow a second, native link at the leaf.
pub(crate) fn set_times(
    path: &str,
    change: TimeUpdate,
    checked_permissions: (u16, u16, u16),
) -> Result<FileTimes, FsError> {
    confinement::change(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.writable_node(rel)?.set_times(change, checked_permissions);
    }
    let path = route.writable(path)?;
    protected::change(path)?;
    foreign::set_times(path)?;
    if esp::volume(path).is_some() {
        return Err(FsError::NotSupported);
    }
    links::following(path, |path| set_stored_times(path, change, checked_permissions))
}

fn set_stored_times(
    path: &str,
    change: TimeUpdate,
    checked_permissions: (u16, u16, u16),
) -> Result<FileTimes, FsError> {
    let Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path: relative, .. })
        = prepare_detached_stat(path, false)
    else {
        return Err(FsError::NotSupported);
    };
    if relative == "/" {
        return Err(FsError::NotSupported);
    }
    // A later close must not overwrite an explicit mtime with the timestamp
    // of an earlier buffered write. No global VFS lock during disk I/O.
    sync_open_exfat_path(path, false)?;
    let times = driver.lock_inner().set_times(&relative, change, checked_permissions)?;
    let mut vfs = vfs_lock();
    if let Some(state) = vfs.as_mut() {
        for file in state.open_files.iter_mut().flatten() {
            if matches!(file.fs_id, 3 | 6) && !file.path_retired && file.path == path {
                file.times = times;
            }
        }
    }
    Ok(times)
}

/// Set the mode bits for a path.
pub fn set_mode(path: &str, mode: u16) -> Result<(), FsError> {
    confinement::change(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        return volume.writable_node(rel)?.chmod(mode);
    }
    let path = route.writable(path)?;
    protected::change(path)?;
    foreign::set_mode(path)?;
    links::following(path, |path| {
        set_stored_mode(path, mode)?;
        let mut vfs = vfs_lock();
        if let Some(state) = vfs.as_mut() {
            for file in state.open_files.iter_mut().flatten() {
                if !file.path_retired && file.path == path {
                    file.mode = mode;
                }
            }
        }
        Ok(())
    })
}

fn set_stored_mode(path: &str, mode: u16) -> Result<(), FsError> {
    if esp::volume(path).is_some() {
        return Err(FsError::PermissionDenied);
    }
    if let Some(plan) = prepare_detached_attrs(path, DetachedAttrsOp::Mode(mode))? {
        return execute_detached_attrs(plan);
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::NotFound)?;

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        if mnt_fs_type == FsType::CoreFs {
            let driver = state
                .corefs_for_mount(mount_path)
                .ok_or(FsError::NotFound)?;
            let rel = if relative_path.is_empty() {
                "/"
            } else {
                relative_path
            };
            let (inode, _, _) = Filesystem::lookup(driver, rel)?;
            return driver.set_mode(inode, mode as u32);
        }
        if mnt_fs_type == FsType::Fuse {
            let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
            let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
            let (_attr, _u32, ino_u64) = fuse_resolve_path(&session, session_id, relative_path)?;
            let req = fuse_proto::Request::Setattr {
                ino: ino_u64,
                attr: fuse_proto::PartialAttr {
                    mode: Some(crate::fs::permissions::posix::decode(mode).unwrap_or(mode) as u32),
                    ..Default::default()
                },
            };
            let _ = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            return Ok(());
        }
        // SMB and other mounts without chmod own their permissions. Never
        // forward the local mode to a same-named entry on the root volume.
        return Err(FsError::NotSupported);
    }

    // --- Generic root-FS dispatch (Phase 6 Step 6). ---
    state
        .root_fs()
        .ok_or(FsError::PermissionDenied)?
        .set_mode_by_path(path, mode)
}

/// Set the owner (uid, gid) for a path.
pub fn set_owner(path: &str, uid: u16, gid: u16) -> Result<(), FsError> {
    confinement::change(path)?;
    let route = tmpfs::route(path);
    if let tmpfs::Route::Ram(volume, rel) = &route {
        let st = volume.writable_node(rel)?.stat();
        return if st.uid == uid && st.gid == gid { Ok(()) } else { Err(FsError::PermissionDenied) };
    }
    let path = route.writable(path)?;
    protected::change(path)?;
    foreign::set_owner(path, uid, gid)?;
    if esp::volume(path).is_some() {
        return Err(FsError::PermissionDenied);
    }
    links::following(path, |path| set_stored_owner(path, uid, gid))
}

fn set_stored_owner(path: &str, uid: u16, gid: u16) -> Result<(), FsError> {
    if let Some(plan) = prepare_detached_attrs(path, DetachedAttrsOp::Owner { uid, gid })? {
        return execute_detached_attrs(plan);
    }

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::NotFound)?;

    if let Some((mount_path, relative_path, mnt_fs_type)) = find_submount(path, &state.mount_points)
    {
        if mnt_fs_type == FsType::CoreFs {
            let driver = state
                .corefs_for_mount(mount_path)
                .ok_or(FsError::NotFound)?;
            let rel = if relative_path.is_empty() {
                "/"
            } else {
                relative_path
            };
            let (inode, _, _) = Filesystem::lookup(driver, rel)?;
            return driver.set_owner(inode, uid as u32, gid as u32);
        }
        if mnt_fs_type == FsType::Fuse {
            let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
            let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;
            let (_attr, _u32, ino_u64) = fuse_resolve_path(&session, session_id, relative_path)?;
            let req = fuse_proto::Request::Setattr {
                ino: ino_u64,
                attr: fuse_proto::PartialAttr {
                    uid: Some(uid as u32),
                    gid: Some(gid as u32),
                    ..Default::default()
                },
            };
            let _ = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            return Ok(());
        }
    }

    // --- Generic root-FS dispatch (Phase 6 Step 6). ---
    state
        .root_fs()
        .ok_or(FsError::PermissionDenied)?
        .set_owner_by_path(path, uid, gid)
}

/// Returns `true` if the root filesystem is ISO 9660 (live-CD / read-only boot).
/// Used by the permission system to skip persisted-permission checks.
pub fn root_is_iso9660() -> bool {
    let vfs = vfs_lock();
    if let Some(ref state) = *vfs {
        state
            .mount_points
            .iter()
            .any(|mp| mp.path == "/" && mp.fs_type == FsType::Iso9660)
    } else {
        false
    }
}

/// Logical sector and allocation unit sizes in bytes for a mounted volume.
pub fn allocation_geometry(path: &str) -> Option<(u32, u32)> {
    let vfs = vfs_lock();
    let state = vfs.as_ref()?;
    let mp = state.mount_points.iter().find(|mp| mp.path == path)?;
    match mp.fs_type {
        FsType::ExFat => {
            let driver = if path == "/" {
                state.exfat_fs.as_ref()?
            } else {
                &state.mounted_exfat.iter().find(|(mnt, _)| mnt == path)?.1
            };
            // The exFAT mount code accepts only 512-byte logical sectors.
            Some((512, driver.cluster_bytes()))
        }
        FsType::Fat => {
            let fat = state.fat_fs.as_ref()?.lock_inner();
            let sector = fat.bytes_per_sector as u32;
            Some((sector, sector * fat.sectors_per_cluster as u32))
        }
        FsType::Iso9660 => Some((2048, 2048)),
        FsType::CoreFs => Some((512, corefs_core::storage::ondisk::layout::BLOCK_SIZE as u32)),
        _ => None,
    }
}

/// Get filesystem statistics for a mount point path.
/// Returns `None` if the path is not a valid mount point or no stats available.
///
/// Lock discipline: the global VFS lock is only held to *collect* per-mount
/// sources (cheap field reads and Arc clones). Anything that can block —
/// CoreFS internals, FUSE round-trips to userspace — runs after the guard is
/// dropped. exFAT answers from a lock-free snapshot: waiting on its inner
/// lock here used to stall the entire VFS for the duration of concurrent
/// write I/O (Surf asset bursts → multi-hundred-ms "VFS lock held").
pub fn statfs(path: &str) -> Option<StatFs> {
    if let Some(tmpfs::Route::Ram(volume, _)) = tmpfs::squashfs::route(path) {
        let q = &volume.quota;
        let size = ((q.max_pages - q.free_pages()) * tmpfs::PAGE) as u64;
        return Some(StatFs { total_bytes: size, used_bytes: size, free_bytes: 0 });
    }
    if let Some((drive, _)) = fat_drive::volume(path) {
        return Some(fat_drive::space(&drive));
    }
    if let Some((driver, _)) = esp::volume(path) {
        return Some(driver.lock().stats());
    }
    enum StatfsSource {
        Ready(StatFs),
        CoreFs(alloc::sync::Arc<crate::fs::corefs::CoreFsDriver>),
        Fuse(alloc::sync::Arc<crate::fs::fuse::FuseSession>),
    }

    let mut sources: Vec<StatfsSource> = Vec::new();
    {
        let vfs = vfs_lock();
        let state = vfs.as_ref()?;

        // Try all mount points matching the path (there can be multiple, e.g.
        // a failed disk mount + a successful ISO mount both at "/").
        for mp in state.mount_points.iter().filter(|mp| mp.path == path) {
            let source = match mp.fs_type {
                FsType::ExFat => {
                    let drv = if path == "/" || path.is_empty() {
                        state.exfat_fs.clone()
                    } else {
                        state
                            .mounted_exfat
                            .iter()
                            .find(|(mnt_path, _)| mnt_path == path)
                            .map(|(_, fs)| fs.clone())
                    };
                    drv.map(|drv| {
                        let (total, free) = drv.cached_stats();
                        StatfsSource::Ready(StatFs {
                            total_bytes: total,
                            used_bytes: total.saturating_sub(free),
                            free_bytes: free,
                        })
                    })
                }
                FsType::Iso9660 => state.iso9660_fs.as_ref().map(|iso| {
                    let total = iso.total_blocks as u64 * 2048;
                    StatfsSource::Ready(StatFs {
                        total_bytes: total,
                        used_bytes: total,
                        free_bytes: 0,
                    })
                }),
                // NTFS/FAT report immutable volume geometry only; the inner
                // lock is taken for plain field reads, not I/O.
                FsType::Ntfs => state.ntfs_fs.as_ref().map(|drv| {
                    let ntfs = drv.lock_inner();
                    let total = ntfs.total_sectors as u64 * 512;
                    StatfsSource::Ready(StatFs {
                        total_bytes: total,
                        used_bytes: total,
                        free_bytes: 0,
                    })
                }),
                FsType::Fat => state.fat_fs.as_ref().map(|drv| {
                    let fat = drv.lock_inner();
                    let cluster_bytes =
                        fat.sectors_per_cluster as u64 * fat.bytes_per_sector as u64;
                    let total = fat.total_clusters as u64 * cluster_bytes;
                    StatfsSource::Ready(StatFs {
                        total_bytes: total,
                        used_bytes: total,
                        free_bytes: 0,
                    })
                }),
                FsType::Smb => state.smbfs.iter().find(|(mount,smb)|mount==path && smb.visible_to(crate::task::scheduler::current_thread_uid())).and_then(|(_,smb)|smb.cached_volume_stats()).map(|(total,free)|StatfsSource::Ready(StatFs{total_bytes:total,free_bytes:free,used_bytes:total.saturating_sub(free)})),
                FsType::DevFs | FsType::Overlay => None,
                FsType::CoreFs => {
                    let drv = if path == "/" {
                        if state.root_fs_type == Some(FsType::CoreFs) {
                            state.corefs_driver.clone()
                        } else {
                            None
                        }
                    } else {
                        state
                            .mounted_corefs
                            .iter()
                            .find(|(mnt_path, _)| mnt_path == path)
                            .map(|(_, drv)| drv.clone())
                    };
                    drv.map(StatfsSource::CoreFs)
                }
                FsType::Fuse => fuse_session_id_for(state, mp.path.as_str())
                    .and_then(crate::fs::fuse::session)
                    .map(StatfsSource::Fuse),
            };
            if let Some(source) = source {
                sources.push(source);
            }
        }
    } // ← global VFS lock dropped before any potentially blocking work

    for source in sources {
        let result = match source {
            StatfsSource::Ready(stats) => Some(stats),
            StatfsSource::CoreFs(driver) => {
                driver.statfs().ok().map(|(total, used, free)| StatFs {
                    total_bytes: total,
                    used_bytes: used,
                    free_bytes: free,
                })
            }
            StatfsSource::Fuse(session) => {
                let req = fuse_proto::Request::Statfs;
                crate::fs::fuse::fuse_call(&session, &req)
                    .ok()
                    .and_then(|reply| match reply {
                        fuse_proto::Reply::Statfs(s) => Some(s),
                        _ => None,
                    })
                    .map(|s| {
                        let total = s.blocks.saturating_mul(s.bsize as u64);
                        let free = s.bfree.saturating_mul(s.bsize as u64);
                        let used = total.saturating_sub(free);
                        StatFs {
                            total_bytes: total,
                            used_bytes: used,
                            free_bytes: free,
                        }
                    })
            }
        };
        if result.is_some() {
            return result;
        }
    }
    None
}

/// List all current mount points. Returns Vec of (mount_path, fs_type_name, device_id).
///
/// `device_id` is the blockdev ID as reported to userspace. For mounts other
/// than `/` it comes straight from the MountPoint. The root mount is set up
/// at boot with a placeholder device_id, so we substitute the resolved root
/// blockdev ID (recorded via `set_root_blockdev_id()`) when available.
/// Is one of these volumes mounted?
#[cfg(target_arch = "x86_64")]
pub(crate) fn mounted(ids: &[u32]) -> bool {
    vfs_lock().as_ref().is_some_and(|s| s.mount_points.iter().any(|m| {
        matches!(m.fs_type, FsType::ExFat | FsType::CoreFs | FsType::Fat | FsType::Ntfs | FsType::Iso9660)
            && ids.contains(&m.device_id)
    }))
}

pub fn list_mounts() -> Vec<(String, &'static str, u32)> {
    let uid = crate::task::scheduler::current_thread_uid();
    let vfs = vfs_lock();
    let root_id = root_blockdev_id().map(|v| v as u32);
    if let Some(ref state) = *vfs {
        state
            .mount_points
            .iter()
            .filter(|mp|mp.fs_type!=FsType::Smb || state.smbfs.iter()
                .any(|(path,smb)| *path==mp.path && smb.visible_to(uid)))
            .map(|mp| {
                let fs_name = match mp.fs_type {
                    FsType::ExFat => "exfat",
                    FsType::Fat => "fat16",
                    FsType::Iso9660 => "iso9660",
                    FsType::Ntfs => "ntfs",
                    FsType::DevFs => "devfs",
                    FsType::Smb => "smb",
                    FsType::Overlay => "overlay",
                    FsType::CoreFs => "corefs",
                    FsType::Fuse => "fuse",
                };
                let dev = if mp.fs_type == FsType::Iso9660 {
                    mp.device_id
                } else if mp.path == "/" {
                    root_id.unwrap_or(mp.device_id)
                } else {
                    mp.device_id
                };
                (mp.path.clone(), fs_name, dev)
            })
            .chain(tmpfs::squashfs::list())
            .collect()
    } else {
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// FUSE dispatch helpers
// ---------------------------------------------------------------------------

use corefs_fuse_proto as fuse_proto;

/// Findet die Session-ID (device_id) eines FUSE-Mounts am gegebenen mount_path.
fn fuse_session_id_for(state: &VfsState, mount_path: &str) -> Option<u32> {
    state
        .mount_points
        .iter()
        .find(|m| m.path == mount_path && m.fs_type == FsType::Fuse)
        .map(|m| m.device_id)
}

/// Fehler-Mapping vom FuseCallError-Helper in [`FsError`].
fn fuse_err(e: crate::fs::fuse::FuseCallError) -> FsError {
    crate::fs::fuse::fuse_call_error_to_fs_error(e)
}

/// Löst einen Pfad relativ zum Mount-Root auf — Komponente für Komponente via
/// `Lookup`-Requests — und liefert das `Attr` samt VFS-u32-Inode und FUSE-u64.
/// Ein leerer/`"/"`-Pfad liefert den Root (Inode=1, via `Getattr`).
fn fuse_resolve_path(
    session: &crate::fs::fuse::FuseSession,
    session_id: u32,
    rel_path: &str,
) -> Result<(fuse_proto::Attr, u32, u64), FsError> {
    let trimmed = rel_path.trim_start_matches('/').trim_end_matches('/');
    // Root case
    if trimmed.is_empty() {
        let req = fuse_proto::Request::Getattr { ino: 1 };
        let reply = crate::fs::fuse::fuse_call(session, &req).map_err(fuse_err)?;
        let attr = match reply {
            fuse_proto::Reply::Getattr(a) => a,
            _ => return Err(FsError::IoError),
        };
        return Ok((attr, 1u32, 1u64));
    }
    // Walk components.
    let mut parent_u64: u64 = 1;
    let mut last_attr: Option<fuse_proto::Attr> = None;
    let mut last_u32: u32 = 1;
    for comp in trimmed.split('/') {
        if comp.is_empty() {
            continue;
        }
        let req = fuse_proto::Request::Lookup {
            parent: parent_u64,
            name: String::from(comp),
        };
        let reply = crate::fs::fuse::fuse_call(session, &req).map_err(fuse_err)?;
        let attr = match reply {
            fuse_proto::Reply::Lookup(a) => a,
            _ => return Err(FsError::IoError),
        };
        last_u32 = crate::fs::fuse::inode_map::intern(session_id, attr.ino);
        parent_u64 = attr.ino;
        last_attr = Some(attr);
    }
    let attr = last_attr.ok_or(FsError::NotFound)?;
    Ok((attr, last_u32, attr.ino))
}

/// Mappt einen kernel-VFS-Pfad in den Mount-relativen Pfad plus Eltern-Inode-u64.
fn fuse_split_parent_name<'a>(rel: &'a str) -> Result<(&'a str, &'a str), FsError> {
    let trimmed = rel.trim_end_matches('/');
    let trimmed = if trimmed.is_empty() { "/" } else { trimmed };
    match trimmed.rfind('/') {
        Some(0) => Ok(("/", &trimmed[1..])),
        Some(pos) => Ok((&trimmed[..pos], &trimmed[pos + 1..])),
        None => Ok(("/", trimmed)),
    }
}

/// Öffnet einen FUSE-Eintrag: Attr auflösen, `Request::Open` an Daemon,
/// neuen OpenFile-Slot anlegen. Die `fh` (FileHandle vom Daemon) wird in
/// `parent_cluster` geparkt (cast u64→u32; Daemons geben typ. kleine ids).
fn fuse_open_entry(
    state: &mut VfsState,
    mount_path: &str,
    rel_path: &str,
    flags: FileFlags,
    full_path: &str,
    mode: Option<u16>,
) -> Result<FileDescriptor, FsError> {
    let session_id = fuse_session_id_for(state, mount_path).ok_or(FsError::IoError)?;
    let session = crate::fs::fuse::session(session_id).ok_or(FsError::NotFound)?;

    // Try to resolve; on NotFound + create, issue Create.
    let resolve = fuse_resolve_path(&session, session_id, rel_path);
    let (attr, fh) = match resolve {
        Ok((attr, _u32, ino_u64)) => {
            // Open-Call
            let req = fuse_proto::Request::Open {
                ino: ino_u64,
                flags: 0,
            };
            let reply = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            match reply {
                fuse_proto::Reply::Open { fh, .. } => (attr, fh),
                _ => return Err(FsError::IoError),
            }
        }
        Err(FsError::NotFound) if flags.create => {
            let (parent_rel, name) = fuse_split_parent_name(rel_path)?;
            let (_p_attr, _p_u32, parent_u64) =
                fuse_resolve_path(&session, session_id, parent_rel)?;
            let req = fuse_proto::Request::Create {
                parent: parent_u64,
                name: String::from(name),
                mode: mode.and_then(crate::fs::permissions::posix::decode).unwrap_or(0o644) as u32,
                flags: 0,
            };
            let reply = crate::fs::fuse::fuse_call(&session, &req).map_err(fuse_err)?;
            match reply {
                fuse_proto::Reply::Create { attr, fh, .. } => {
                    let _ = crate::fs::fuse::inode_map::intern(session_id, attr.ino);
                    (attr, fh)
                }
                _ => return Err(FsError::IoError),
            }
        }
        Err(e) => return Err(e),
    };

    let inode_u32 = crate::fs::fuse::inode_map::intern(session_id, attr.ino);
    let slot_id = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
    let position = if flags.append { attr.size } else { 0 };
    let file = OpenFile {
        dos_attrs: 0,
        mount_pin: None,
        path_retired: false,
        link: None,
        mode: crate::fs::permissions::posix::encode(
            attr.mode as u16,
            crate::fs::fuse::attr_kind_to_file_type(attr.kind) == FileType::Directory,
        ),
        times: FileTimes::default(),
        fd: slot_id,
        path: String::from(full_path),
        file_type: crate::fs::fuse::attr_kind_to_file_type(attr.kind),
        flags,
        position,
        size: attr.size,
        fs_id: 9, // FUSE
        inode: inode_u32,
        parent_cluster: (fh & 0xFFFF_FFFF) as u32, // repurpose: low-32 of fh
        refcount: 1,
        seek_cache_offset: (fh >> 32) & 0xFFFF_FFFF, // repurpose: high-32 of fh
        seek_cache_cluster: session_id,
        entry_dirty: false,
        append_buffer_offset: 0,
        append_buffer: Vec::new(),
        advisory_lock: None,
        lock_cookie: 0,
        ofd_locks: Vec::new(),
        listing: None,
        #[cfg(target_arch = "x86_64")]
        shm: None,
        tmpfs: None,
        readahead: ReadAheadState::new(position),
    };
    state.open_files[slot_id as usize] = Some(file);
    Ok(slot_id)
}

/// Rekonstruiert die FUSE-`fh` (u64) aus einem OpenFile-Slot.
fn fuse_fh_of(file: &OpenFile) -> u64 {
    ((file.seek_cache_offset as u64) << 32) | (file.parent_cluster as u64)
}

/// Liefert `(session_id, session)` für eine OpenFile mit `fs_id == 9`.
fn fuse_session_of(file: &OpenFile) -> Result<(u32, Arc<crate::fs::fuse::FuseSession>), FsError> {
    let sid = file.seek_cache_cluster;
    let s = crate::fs::fuse::session(sid).ok_or(FsError::NotFound)?;
    Ok((sid, s))
}
