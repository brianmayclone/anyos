//! FAT12/16/32 filesystem driver with VFAT long filename (LFN) support.
//!
//! Submodules:
//! - [`bpb`]: Boot Parameter Block structures and constants
//! - [`datetime`]: DOS datetime conversion
//! - [`lfn`]: VFAT long filename support
//! - [`table`]: FAT table operations (cluster allocation, chain management)
//! - [`file`]: File read/write operations
//! - [`dir`]: Directory operations (listing, lookup, create, delete)
//! - [`volume`]: Reads USB sticks and memory cards, whose content is not trusted

pub mod bpb;
pub mod datetime;
mod dir;
pub(crate) mod esp;
mod file;
pub mod lfn;
mod table;
pub(crate) mod volume;

#[allow(unused_imports)]
pub use bpb::*;
pub use datetime::{dos_datetime_to_unix, unix_to_dos_datetime};
pub use file::FileReadPlan;

use crate::fs::vfs::FsError;
use alloc::vec;
use alloc::vec::Vec;

/// In-memory representation of a mounted FAT filesystem with cached BPB parameters.
pub struct FatFs {
    pub device_id: u32,
    pub fat_type: FatType,
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub first_data_sector: u32,
    pub root_dir_sectors: u32,
    pub first_fat_sector: u32,
    pub first_root_dir_sector: u32,
    pub total_clusters: u32,
    pub partition_start_lba: u32,
    /// FAT size in sectors (works for FAT12/16/32).
    pub fat_size: u32,
    pub num_fats: u32,
    /// FAT32: root directory start cluster (0 for FAT12/16).
    pub root_cluster: u32,
    /// FAT32: FSInfo sector number (0 for FAT12/16).
    pub fsinfo_sector: u32,
    /// Cached FAT table in memory for fast cluster chain lookups.
    /// For FAT12/16: entire FAT. For FAT32: entire FAT (up to ~4 MB).
    pub(crate) fat_cache: Vec<u8>,
}

/// FAT variant detected from the cluster count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatType {
    /// FAT12 (fewer than 4085 clusters).
    Fat12,
    /// FAT16 (4085 to 65524 clusters).
    Fat16,
    /// FAT32 (65525 or more clusters).
    Fat32,
}

impl FatFs {
    /// Create a new FAT filesystem by reading the BPB from the ATA device.
    /// Supports FAT12, FAT16, and FAT32 (including extended BPB fields).
    pub fn new(device_id: u32, partition_start_lba: u32) -> Result<Self, FsError> {
        let mut buf = [0u8; 512];
        if !Self::storage_read_sectors(device_id, partition_start_lba, 1, &mut buf) {
            crate::serial_verbose_println!(
                "  FAT: Failed to read boot sector at LBA {}",
                partition_start_lba
            );
            return Err(FsError::IoError);
        }

        let bytes_per_sector = u16::from_le_bytes([buf[11], buf[12]]) as u32;
        let sectors_per_cluster = buf[13] as u32;
        let reserved_sectors = u16::from_le_bytes([buf[14], buf[15]]) as u32;
        let num_fats = buf[16] as u32;
        let root_entry_count = u16::from_le_bytes([buf[17], buf[18]]) as u32;
        let total_sectors_16 = u16::from_le_bytes([buf[19], buf[20]]) as u32;
        let fat_size_16 = u16::from_le_bytes([buf[22], buf[23]]) as u32;
        let total_sectors_32 = u32::from_le_bytes([buf[32], buf[33], buf[34], buf[35]]);

        // FAT32 extended BPB fields (only valid when fat_size_16 == 0)
        let fat_size_32 = u32::from_le_bytes([buf[36], buf[37], buf[38], buf[39]]);
        let fat_size = if fat_size_16 != 0 {
            fat_size_16
        } else {
            fat_size_32
        };

        let total_sectors = if total_sectors_16 != 0 {
            total_sectors_16
        } else {
            total_sectors_32
        };

        if bytes_per_sector != 512 {
            crate::serial_verbose_println!("  FAT: Unsupported sector size: {}", bytes_per_sector);
            return Err(FsError::IoError);
        }
        if sectors_per_cluster == 0 || fat_size == 0 {
            crate::serial_verbose_println!(
                "  FAT: Invalid BPB (spc={}, fat_size={})",
                sectors_per_cluster,
                fat_size
            );
            return Err(FsError::IoError);
        }

        let root_dir_sectors = (root_entry_count * 32 + bytes_per_sector - 1) / bytes_per_sector;
        let first_fat_sector = reserved_sectors;
        let first_root_dir_sector = reserved_sectors + num_fats * fat_size;
        let first_data_sector = first_root_dir_sector + root_dir_sectors;
        let data_sectors = total_sectors - first_data_sector;
        let total_clusters = data_sectors / sectors_per_cluster;

        let fat_type = if total_clusters < 4085 {
            FatType::Fat12
        } else if total_clusters < 65525 {
            FatType::Fat16
        } else {
            FatType::Fat32
        };

        // FAT32-specific fields
        let root_cluster = if fat_type == FatType::Fat32 {
            u32::from_le_bytes([buf[44], buf[45], buf[46], buf[47]])
        } else {
            0
        };
        let fsinfo_sector = if fat_type == FatType::Fat32 {
            u16::from_le_bytes([buf[48], buf[49]]) as u32
        } else {
            0
        };

        let oem = core::str::from_utf8(&buf[3..11]).unwrap_or("?");

        crate::serial_verbose_println!(
            "[OK] FAT{} filesystem: {} clusters, {} sec/cluster, OEM='{}'",
            match fat_type {
                FatType::Fat12 => "12",
                FatType::Fat16 => "16",
                FatType::Fat32 => "32",
            },
            total_clusters,
            sectors_per_cluster,
            oem.trim(),
        );
        if fat_type == FatType::Fat32 {
            crate::serial_verbose_println!(
                "  FAT32: root_cluster={}, fsinfo_sector={}, fat_size={} sectors",
                root_cluster,
                fsinfo_sector,
                fat_size,
            );
        }
        crate::serial_verbose_println!(
            "  FAT: first_fat={}, root_dir={}, data={}, total_sectors={}",
            first_fat_sector,
            first_root_dir_sector,
            first_data_sector,
            total_sectors
        );

        // Cache the entire FAT table in memory for fast cluster chain lookups.
        // FAT16: ~64 KB typical. FAT32: up to ~4 MB for a 4 GB disk (4KB clusters).
        let fat_cache_size = (fat_size * 512) as usize;
        if fat_cache_size > 8 * 1024 * 1024 {
            crate::serial_verbose_println!(
                "  FAT: FAT table too large to cache ({} KB)",
                fat_cache_size / 1024
            );
            return Err(FsError::IoError);
        }
        let mut fat_cache = vec![0u8; fat_cache_size];
        let abs_fat_lba = partition_start_lba + first_fat_sector;
        if !Self::storage_read_sectors(device_id, abs_fat_lba, fat_size, &mut fat_cache) {
            crate::serial_verbose_println!("  FAT: Failed to cache FAT table");
            return Err(FsError::IoError);
        }
        crate::serial_verbose_println!(
            "  FAT: cached {} KB FAT table in memory",
            fat_cache_size / 1024
        );

        Ok(FatFs {
            device_id,
            fat_type,
            bytes_per_sector,
            sectors_per_cluster,
            first_data_sector,
            root_dir_sectors,
            first_fat_sector,
            first_root_dir_sector,
            total_clusters,
            partition_start_lba,
            fat_size,
            num_fats,
            root_cluster,
            fsinfo_sector,
            fat_cache,
        })
    }

    // =================================================================
    // Low-level I/O (shared by all submodules)
    // =================================================================

    /// Arch-abstracted storage read. Returns `false` on ARM64 (no storage driver yet).
    #[cfg(target_arch = "x86_64")]
    fn storage_read_sectors(disk_id: u32, abs_lba: u32, count: u32, buf: &mut [u8]) -> bool {
        crate::drivers::storage::read_sectors_on_disk(disk_id as u8, abs_lba, count, buf)
    }

    #[cfg(target_arch = "aarch64")]
    fn storage_read_sectors(_disk_id: u32, abs_lba: u32, count: u32, buf: &mut [u8]) -> bool {
        crate::drivers::arm::storage::read_sectors(abs_lba, count, buf)
    }

    /// Arch-abstracted storage write.
    #[cfg(target_arch = "x86_64")]
    fn storage_write_sectors(disk_id: u32, abs_lba: u32, count: u32, buf: &[u8]) -> bool {
        crate::drivers::storage::write_sectors_on_disk(disk_id as u8, abs_lba, count, buf)
    }

    #[cfg(target_arch = "aarch64")]
    fn storage_write_sectors(_disk_id: u32, abs_lba: u32, count: u32, buf: &[u8]) -> bool {
        crate::drivers::arm::storage::write_sectors(abs_lba, count, buf)
    }

    pub(crate) fn read_sectors(
        &self,
        relative_lba: u32,
        count: u32,
        buf: &mut [u8],
    ) -> Result<(), FsError> {
        let abs_lba = self.partition_start_lba + relative_lba;
        if !Self::storage_read_sectors(self.device_id, abs_lba, count, buf) {
            return Err(FsError::IoError);
        }
        Ok(())
    }

    pub(crate) fn write_sectors(
        &self,
        relative_lba: u32,
        count: u32,
        buf: &[u8],
    ) -> Result<(), FsError> {
        let abs_lba = self.partition_start_lba + relative_lba;
        if !Self::storage_write_sectors(self.device_id, abs_lba, count, buf) {
            return Err(FsError::IoError);
        }
        Ok(())
    }

    pub(crate) fn cluster_to_lba(&self, cluster: u32) -> u32 {
        self.first_data_sector + (cluster - 2) * self.sectors_per_cluster
    }

    pub(crate) fn read_cluster(&self, cluster: u32, buf: &mut [u8]) -> Result<usize, FsError> {
        let lba = self.cluster_to_lba(cluster);
        let size = self.sectors_per_cluster * 512;
        self.read_sectors(lba, self.sectors_per_cluster, &mut buf[..size as usize])?;
        Ok(size as usize)
    }

    pub(crate) fn write_cluster(&self, cluster: u32, data: &[u8]) -> Result<(), FsError> {
        let lba = self.cluster_to_lba(cluster);
        let cluster_size = (self.sectors_per_cluster * 512) as usize;
        if data.len() >= cluster_size {
            self.write_sectors(lba, self.sectors_per_cluster, &data[..cluster_size])
        } else {
            let mut buf = vec![0u8; cluster_size];
            buf[..data.len()].copy_from_slice(data);
            self.write_sectors(lba, self.sectors_per_cluster, &buf)
        }
    }
}

// ===========================================================================
// FatFsDriver — `Filesystem`-Trait-Adapter um die bestehende `FatFs`.
// ===========================================================================
//
// Phase 6 Step 4 of the FS-Abstraktion (memory/phase6-fs-abstraction-plan.md).
// Mirrors the ExFatFsDriver pattern: Mutex-wrapped inner FS, trait
// methods delegate to the cluster-based inherent fns.
//
// Scope (read path + minimal metadata):
//   * lookup, read, readdir   — direct mappings (FAT inode == cluster)
//   * stat                    — wraps stat_path, returns POSIX-default
//                               permissions (FAT has no native uid/gid/mode)
//   * sync                    — no-op (FAT writes-through, no metadata cache)
//   * read_only               — false
//
// Stubbed (PermissionDenied) — same rationale as ExFatFsDriver: the
// inherent write/create/delete/truncate/rename APIs key off
// (parent_cluster, name) or take an `old_size` and don't map 1:1 to the
// trait's (inode, …) shape without an inode↔directory-position cache.
// statfs is also deferred — FatFs has no cheap free-cluster summariser.

use crate::fs::file::{DirEntry, FileType};
use crate::fs::vfs::{Filesystem, StatResult};
use crate::sync::mutex::Mutex;

/// Trait-shaped wrapper around [`FatFs`].
pub struct FatFsDriver {
    inner: Mutex<FatFs>,
}

impl FatFsDriver {
    /// Construct a driver from an already-mounted [`FatFs`].
    pub fn new(fs: FatFs) -> Self {
        Self {
            inner: Mutex::new(fs),
        }
    }

    /// Borrow the inner FS — escape hatch for the legacy VFS direct
    /// call paths until the VfsState refactor (Phase 6 Step 6).
    pub fn lock_inner(&self) -> crate::sync::mutex::MutexGuard<'_, FatFs> {
        self.inner.lock()
    }
}

impl Filesystem for FatFsDriver {
    fn read(&self, inode: u32, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        // FAT exposes inode == start_cluster directly (no encoded
        // contiguous bit like exFAT).
        // FAT on-disk file sizes are 32-bit (max 4 GiB) — offsets past
        // u32::MAX saturate and read 0 bytes past EOF.
        let offset = offset.min(u32::MAX as u64) as u32;
        self.inner.lock().read_file(inode, offset, buf)
    }

    fn lookup(&self, path: &str) -> Result<(u32, FileType, u64), FsError> {
        let (inode, ft, size) = self.inner.lock().lookup(path)?;
        Ok((inode, ft, size as u64))
    }

    fn readdir(&self, inode: u32) -> Result<Vec<DirEntry>, FsError> {
        self.inner.lock().read_dir(inode)
    }

    // --- write path ---
    //
    // `write(inode, …)` still needs (parent_cluster, old_size) that the
    // VFS's OpenFile currently carries — stays NotSupported until the
    // OpenFile refactor.  Namespace ops translate directly since FAT
    // encodes inode == start_cluster.

    fn write(&self, _inode: u32, _offset: u64, _buf: &[u8]) -> Result<usize, FsError> {
        Err(FsError::NotSupported)
    }

    fn create(&self, parent_inode: u32, name: &str, file_type: FileType) -> Result<u32, FsError> {
        let mut fs = self.inner.lock();
        match file_type {
            FileType::Directory => fs.create_dir(parent_inode, name),
            _ => {
                // Empty files start with cluster 0 — allocation is deferred
                // until the first write extends the file.
                fs.create_file(parent_inode, name)?;
                Ok(0)
            }
        }
    }

    fn delete(&self, parent_inode: u32, name: &str) -> Result<(), FsError> {
        self.inner.lock().delete_file(parent_inode, name)
    }

    fn rename(&self, old_path: &str, new_path: &str) -> Result<(), FsError> {
        fn split<'a>(p: &'a str) -> Result<(&'a str, &'a str), FsError> {
            let trimmed = p.trim_end_matches('/');
            let (parent, name) = match trimmed.rfind('/') {
                Some(0) => ("/", &trimmed[1..]),
                Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
                None => ("/", trimmed),
            };
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            Ok((parent, name))
        }
        let (op, on) = split(old_path)?;
        let (np, nn) = split(new_path)?;
        let mut fs = self.inner.lock();
        let (op_cluster, _, _) = fs.lookup(op)?;
        let (np_cluster, _, _) = fs.lookup(np)?;
        if crate::fs::path::below_any_case(new_path, old_path) {
            return Err(FsError::InvalidPath);
        }
        fs.rename_entry(op_cluster, on, np_cluster, nn)
    }

    fn truncate_by_path(&self, path: &str) -> Result<(), FsError> {
        fn split<'a>(p: &'a str) -> Result<(&'a str, &'a str), FsError> {
            let trimmed = p.trim_end_matches('/');
            let (parent, name) = match trimmed.rfind('/') {
                Some(0) => ("/", &trimmed[1..]),
                Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
                None => ("/", trimmed),
            };
            if name.is_empty() {
                return Err(FsError::InvalidPath);
            }
            Ok((parent, name))
        }
        let (parent_path, filename) = split(path)?;
        let mut fs = self.inner.lock();
        let (parent_cluster, _, _) = fs.lookup(parent_path)?;
        fs.truncate_file(parent_cluster, filename)
    }

    // --- metadata ---

    fn stat(&self, path: &str) -> Result<StatResult, FsError> {
        let fs = self.inner.lock();
        // stat_path returns (inode, file_type, size, mtime).  FAT has no
        // POSIX-style permissions — surface sensible defaults: world-readable,
        // owner=root.  Symlinks aren't a FAT feature.
        let (_inode, file_type, size, mtime) = fs.stat_path(path)?;
        Ok(StatResult {
            dos_attrs: 0,
            file_type,
            size: size as u64,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0o755,
            times: mtime.into(),
        })
    }

    // --- lifecycle ---

    fn sync(&self) -> Result<(), FsError> {
        // FatFs writes through to disk on each operation (no in-memory
        // metadata cache today).  Nothing to flush.
        Ok(())
    }

    fn read_only(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn core::any::Any {
        self
    }

    fn commit_open_file(
        &self,
        parent_inode: u32,
        name: &str,
        new_inode: u32,
        new_size: u64,
    ) -> Result<(), FsError> {
        // FAT close-time dirent commit: persist (size, first_cluster).
        // FAT inode == cluster directly, so parent_inode is parent_cluster
        // and new_inode is the new first_cluster of the file.
        // FAT on-disk file sizes are 32-bit (max 4 GiB) — clamp.
        let new_size = new_size.min(u32::MAX as u64) as u32;
        self.inner
            .lock()
            .update_entry(parent_inode, name, new_size, new_inode)
    }
}

/// Probe + mount this filesystem at the root path.
///
/// Tries to construct a [`FatFs`] from the VBR at `partition_lba`.
/// `FatFs::new` validates the BPB internally and rejects non-FAT
/// volumes — `try_mount_root` propagates that rejection so the
/// next probe in the registry can run.
pub fn try_mount_root(
    device_id: u32,
    partition_lba: u32,
    partition_sectors: u64,
) -> Option<alloc::boxed::Box<dyn Filesystem + Send + Sync>> {
    try_mount_root_typed(device_id, partition_lba, partition_sectors)
        .map(|d| alloc::boxed::Box::new(d) as alloc::boxed::Box<dyn Filesystem + Send + Sync>)
}

/// Same as [`try_mount_root`] but returns the concrete driver type
/// for the per-FS typed-field VFS layout.
pub fn try_mount_root_typed(
    device_id: u32,
    partition_lba: u32,
    _partition_sectors: u64,
) -> Option<FatFsDriver> {
    FatFs::new(device_id, partition_lba)
        .ok()
        .map(FatFsDriver::new)
}
