//! exFAT filesystem driver for anyOS.
//! Supports reading and writing files/directories on an exFAT partition.
//! Designed to coexist with the FAT16 driver — VFS auto-detects which to use.

pub(crate) mod links;
#[cfg(feature = "kunit")]
pub(crate) mod links_test;
mod overwrite;
mod runs;
mod swap;
mod timestamps;
use crate::fs::timestamps::{FileTimes, TimeUpdate};
pub(crate) use swap::SwapExtent;
#[cfg(feature = "kunit")]
pub(crate) use swap::{test_split_page, test_zero_stream};

use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use crate::fs::file::{DirEntry, FileType};
use crate::fs::vfs::{FsError, ResolvedEntry};
use crate::fs::permissions::{needed_to_delete, PERM_CREATE};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

// =============================================================================
// Storage I/O helpers (cfg-gated for ARM64 compilation)
// =============================================================================

/// Disk-aware storage read: routes through BlockDevice I/O overrides for the
/// correct physical disk, falling back to the default storage backend for disk 0.
#[cfg(target_arch = "x86_64")]
fn disk_read_sectors(disk_id: u32, abs_lba: u32, count: u32, buf: &mut [u8]) -> bool {
    crate::drivers::storage::read_sectors_on_disk(disk_id as u8, abs_lba, count, buf)
}

#[cfg(target_arch = "x86_64")]
fn disk_prefetch_sectors(disk_id: u32, abs_lba: u32, count: u32) {
    crate::drivers::storage::prefetch_sectors_on_disk(disk_id as u8, abs_lba, count);
}

#[cfg(target_arch = "aarch64")]
fn disk_read_sectors(_disk_id: u32, abs_lba: u32, count: u32, buf: &mut [u8]) -> bool {
    crate::drivers::arm::storage::read_sectors(abs_lba, count, buf)
}

#[cfg(target_arch = "aarch64")]
fn disk_prefetch_sectors(_disk_id: u32, _abs_lba: u32, _count: u32) {}

/// Disk-aware storage write.
#[cfg(target_arch = "x86_64")]
fn disk_write_sectors(disk_id: u32, abs_lba: u32, count: u32, buf: &[u8]) -> bool {
    crate::drivers::storage::write_sectors_on_disk(disk_id as u8, abs_lba, count, buf)
}

#[cfg(target_arch = "aarch64")]
fn disk_write_sectors(_disk_id: u32, abs_lba: u32, count: u32, buf: &[u8]) -> bool {
    crate::drivers::arm::storage::write_sectors(abs_lba, count, buf)
}

// =============================================================================
// Cluster read cache
// =============================================================================

/// Number of cluster slots in the LRU cache.
/// 128 slots × cluster_size (typically 4 KiB) = 512 KiB of cached data.
/// Increased from 16 for better hit rates on directory-heavy workloads.
const CLUSTER_CACHE_SLOTS: usize = 128;

/// Hash table size for O(1) cluster lookup. Must be power of two.
const CACHE_HASH_SIZE: usize = 256;

struct CacheEntry {
    /// Cluster number (0 = empty; valid exFAT clusters start at 2).
    cluster: u32,
    /// LRU tick — higher means more recently used.
    tick: u32,
    /// Cluster data.
    data: Vec<u8>,
}

/// LRU cluster cache with hash-accelerated lookup.
///
/// A simple hash table maps cluster numbers to slot indices for O(1) lookup
/// instead of linear scan. The hash table uses open addressing with linear
/// probing (max 4 probes before falling back to linear scan).
///
/// Stored inside `ExFatFs` via `UnsafeCell` so that `read_cluster` can update
/// it while keeping a `&self` receiver (all callers already hold the VFS mutex
/// which guarantees single-threaded access, so there is no aliasing hazard).
struct ClusterCache {
    slots: Vec<CacheEntry>,
    tick: u32,
    /// Hash table: maps (cluster % CACHE_HASH_SIZE) → slot index.
    /// Value 0xFFFF = empty. Only valid when slots[idx].cluster matches.
    hash_table: [u16; CACHE_HASH_SIZE],
}

impl ClusterCache {
    fn new() -> Self {
        ClusterCache {
            slots: Vec::new(),
            tick: 0,
            hash_table: [0xFFFF; CACHE_HASH_SIZE],
        }
    }

    /// Hash a cluster number to a hash table index.
    #[inline(always)]
    fn hash(cluster: u32) -> usize {
        // Multiplicative hash for better distribution
        ((cluster.wrapping_mul(2654435761)) as usize) & (CACHE_HASH_SIZE - 1)
    }

    /// Copy cached data into `buf`. Returns `true` on hit.
    fn lookup(&mut self, cluster: u32, buf: &mut [u8]) -> bool {
        // Fast path: check hash table (up to 4 probes)
        let h = Self::hash(cluster);
        for probe in 0..4 {
            let idx = (h + probe) & (CACHE_HASH_SIZE - 1);
            let slot_idx = self.hash_table[idx];
            if slot_idx == 0xFFFF {
                break;
            } // empty → miss
            let si = slot_idx as usize;
            if si < self.slots.len() && self.slots[si].cluster == cluster {
                let n = buf.len().min(self.slots[si].data.len());
                buf[..n].copy_from_slice(&self.slots[si].data[..n]);
                self.tick = self.tick.wrapping_add(1);
                self.slots[si].tick = self.tick;
                return true;
            }
        }
        // Slow fallback: linear scan (handles hash collisions beyond 4 probes)
        for slot in &mut self.slots {
            if slot.cluster == cluster {
                let n = buf.len().min(slot.data.len());
                buf[..n].copy_from_slice(&slot.data[..n]);
                self.tick = self.tick.wrapping_add(1);
                slot.tick = self.tick;
                return true;
            }
        }
        false
    }

    /// Insert `cluster` into the hash table at the given slot index.
    fn hash_insert(&mut self, cluster: u32, slot_idx: usize) {
        let h = Self::hash(cluster);
        for probe in 0..4 {
            let idx = (h + probe) & (CACHE_HASH_SIZE - 1);
            if self.hash_table[idx] == 0xFFFF || self.hash_table[idx] == slot_idx as u16 {
                self.hash_table[idx] = slot_idx as u16;
                return;
            }
        }
        // All 4 probe slots taken — overwrite first
        self.hash_table[h] = slot_idx as u16;
    }

    /// Remove a cluster from the hash table.
    fn hash_remove(&mut self, cluster: u32, slot_idx: usize) {
        let h = Self::hash(cluster);
        for probe in 0..4 {
            let idx = (h + probe) & (CACHE_HASH_SIZE - 1);
            if self.hash_table[idx] == slot_idx as u16 {
                self.hash_table[idx] = 0xFFFF;
                return;
            }
        }
    }

    /// Store `data` for `cluster`, evicting the LRU slot if the cache is full.
    fn insert(&mut self, cluster: u32, data: &[u8]) {
        self.tick = self.tick.wrapping_add(1);
        // Update in-place if already present.
        for i in 0..self.slots.len() {
            if self.slots[i].cluster == cluster {
                self.slots[i].data.clear();
                self.slots[i].data.extend_from_slice(data);
                self.slots[i].tick = self.tick;
                return;
            }
        }
        if self.slots.len() < CLUSTER_CACHE_SLOTS {
            let idx = self.slots.len();
            self.slots.push(CacheEntry {
                cluster,
                tick: self.tick,
                data: data.to_vec(),
            });
            self.hash_insert(cluster, idx);
        } else {
            // Evict the slot with the smallest (oldest) tick.
            let lru = self
                .slots
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| s.tick)
                .map(|(i, _)| i)
                .unwrap_or(0);
            let old_cluster = self.slots[lru].cluster;
            self.hash_remove(old_cluster, lru);
            self.slots[lru].cluster = cluster;
            self.slots[lru].tick = self.tick;
            self.slots[lru].data.clear();
            self.slots[lru].data.extend_from_slice(data);
            self.hash_insert(cluster, lru);
        }
    }

    /// Mark a cluster's slot as empty so the next read goes to disk.
    fn invalidate(&mut self, cluster: u32) {
        let mut found_idx = None;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.cluster == cluster {
                slot.cluster = 0; // 0 is never a valid exFAT cluster
                found_idx = Some(i);
                break;
            }
        }
        if let Some(idx) = found_idx {
            self.hash_remove(cluster, idx);
        }
    }
}

// exFAT FAT entry constants
const EXFAT_EOC: u32 = 0xFFFFFFFF;
const EXFAT_BAD: u32 = 0xFFFFFFF7;
const EXFAT_FREE: u32 = 0x00000000;
const APPEND_PREALLOC_MIN_BYTES: usize = 64 * 1024;
const APPEND_PREALLOC_SMALL_WRITE_MIN_BYTES: usize = 16 * 1024;

// Directory entry type codes (bit 7 = InUse)
const ENTRY_FILE: u8 = 0x85;
const ENTRY_STREAM: u8 = 0xC0;
const ENTRY_FILENAME: u8 = 0xC1;

// Stream extension flags
const FLAG_CONTIGUOUS: u8 = 0x02;

// File attributes
// Only bits shared by exFAT and Win32. Never modify structural attributes.
pub(crate) const DOS_MASK: u8 = 0x27;
const ATTR_DIRECTORY: u16 = 0x0010;
const ATTR_ARCHIVE: u16 = 0x0020;
/// Custom symlink attribute (bit 10, unused by exFAT spec).
const ATTR_SYMLINK: u16 = 0x0400;

#[inline]
fn align_up_u64(value: u64, align: u64) -> u64 {
    if align == 0 {
        value
    } else {
        value.saturating_add(align - 1) / align * align
    }
}

// =====================================================================
// exFAT timestamp conversion
// =====================================================================

/// Get current RTC time as exFAT 32-bit timestamp.
#[cfg(target_arch = "x86_64")]
fn current_exfat_timestamp() -> u32 {
    let rtc = crate::drivers::rtc::recent_time();
    let year = if rtc.year >= 1980 {
        rtc.year as u32 - 1980
    } else {
        0
    };
    (year << 25)
        | ((rtc.month as u32) << 21)
        | ((rtc.day as u32) << 16)
        | ((rtc.hours as u32) << 11)
        | ((rtc.minutes as u32) << 5)
        | (rtc.seconds as u32 / 2)
}

/// ARM64 stub: returns a fixed timestamp (2024-01-01 00:00:00) until an RTC driver is available.
#[cfg(target_arch = "aarch64")]
fn current_exfat_timestamp() -> u32 {
    // 2024-01-01 00:00:00 in exFAT format (year=44 since 1980)
    (44u32 << 25) | (1u32 << 21) | (1u32 << 16)
}

/// Bit flag stored in the VFS `inode` field to indicate a contiguous file.
/// Since exFAT volumes realistically have far fewer than 2^31 clusters,
/// we use bit 31 to encode the NoFatChain flag alongside the first cluster.
pub const CONTIGUOUS_BIT: u32 = 0x8000_0000;

/// Encode (cluster, contiguous) into a u32 inode for VFS storage.
pub fn encode_inode(cluster: u32, contiguous: bool) -> u32 {
    if contiguous {
        cluster | CONTIGUOUS_BIT
    } else {
        cluster
    }
}

/// Decode a u32 inode back to (cluster, contiguous).
pub fn decode_inode(inode: u32) -> (u32, bool) {
    (inode & !CONTIGUOUS_BIT, inode & CONTIGUOUS_BIT != 0)
}

/// Information about a found exFAT directory entry set.
#[derive(Clone, Copy)]
struct FoundEntry {
    unwritten: bool,
    first_cluster: u32,
    data_length: u64,
    attributes: u16,
    contiguous: bool,
    /// Byte offset of the File entry (0x85) within the cluster buffer
    file_entry_offset: usize,
    secondary_count: u8,
    /// File owner/group/permissions from reserved bytes 6-11
    uid: u16,
    gid: u16,
    mode: u16,
    times: FileTimes,
}

const DIR_LOOKUP_CACHE_LIMIT: usize = 32768;
const DIR_LOOKUP_BUCKETS: usize = 4096;

struct DirLookupCacheEntry {
    dir_cluster: u32,
    name_hash: u32,
    name: String,
    found: FoundEntry,
}

struct DirLookupCache {
    buckets: Vec<Vec<DirLookupCacheEntry>>,
    indexed_dirs: Vec<u32>,
    insert_hints: Vec<(u32, u32)>,
    count: usize,
}

impl DirLookupCache {
    fn new() -> Self {
        Self {
            buckets: Vec::new(),
            indexed_dirs: Vec::new(),
            insert_hints: Vec::new(),
            count: 0,
        }
    }

    fn name_hash(name: &str) -> u32 {
        let mut hash = 2166136261u32;
        for byte in name.bytes() {
            hash ^= byte.to_ascii_lowercase() as u32;
            hash = hash.wrapping_mul(16777619);
        }
        hash
    }

    // Keep the global admission limit. A complete directory index may be
    // used to establish absence, so never evict a colliding entry silently.
    fn bucket(dir_cluster: u32, hash: u32) -> usize {
        ((dir_cluster.wrapping_mul(0x9e3779b1) ^ hash) as usize) % DIR_LOOKUP_BUCKETS
    }

    fn lookup(&self, dir_cluster: u32, name: &str) -> Option<FoundEntry> {
        let hash = Self::name_hash(name);
        let bucket = self.buckets.get(Self::bucket(dir_cluster, hash))?;
        bucket.iter().find(|entry| {
            entry.dir_cluster == dir_cluster
                && entry.name_hash == hash
                && entry.name.eq_ignore_ascii_case(name)
        }).map(|entry| entry.found)
    }

    fn insert(&mut self, dir_cluster: u32, name: &str, found: FoundEntry) -> bool {
        if self.buckets.is_empty() {
            self.buckets.resize_with(DIR_LOOKUP_BUCKETS, Vec::new);
        }
        let hash = Self::name_hash(name);
        let slot = Self::bucket(dir_cluster, hash);
        for entry in self.buckets[slot].iter_mut() {
            if entry.dir_cluster == dir_cluster
                && entry.name_hash == hash
                && entry.name.eq_ignore_ascii_case(name)
            {
                entry.found = found;
                return true;
            }
        }
        if self.count >= DIR_LOOKUP_CACHE_LIMIT {
            self.keep_only(dir_cluster);
            if self.count >= DIR_LOOKUP_CACHE_LIMIT {
                self.indexed_dirs.clear();
                return false;
            }
        }
        self.buckets[slot].push(DirLookupCacheEntry {
            dir_cluster,
            name_hash: hash,
            name: String::from(name),
            found,
        });
        self.count += 1;
        true
    }

    fn remove(&mut self, dir_cluster: u32, name: &str) {
        let hash = Self::name_hash(name);
        if let Some(bucket) = self.buckets.get_mut(Self::bucket(dir_cluster, hash)) {
            if let Some(i) = bucket.iter().position(|entry| {
                entry.dir_cluster == dir_cluster
                    && entry.name_hash == hash
                    && entry.name.eq_ignore_ascii_case(name)
            }) {
                bucket.swap_remove(i);
                self.count -= 1;
            }
        }
    }

    /// Make room for a directory in use. The others are indexed again when
    /// needed, each as a whole, so no index is ever incomplete.
    fn keep_only(&mut self, dir_cluster: u32) {
        for bucket in &mut self.buckets {
            let old = bucket.len();
            bucket.retain(|entry| entry.dir_cluster == dir_cluster);
            self.count -= old - bucket.len();
        }
        self.indexed_dirs.retain(|&cluster| cluster == dir_cluster);
    }

    fn clear_dir(&mut self, dir_cluster: u32) {
        for bucket in &mut self.buckets {
            let old = bucket.len();
            bucket.retain(|entry| entry.dir_cluster != dir_cluster);
            self.count -= old - bucket.len();
        }
        self.indexed_dirs.retain(|&cluster| cluster != dir_cluster);
        self.insert_hints
            .retain(|&(cluster, _)| cluster != dir_cluster);
    }

    fn is_indexed(&self, dir_cluster: u32) -> bool {
        self.indexed_dirs
            .iter()
            .any(|&cluster| cluster == dir_cluster)
    }

    fn mark_indexed(&mut self, dir_cluster: u32) {
        if !self.is_indexed(dir_cluster) {
            self.indexed_dirs.push(dir_cluster);
        }
    }

    fn insert_hint(&self, dir_cluster: u32) -> Option<u32> {
        self.insert_hints
            .iter()
            .find(|&&(cluster, _)| cluster == dir_cluster)
            .map(|&(_, hint)| hint)
    }

    fn set_insert_hint(&mut self, dir_cluster: u32, hint_cluster: u32) {
        for entry in &mut self.insert_hints {
            if entry.0 == dir_cluster {
                entry.1 = hint_cluster;
                return;
            }
        }
        self.insert_hints.push((dir_cluster, hint_cluster));
    }
}

/// In-memory representation of a mounted exFAT filesystem.
pub struct ExFatFs {
    /// Protected by the driver mutex. The first set is rebuilt from stream
    /// entries on lookup. The second keeps live pager extents allocated.
    unwritten: RefCell<BTreeMap<u32, u64>>,
    pinned_swap: BTreeSet<u32>,
    swap_barrier_pending: bool,
    /// The store of linked files has changed since it was last settled.
    links_dirty: bool,
    /// Linked files without a name. The VFS deletes them.
    orphans: Vec<u32>,
    link_counts: RefCell<BTreeMap<u32, u32>>,
    /// First cluster of the store, or 0.
    link_store: u32,
    /// Linked files with a new name that may not be on the medium yet.
    fresh_names: BTreeSet<u32>,
    pub device_id: u32,
    pub partition_start_lba: u32,
    volume_serial: u32,
    bytes_per_sector_shift: u8,
    sectors_per_cluster_shift: u8,
    fat_offset: u32,
    fat_length: u32,
    cluster_heap_offset: u32,
    cluster_count: u32,
    root_cluster: u32,
    /// Cached FAT table (4 bytes per cluster entry).
    fat_cache: Vec<u8>,
    /// Bitset of dirty FAT sectors (1 bit per 512-byte sector).
    fat_dirty: Vec<u8>,
    /// Cached allocation bitmap.
    bitmap: Vec<u8>,
    /// Cached number of free clusters, kept in sync with `bitmap`.
    free_clusters: u32,
    /// Lock-free mirror of `free_clusters`, shared with [`ExFatFsDriver`] so
    /// `statfs()` can answer without taking the inner FS lock (which writers
    /// hold across multi-millisecond disk I/O).
    free_clusters_shared: Arc<AtomicU64>,
    /// Bitset of dirty bitmap sectors (1 bit per 512-byte sector).
    bitmap_dirty: Vec<u8>,
    /// Cluster where the bitmap starts.
    bitmap_cluster: u32,
    /// Whether bitmap is stored contiguously.
    bitmap_contiguous: bool,
    /// Next cluster to start searching for free space (allocation hint).
    alloc_hint: u32,
    /// LRU cluster data cache.
    ///
    /// `UnsafeCell` allows `read_cluster(&self, …)` to update the cache without
    /// requiring `&mut self`.  Safe because `ExFatFs` is always accessed while
    /// the VFS `Mutex` is held — at most one CPU touches this at a time.
    cluster_cache: core::cell::UnsafeCell<ClusterCache>,
    /// Exact `(directory cluster, name)` lookup cache for metadata-heavy paths.
    dir_parents: RefCell<BTreeMap<u32, u32>>,
    dir_lookup_cache: core::cell::UnsafeCell<DirLookupCache>,
    /// True when FAT/bitmap metadata has been modified but not yet flushed to disk.
    /// Set by write_file/alloc_cluster/free_chain, cleared by flush_metadata.
    /// Allows deferring expensive metadata flushes until fsync/close/sync.
    pub metadata_dirty: bool,
}

/// Pre-computed read plan for exFAT files (matches FAT16 FileReadPlan pattern).
/// Built under VFS lock (no disk I/O), executed after lock is dropped.
pub struct ExFatReadPlan {
    zero_filled: bool,
    /// Contiguous (absolute_lba, sector_count) runs covering the file.
    pub runs: runs::Runs,
    /// File offset of the first byte covered by `runs`, rounded down to a
    /// cluster boundary. Full-file plans use zero.
    pub base_offset: u64,
    /// Actual file size in bytes.
    pub file_size: u64,
    /// Physical disk ID for disk-aware I/O.
    pub disk_id: u32,
    /// Last cluster touched by the plan, for sequential read seek caching.
    pub hint_offset: u64,
    pub hint_cluster: u32,
}

impl ExFatReadPlan {
    const PREFETCH_CHUNK_SECTORS: u32 = 256;

    /// Execute the read plan — reads sectors from storage.
    /// **Must be called WITHOUT the VFS lock held.**
    pub fn execute(&self) -> Result<Vec<u8>, FsError> {
        if self.file_size == 0 {
            return Ok(Vec::new());
        }
        if self.zero_filled {
            let size = usize::try_from(self.file_size).map_err(|_| FsError::IoError)?;
            let mut data = Vec::new();
            data.try_reserve_exact(size).map_err(|_| FsError::NoSpace)?;
            data.resize(size, 0);
            return Ok(data);
        }
        let total_sector_bytes: usize = self.runs.iter().map(|(_, sc)| *sc as usize * 512).sum();
        let mut buf = vec![0u8; total_sector_bytes];
        let mut offset = 0usize;

        for &(abs_lba, sector_count) in self.runs.iter() {
            let bytes = sector_count as usize * 512;
            if !disk_read_sectors(
                self.disk_id,
                abs_lba,
                sector_count,
                &mut buf[offset..offset + bytes],
            ) {
                return Err(FsError::IoError);
            }
            offset += bytes;
        }

        buf.truncate(self.file_size as usize);
        Ok(buf)
    }

    /// Repeated large positional reads use the physical extent as their
    /// identity, even after reopening a file or mapping a different segment.
    /// Never interpret an uninitialised, zero-filled extent as file data.
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        if !self.zero_filled && self.runs.len() == 1 && offset >= self.base_offset
            && offset % 512 == 0 && buf.len() >= 64 * 1024
            && crate::fs::blockcache::is_ready()
        {
            let (start, count) = self.runs[0];
            let skip = (offset - self.base_offset) / 512;
            if skip + (buf.len() / 512) as u64 <= count as u64 {
                if let Some(lba) = start.checked_add(skip as u32) {
                    return crate::fs::blockcache::large_reads::read(
                        self.disk_id as u8, lba, buf, |out| self.execute_range(offset, out),
                    );
                }
            }
        }
        self.execute_range(offset, buf)
    }

    /// Execute a bounded read from this plan into an existing userspace buffer.
    ///
    /// This is used by the open-file `read(fd)` path: chain/range discovery is
    /// done while holding the exFAT mutex, but the actual sector I/O happens
    /// after that lock has been released.
    pub fn execute_range(&self, file_offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        if buf.is_empty() || file_offset >= self.file_size {
            return Ok(0);
        }

        let wanted = (self.file_size - file_offset).min(buf.len() as u64) as usize;
        if self.zero_filled {
            buf[..wanted].fill(0);
            return Ok(wanted);
        }
        let read_start = file_offset;
        let read_end = file_offset + wanted as u64;
        let mut copied = 0usize;
        let mut run_file_start = self.base_offset;

        for &(abs_lba, sector_count) in self.runs.iter() {
            let run_bytes = sector_count as u64 * 512;
            let run_file_end = run_file_start + run_bytes;

            if run_file_end <= read_start {
                run_file_start = run_file_end;
                continue;
            }
            if run_file_start >= read_end {
                break;
            }

            let overlap_start = read_start.max(run_file_start);
            let overlap_end = read_end.min(run_file_end);
            let rel_start = overlap_start - run_file_start;
            let rel_end = overlap_end - run_file_start;
            let first_sector = (rel_start / 512) as u32;
            let last_sector = ((rel_end + 511) / 512) as u32;
            let sectors = last_sector.saturating_sub(first_sector);
            if sectors == 0 {
                run_file_start = run_file_end;
                continue;
            }

            let bytes = sectors as usize * 512;
            let tmp_start = (rel_start - first_sector as u64 * 512) as usize;
            let copy_len = (overlap_end - overlap_start) as usize;
            let dst_start = (overlap_start - read_start) as usize;
            if tmp_start == 0 && copy_len == bytes && dst_start + bytes <= buf.len() {
                if !disk_read_sectors(
                    self.disk_id,
                    abs_lba + first_sector,
                    sectors,
                    &mut buf[dst_start..dst_start + bytes],
                ) {
                    return Err(FsError::IoError);
                }
                copied += bytes;
                run_file_start = run_file_end;
                continue;
            }

            #[cfg(target_arch = "x86_64")]
            if copy_len <= 4096 && crate::drivers::storage::try_cached_bytes(
                self.disk_id as u8,
                abs_lba + first_sector,
                tmp_start,
                &mut buf[dst_start..dst_start + copy_len],
            ) {
                copied += copy_len;
                run_file_start = run_file_end;
                continue;
            }

            let mut tmp = vec![0u8; bytes];
            if !disk_read_sectors(self.disk_id, abs_lba + first_sector, sectors, &mut tmp) {
                return Err(FsError::IoError);
            }

            buf[dst_start..dst_start + copy_len]
                .copy_from_slice(&tmp[tmp_start..tmp_start + copy_len]);
            copied += copy_len;
            run_file_start = run_file_end;
        }

        Ok(copied)
    }

    /// Opportunistically read a byte range into the global block cache.
    ///
    /// Prefetch is deliberately best-effort: I/O failure or a short plan stops
    /// the prefetch, but never changes the caller-visible read result.
    pub fn prefetch_range(&self, file_offset: u64, len: usize) {
        if self.zero_filled || len == 0 || file_offset >= self.file_size {
            return;
        }

        let prefetch_start = align_up_u64(file_offset, 512);
        let prefetch_end = align_up_u64(
            file_offset.saturating_add(len as u64).min(self.file_size),
            512,
        );
        if prefetch_start >= prefetch_end {
            return;
        }

        let mut run_file_start = self.base_offset;

        for &(abs_lba, sector_count) in self.runs.iter() {
            let run_bytes = sector_count as u64 * 512;
            let run_file_end = run_file_start + run_bytes;

            if run_file_end <= prefetch_start {
                run_file_start = run_file_end;
                continue;
            }
            if run_file_start >= prefetch_end {
                break;
            }

            let overlap_start = prefetch_start.max(run_file_start);
            let overlap_end = prefetch_end.min(run_file_end);
            let first_sector = ((overlap_start - run_file_start) / 512) as u32;
            let sectors = ((overlap_end - overlap_start) / 512) as u32;
            let mut done = 0u32;
            while done < sectors {
                let batch = (sectors - done).min(Self::PREFETCH_CHUNK_SECTORS);
                disk_prefetch_sectors(self.disk_id, abs_lba + first_sector + done, batch);
                done += batch;
            }

            run_file_start = run_file_end;
        }
    }

    /// Execute a sector-aligned overwrite into an existing file range.
    ///
    /// The caller must ensure this does not extend the file.  It is deliberately
    /// limited to sector-aligned ranges so no read-modify-write is needed while
    /// the exFAT mutex is released.
    pub fn execute_write_range(&self, file_offset: u64, data: &[u8]) -> Result<usize, FsError> {
        if self.zero_filled {
            return Err(FsError::PermissionDenied);
        }
        if data.is_empty() {
            return Ok(0);
        }
        if file_offset % 512 != 0 || data.len() % 512 != 0 {
            return Err(FsError::NotSupported);
        }
        if data.len() as u64 > self.file_size.saturating_sub(file_offset)
            || !overwrite::write(&self.runs, self.base_offset, file_offset, data, |lba, n, src| {
                disk_write_sectors(self.disk_id, lba, n, src)
            })
        {
            return Err(FsError::IoError);
        }
        Ok(data.len())
    }
}

/// exFAT forbids these characters in names, Linux programs use them. As in
/// Cygwin and WSL they are stored as U+F000 plus the character.
fn allowed_unit(unit: u16) -> u16 {
    match unit {
        1..=0x1F | 0x22 | 0x2A | 0x3A | 0x3C | 0x3E | 0x3F | 0x5C | 0x7C => 0xF000 | unit,
        _ => unit,
    }
}

fn plain_unit(unit: u16) -> u16 {
    let plain = unit & 0xFFF;
    if unit & 0xF000 == 0xF000 && allowed_unit(plain) == unit { plain } else { unit }
}

impl ExFatFs {
    /// Returns (total_bytes, free_bytes) for this filesystem.
    pub fn fs_stats(&self) -> (u64, u64) {
        let cluster_size = 1u64 << (self.bytes_per_sector_shift + self.sectors_per_cluster_shift);
        let total = self.cluster_count as u64 * cluster_size;
        (total, self.free_clusters as u64 * cluster_size)
    }

    // =================================================================
    // Construction
    // =================================================================

    /// Mount an exFAT filesystem by reading the VBR from the storage device.
    pub fn new(device_id: u32, partition_start_lba: u32) -> Result<Self, FsError> {
        let mut buf = [0u8; 512];
        if !disk_read_sectors(device_id, partition_start_lba, 1, &mut buf) {
            crate::serial_verbose_println!(
                "  exFAT: Failed to read VBR at LBA {} (disk {})",
                partition_start_lba,
                device_id
            );
            return Err(FsError::IoError);
        }

        // Validate OEM name
        if &buf[3..11] != b"EXFAT   " {
            return Err(FsError::IoError);
        }

        // MustBeZero region (bytes 11..64) — quick sanity check
        if buf[11..64].iter().any(|&b| b != 0) {
            crate::serial_verbose_println!("  exFAT: MustBeZero region is non-zero");
            return Err(FsError::IoError);
        }

        // Parse VBR fields
        let volume_length =
            u64::from_le_bytes(buf[72..80].try_into().map_err(|_| FsError::IoError)?);
        let fat_offset = u32::from_le_bytes(buf[80..84].try_into().map_err(|_| FsError::IoError)?);
        let fat_length = u32::from_le_bytes(buf[84..88].try_into().map_err(|_| FsError::IoError)?);
        let cluster_heap_offset =
            u32::from_le_bytes(buf[88..92].try_into().map_err(|_| FsError::IoError)?);
        let cluster_count =
            u32::from_le_bytes(buf[92..96].try_into().map_err(|_| FsError::IoError)?);
        let root_cluster =
            u32::from_le_bytes(buf[96..100].try_into().map_err(|_| FsError::IoError)?);
        let volume_serial = u32::from_le_bytes(buf[100..104].try_into().map_err(|_| FsError::IoError)?);
        let bytes_per_sector_shift = buf[108];
        let sectors_per_cluster_shift = buf[109];
        let number_of_fats = buf[110];

        if bytes_per_sector_shift != 9 {
            crate::serial_verbose_println!(
                "  exFAT: Unsupported sector size shift: {} (only 9 supported)",
                bytes_per_sector_shift
            );
            return Err(FsError::IoError);
        }

        // A newly attached volume may have been only partially formatted.
        // Confirm that both tables and the heap fit before caching the FAT.
        if sectors_per_cluster_shift > 16
            || !(1..=2).contains(&number_of_fats)
            || fat_offset < 24
            || cluster_count == 0
            || fat_offset as u64 + fat_length as u64 * number_of_fats as u64
                > cluster_heap_offset as u64
            || fat_length as u64 * 128 < cluster_count as u64 + 2
            || root_cluster < 2
            || root_cluster - 2 >= cluster_count
            || cluster_heap_offset as u64 + ((cluster_count as u64) << sectors_per_cluster_shift)
                > volume_length
            || volume_length > (1u64 << 32) - partition_start_lba as u64
        {
            return Err(FsError::IoError);
        }

        let cluster_size = 512u32 << sectors_per_cluster_shift;
        crate::serial_verbose_println!(
            "[OK] exFAT filesystem: {} clusters, {} bytes/cluster, root=cluster {}",
            cluster_count,
            cluster_size,
            root_cluster
        );
        crate::serial_verbose_println!(
            "  exFAT: FAT at sector +{}, data at sector +{}, {} FATs",
            fat_offset,
            cluster_heap_offset,
            number_of_fats
        );

        // Cache the entire FAT table in memory
        let fat_cache_bytes = (fat_length as usize) * 512;
        let mut fat_cache = Vec::new();
        fat_cache
            .try_reserve_exact(fat_cache_bytes)
            .map_err(|_| FsError::IoError)?;
        fat_cache.resize(fat_cache_bytes, 0u8);
        let abs_fat_lba = partition_start_lba + fat_offset;
        crate::debug_println!(
            "  [exFAT] new: caching FAT table abs_lba={} sectors={} ({} KB)",
            abs_fat_lba,
            fat_length,
            fat_cache_bytes / 1024
        );
        if !disk_read_sectors(device_id, abs_fat_lba, fat_length, &mut fat_cache) {
            crate::serial_verbose_println!("  exFAT: Failed to cache FAT table");
            return Err(FsError::IoError);
        }
        crate::serial_verbose_println!("  exFAT: cached {} KB FAT table", fat_cache_bytes / 1024);
        crate::debug_println!("  [exFAT] new: FAT cache complete, calling load_bitmap()");

        let fat_dirty_bytes = (fat_length as usize + 7) / 8;
        let mut fs = ExFatFs {
            unwritten: RefCell::new(BTreeMap::new()),
            pinned_swap: BTreeSet::new(),
            swap_barrier_pending: false,
            links_dirty: false,
            orphans: Vec::new(),
            link_counts: RefCell::new(BTreeMap::new()),
            link_store: 0,
            fresh_names: BTreeSet::new(),
            device_id,
            partition_start_lba,
            volume_serial,
            bytes_per_sector_shift,
            sectors_per_cluster_shift,
            fat_offset,
            fat_length,
            cluster_heap_offset,
            cluster_count,
            root_cluster,
            fat_cache,
            fat_dirty: vec![0u8; fat_dirty_bytes],
            bitmap: Vec::new(),
            free_clusters: 0,
            free_clusters_shared: Arc::new(AtomicU64::new(0)),
            bitmap_dirty: Vec::new(),
            bitmap_cluster: 0,
            bitmap_contiguous: true,
            alloc_hint: 0,
            cluster_cache: core::cell::UnsafeCell::new(ClusterCache::new()),
            dir_parents: RefCell::new(BTreeMap::new()),
            dir_lookup_cache: core::cell::UnsafeCell::new(DirLookupCache::new()),
            metadata_dirty: false,
        };

        // Scan root directory for the allocation bitmap entry
        fs.load_bitmap()?;
        let initial_free = fs.count_free_clusters();
        fs.set_free_clusters(initial_free);
        // Initialize bitmap dirty tracking now that bitmap is loaded
        let bm_sectors = (fs.bitmap.len() + 511) / 512;
        fs.bitmap_dirty = vec![0u8; (bm_sectors + 7) / 8];
        if let Err(e) = fs.recover_links() {
            // The files stay readable. Counts are checked again next time.
            crate::serial_println!("exFAT: check of linked files failed: {:?}", e);
        }
        Ok(fs)
    }

    // =================================================================
    // Geometry helpers
    // =================================================================

    #[inline]
    fn sectors_per_cluster(&self) -> u32 {
        1u32 << self.sectors_per_cluster_shift
    }

    /// Get the root directory cluster.
    #[inline]
    pub fn root_cluster(&self) -> u32 {
        self.root_cluster
    }

    #[inline]
    fn cluster_size(&self) -> u32 {
        512u32 << self.sectors_per_cluster_shift
    }

    #[inline]
    fn is_valid_cluster(&self, cluster: u32) -> bool {
        cluster >= 2 && cluster < self.cluster_count + 2
    }

    fn validate_cluster(&self, cluster: u32, context: &str) -> Result<(), FsError> {
        if self.is_valid_cluster(cluster) {
            Ok(())
        } else {
            crate::serial_println!(
                "exFAT: invalid cluster {} in {} (valid [2, {}), part_start={} heap_off={} spc={})",
                cluster,
                context,
                self.cluster_count + 2,
                self.partition_start_lba,
                self.cluster_heap_offset,
                self.sectors_per_cluster()
            );
            Err(FsError::IoError)
        }
    }

    /// Convert a cluster number (>=2) to an absolute LBA.
    ///
    /// Returns `Err(FsError::IoError)` for an out-of-range cluster (FAT / inode
    /// corruption) instead of panicking: a single bad cluster on the root
    /// filesystem must not take down the whole kernel. Read/write callers
    /// propagate with `?`; the read-plan builders truncate the plan. The
    /// diagnostic that the old panic printed is preserved by `validate_cluster`.
    #[inline]
    fn cluster_to_lba(&self, cluster: u32) -> Result<u32, FsError> {
        self.validate_cluster(cluster, "cluster_to_lba")?;
        Ok(self.partition_start_lba
            + self.cluster_heap_offset
            + (cluster - 2) * self.sectors_per_cluster())
    }

    // =================================================================
    // Metadata flush — batched write of dirty FAT and bitmap sectors
    // =================================================================

    /// Flush all dirty FAT sectors and bitmap sectors to disk.
    /// Called on fsync, close, sync, or when metadata_dirty is set and a
    /// structural operation (create/delete/rename) needs consistency.
    pub fn flush_metadata(&mut self) -> Result<(), FsError> {
        // Flush dirty FAT sectors — coalesce runs of consecutive dirty sectors
        let fat_sectors = self.fat_length as usize;
        let mut i = 0;
        while i < fat_sectors {
            let byte = i / 8;
            let bit = i % 8;
            if byte < self.fat_dirty.len() && self.fat_dirty[byte] & (1 << bit) != 0 {
                // Find run of consecutive dirty sectors
                let run_start = i;
                while i < fat_sectors {
                    let b = i / 8;
                    let bi = i % 8;
                    if b >= self.fat_dirty.len() || self.fat_dirty[b] & (1 << bi) == 0 {
                        break;
                    }
                    i += 1;
                }
                let run_len = i - run_start;
                let src_start = run_start * 512;
                let src_end = (src_start + run_len * 512).min(self.fat_cache.len());
                let abs_lba = self.partition_start_lba + self.fat_offset + run_start as u32;
                self.write_sectors(abs_lba, run_len as u32, &self.fat_cache[src_start..src_end])?;
            } else {
                i += 1;
            }
        }
        // Clear FAT dirty bits
        for b in &mut self.fat_dirty {
            *b = 0;
        }

        // Flush dirty bitmap sectors
        let bm_sectors = (self.bitmap.len() + 511) / 512;
        let cs = self.cluster_size() as usize;
        let mut j = 0;
        while j < bm_sectors {
            let byte = j / 8;
            let bit = j % 8;
            if byte < self.bitmap_dirty.len() && self.bitmap_dirty[byte] & (1 << bit) != 0 {
                // Find run of consecutive dirty bitmap sectors
                let run_start = j;
                while j < bm_sectors {
                    let b = j / 8;
                    let bi = j % 8;
                    if b >= self.bitmap_dirty.len() || self.bitmap_dirty[b] & (1 << bi) == 0 {
                        break;
                    }
                    j += 1;
                }
                let run_len = j - run_start;
                // Calculate LBA: bitmap starts at bitmap_cluster, sectors are within clusters
                let global_sector = run_start;
                let cluster_idx = global_sector / (cs / 512);
                let sector_in_cluster = global_sector % (cs / 512);
                let target_cluster = self.bitmap_cluster + cluster_idx as u32;
                let lba = self.cluster_to_lba(target_cluster)? + sector_in_cluster as u32;
                let src_start = run_start * 512;
                let src_end = (src_start + run_len * 512).min(self.bitmap.len());
                // Pad last sector if needed
                if src_end - src_start < run_len * 512 {
                    let mut padded = vec![0u8; run_len * 512];
                    padded[..src_end - src_start].copy_from_slice(&self.bitmap[src_start..src_end]);
                    self.write_sectors(lba, run_len as u32, &padded)?;
                } else {
                    self.write_sectors(lba, run_len as u32, &self.bitmap[src_start..src_end])?;
                }
            } else {
                j += 1;
            }
        }
        // Clear bitmap dirty bits
        for b in &mut self.bitmap_dirty {
            *b = 0;
        }

        self.metadata_dirty = false;

        // Note: we do NOT call storage::flush() here (AHCI FLUSH CACHE EXT is
        // extremely expensive — 10-100ms). The drive's own write cache handles
        // ordering. An explicit storage::flush() is only done on sync()/shutdown.

        Ok(())
    }

    // =================================================================
    // Low-level I/O
    // =================================================================

    fn read_sectors(&self, abs_lba: u32, count: u32, buf: &mut [u8]) -> Result<(), FsError> {
        if !disk_read_sectors(self.device_id, abs_lba, count, buf) {
            Err(FsError::IoError)
        } else {
            Ok(())
        }
    }

    fn write_sectors(&self, abs_lba: u32, count: u32, buf: &[u8]) -> Result<(), FsError> {
        if !disk_write_sectors(self.device_id, abs_lba, count, buf) {
            Err(FsError::IoError)
        } else {
            Ok(())
        }
    }

    fn read_cluster(&self, cluster: u32, buf: &mut [u8]) -> Result<(), FsError> {
        self.validate_cluster(cluster, "read_cluster")?;
        // SAFETY: ExFatFs is always accessed while the VFS Mutex is held,
        // guaranteeing single-threaded access to the cache.
        let cache = unsafe { &mut *self.cluster_cache.get() };
        if cache.lookup(cluster, buf) {
            return Ok(());
        }
        let lba = self.cluster_to_lba(cluster)?;
        let spc = self.sectors_per_cluster();
        let cs = self.cluster_size() as usize;
        // Read-ahead: if the next few clusters are sequential, read them all
        // in one I/O and cache each one. This dramatically improves sequential
        // read performance (directory scans, file loads).
        let mut readahead_count: u32 = 1;
        const MAX_READAHEAD: u32 = 8; // up to 8 clusters = 32 KiB at 4K clusters
        {
            let mut check = cluster;
            while readahead_count < MAX_READAHEAD {
                if let Some(next) = self.next_cluster(check) {
                    if next == check + 1 {
                        readahead_count += 1;
                        check = next;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
        }

        if readahead_count > 1 {
            // Batch read: read all sequential clusters in one I/O
            let total_bytes = readahead_count as usize * cs;
            let mut big_buf = vec![0u8; total_bytes];
            self.read_sectors(lba, readahead_count * spc, &mut big_buf)?;
            // Cache each cluster individually
            for i in 0..readahead_count as usize {
                let offset = i * cs;
                cache.insert(cluster + i as u32, &big_buf[offset..offset + cs]);
            }
            // Copy requested cluster to caller
            let n = cs.min(buf.len());
            buf[..n].copy_from_slice(&big_buf[..n]);
        } else {
            // Single cluster read (no sequential neighbors)
            self.read_sectors(lba, spc, buf)?;
            cache.insert(cluster, buf);
        }
        Ok(())
    }

    fn write_cluster(&self, cluster: u32, buf: &[u8]) -> Result<(), FsError> {
        self.validate_cluster(cluster, "write_cluster")?;
        let lba = self.cluster_to_lba(cluster)?;
        let cs = self.cluster_size() as usize;
        let cache = unsafe { &mut *self.cluster_cache.get() };
        if buf.len() >= cs {
            self.write_sectors(lba, self.sectors_per_cluster(), &buf[..cs])?;
            cache.insert(cluster, &buf[..cs]);
        } else {
            let mut tmp = vec![0u8; cs];
            tmp[..buf.len()].copy_from_slice(buf);
            self.write_sectors(lba, self.sectors_per_cluster(), &tmp)?;
            cache.insert(cluster, &tmp);
        }
        Ok(())
    }

    fn dir_cache_lookup(&self, dir_cluster: u32, name: &str) -> Option<FoundEntry> {
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.lookup(dir_cluster, name)
    }

    fn dir_cache_insert(&self, dir_cluster: u32, name: &str, found: FoundEntry) -> bool {
        if found.attributes & ATTR_DIRECTORY != 0 && found.first_cluster >= 2 {
            self.dir_parents.borrow_mut().insert(found.first_cluster, dir_cluster);
        }
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.insert(dir_cluster, name, found)
    }

    fn dir_cache_remove(&self, dir_cluster: u32, name: &str) {
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.remove(dir_cluster, name);
    }

    fn dir_cache_clear_dir(&self, dir_cluster: u32) {
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.clear_dir(dir_cluster);
    }

    fn dir_cache_is_indexed(&self, dir_cluster: u32) -> bool {
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.is_indexed(dir_cluster)
    }

    fn dir_cache_mark_indexed(&self, dir_cluster: u32) {
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.mark_indexed(dir_cluster);
    }

    fn dir_insert_hint(&self, dir_cluster: u32) -> Option<u32> {
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.insert_hint(dir_cluster)
    }

    fn set_dir_insert_hint(&self, dir_cluster: u32, hint_cluster: u32) {
        let cache = unsafe { &mut *self.dir_lookup_cache.get() };
        cache.set_insert_hint(dir_cluster, hint_cluster);
    }

    // =================================================================
    // FAT chain helpers
    // =================================================================

    /// Read next cluster from the in-memory FAT cache. Returns `None` at end-of-chain.
    fn next_cluster(&self, cluster: u32) -> Option<u32> {
        if !self.is_valid_cluster(cluster) {
            crate::serial_println!(
                "exFAT: invalid FAT lookup cluster {} (valid [2, {}))",
                cluster,
                self.cluster_count + 2
            );
            return None;
        }
        let off = (cluster as usize) * 4;
        if off + 3 >= self.fat_cache.len() {
            return None;
        }
        let val = u32::from_le_bytes([
            self.fat_cache[off],
            self.fat_cache[off + 1],
            self.fat_cache[off + 2],
            self.fat_cache[off + 3],
        ]);
        if val == EXFAT_FREE || val >= 0xFFFFFFF8 {
            None
        } else if !self.is_valid_cluster(val) {
            crate::serial_println!(
                "exFAT: ignoring bogus FAT link {} -> {} (valid [2, {}))",
                cluster,
                val,
                self.cluster_count + 2
            );
            None
        } else {
            Some(val)
        }
    }

    /// Write an entry to the in-memory FAT cache and mark the sector dirty.
    /// The actual disk write is deferred until `flush_metadata()` is called.
    fn write_fat_entry(&mut self, cluster: u32, value: u32) -> Result<(), FsError> {
        self.validate_cluster(cluster, "write_fat_entry")?;
        if value != EXFAT_FREE && value < 0xFFFFFFF8 && !self.is_valid_cluster(value) {
            crate::serial_println!(
                "exFAT: refusing bogus FAT write {} -> {} (valid [2, {}) or EOC/FREE)",
                cluster,
                value,
                self.cluster_count + 2
            );
            return Err(FsError::IoError);
        }
        let off = (cluster as usize) * 4;
        if off + 3 >= self.fat_cache.len() {
            return Err(FsError::IoError);
        }
        let bytes = value.to_le_bytes();
        self.fat_cache[off..off + 4].copy_from_slice(&bytes);

        // Mark FAT sector as dirty (deferred write)
        let sector_idx = off / 512;
        if sector_idx / 8 < self.fat_dirty.len() {
            self.fat_dirty[sector_idx / 8] |= 1 << (sector_idx % 8);
        }
        Ok(())
    }

    // =================================================================
    // Allocation bitmap
    // =================================================================

    /// Read the optional UTF-16 volume label from the root directory.
    pub(crate) fn volume_label(&self) -> Result<Vec<u16>, FsError> {
        let mut cluster = self.root_cluster;
        let mut buf = vec![0; self.cluster_size() as usize];
        // Limit a corrupt FAT cycle to the exFAT directory size limit.
        for _ in 0..self.cluster_count.min((256 << 20) / self.cluster_size()) {
            self.read_cluster(cluster, &mut buf)?;
            for entry in buf.chunks_exact(32) {
                match entry[0] {
                    0 => return Ok(Vec::new()),
                    0x83 => {
                        let count = entry[1] as usize;
                        if count > 11 { return Err(FsError::IoError); }
                        return Ok(entry[2..2 + 2 * count].chunks_exact(2)
                            .map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect());
                    }
                    _ => {}
                }
            }
            let Some(next) = self.next_cluster(cluster) else { return Ok(Vec::new()); };
            cluster = next;
        }
        Err(FsError::IoError)
    }

    /// Scan the root directory for the Allocation Bitmap entry and cache it.
    fn load_bitmap(&mut self) -> Result<(), FsError> {
        let cs = self.cluster_size() as usize;
        let mut cluster = self.root_cluster;
        crate::debug_println!(
            "  [exFAT] load_bitmap: start root_cluster={} cluster_size={}",
            cluster,
            cs
        );

        let mut _iter = 0u32;
        loop {
            crate::debug_println!(
                "  [exFAT] load_bitmap: reading cluster={} (iteration={})",
                cluster,
                _iter
            );
            _iter += 1;
            let mut cbuf = vec![0u8; cs];
            self.read_cluster(cluster, &mut cbuf)?;
            crate::debug_println!(
                "  [exFAT] load_bitmap: cluster={} read OK, scanning {} entries",
                cluster,
                cs / 32
            );

            let mut i = 0;
            while i + 32 <= cs {
                let etype = cbuf[i];
                if etype == 0x00 {
                    crate::debug_println!(
                        "  [exFAT] load_bitmap: end-of-directory at offset={}",
                        i
                    );
                    break;
                }
                crate::debug_println!(
                    "  [exFAT] load_bitmap: entry type={:#04x} at offset={}",
                    etype,
                    i
                );
                // Allocation Bitmap (in-use = 0x81)
                if etype == 0x81 {
                    let bm_cluster = u32::from_le_bytes(
                        cbuf[i + 20..i + 24]
                            .try_into()
                            .map_err(|_| FsError::IoError)?,
                    );
                    let bm_size = u64::from_le_bytes(
                        cbuf[i + 24..i + 32]
                            .try_into()
                            .map_err(|_| FsError::IoError)?,
                    );
                    crate::debug_println!(
                        "  [exFAT] load_bitmap: FOUND bitmap cluster={} size={}",
                        bm_cluster,
                        bm_size
                    );
                    self.bitmap_cluster = bm_cluster;
                    self.bitmap_contiguous = true;

                    // Read bitmap data (always contiguous per spec)
                    let num_clusters =
                        ((bm_size as u32 + self.cluster_size() - 1) / self.cluster_size()).max(1);
                    let total_sectors = num_clusters * self.sectors_per_cluster();
                    let total_bytes = total_sectors as usize * 512;
                    crate::debug_println!(
                        "  [exFAT] load_bitmap: reading bitmap: {} clusters, {} sectors, {} bytes",
                        num_clusters,
                        total_sectors,
                        total_bytes
                    );
                    let mut raw = vec![0u8; total_bytes];
                    let lba = self.cluster_to_lba(bm_cluster)?;
                    crate::debug_println!("  [exFAT] load_bitmap: bitmap lba={}", lba);
                    self.read_sectors(lba, total_sectors, &mut raw)?;
                    raw.truncate(bm_size as usize);
                    self.bitmap = raw;

                    crate::serial_verbose_println!(
                        "  exFAT: allocation bitmap at cluster {}, {} bytes",
                        bm_cluster,
                        bm_size
                    );
                    crate::debug_println!("  [exFAT] load_bitmap: done OK");
                    return Ok(());
                }
                i += 32;
            }

            match self.next_cluster(cluster) {
                Some(next) => {
                    crate::debug_println!(
                        "  [exFAT] load_bitmap: following FAT chain cluster={} -> {}",
                        cluster,
                        next
                    );
                    cluster = next;
                }
                None => {
                    crate::debug_println!(
                        "  [exFAT] load_bitmap: end of cluster chain at cluster={}",
                        cluster
                    );
                    break;
                }
            }
        }

        crate::serial_verbose_println!("  exFAT: allocation bitmap not found!");
        Err(FsError::IoError)
    }

    /// Mark a bitmap byte's sector as dirty. Actual flush is deferred to `flush_metadata()`.
    fn mark_bitmap_dirty(&mut self, byte_idx: usize) {
        let sector_idx = byte_idx / 512;
        if sector_idx / 8 < self.bitmap_dirty.len() {
            self.bitmap_dirty[sector_idx / 8] |= 1 << (sector_idx % 8);
        }
    }

    fn count_free_clusters(&self) -> u32 {
        let mut used = 0u32;
        let full_bytes = self.cluster_count as usize / 8;
        for &byte in self.bitmap.iter().take(full_bytes) {
            used += byte.count_ones();
        }
        let rem = self.cluster_count as usize % 8;
        if rem != 0 && full_bytes < self.bitmap.len() {
            let mask = (1u8 << rem) - 1;
            used += (self.bitmap[full_bytes] & mask).count_ones();
        }
        self.cluster_count.saturating_sub(used)
    }

    /// Update the cached free-cluster count and its lock-free mirror.
    fn set_free_clusters(&mut self, value: u32) {
        self.free_clusters = value;
        self.free_clusters_shared
            .store(value as u64, AtomicOrdering::Relaxed);
    }

    /// Snapshot handles for [`ExFatFsDriver::cached_stats`]:
    /// (total_bytes, cluster_size_bytes, shared free-cluster counter).
    pub fn stats_handles(&self) -> (u64, u64, Arc<AtomicU64>) {
        let cluster_size = 1u64 << (self.bytes_per_sector_shift + self.sectors_per_cluster_shift);
        let total = self.cluster_count as u64 * cluster_size;
        (total, cluster_size, Arc::clone(&self.free_clusters_shared))
    }

    fn mark_cluster_allocated(&mut self, idx: u32) {
        let byte_idx = idx as usize / 8;
        let bit_idx = idx as usize % 8;
        if byte_idx >= self.bitmap.len() {
            return;
        }
        let mask = 1 << bit_idx;
        if self.bitmap[byte_idx] & mask == 0 {
            self.bitmap[byte_idx] |= mask;
            let v = self.free_clusters.saturating_sub(1);
            self.set_free_clusters(v);
            self.mark_bitmap_dirty(byte_idx);
        }
    }

    fn mark_cluster_free(&mut self, idx: u32) {
        if idx >= self.cluster_count {
            return;
        }
        let byte_idx = idx as usize / 8;
        let bit_idx = idx as usize % 8;
        if byte_idx >= self.bitmap.len() {
            return;
        }
        let mask = 1 << bit_idx;
        if self.bitmap[byte_idx] & mask != 0 {
            self.bitmap[byte_idx] &= !mask;
            let v = self.free_clusters.saturating_add(1).min(self.cluster_count);
            self.set_free_clusters(v);
            self.mark_bitmap_dirty(byte_idx);
        }
    }

    fn is_cluster_free_idx(&self, idx: u32) -> bool {
        if idx >= self.cluster_count {
            return false;
        }
        let byte_idx = idx as usize / 8;
        if byte_idx >= self.bitmap.len() {
            return false;
        }
        let bit_idx = idx as usize % 8;
        self.bitmap[byte_idx] & (1 << bit_idx) == 0
    }

    fn fat_entry_is_free_idx(&self, idx: u32) -> bool {
        if idx >= self.cluster_count {
            return false;
        }
        let cluster = idx + 2;
        let off = (cluster as usize) * 4;
        if off + 3 >= self.fat_cache.len() {
            return false;
        }
        u32::from_le_bytes([
            self.fat_cache[off],
            self.fat_cache[off + 1],
            self.fat_cache[off + 2],
            self.fat_cache[off + 3],
        ]) == EXFAT_FREE
    }

    fn mark_bitmap_allocated_for_stale_fat(&mut self, idx: u32, context: &str) {
        if idx >= self.cluster_count {
            return;
        }
        crate::serial_println!(
            "exFAT: repairing stale free bitmap bit for allocated cluster {} during {}",
            idx + 2,
            context
        );
        self.mark_cluster_allocated(idx);
    }

    fn find_free_cluster_idx(&self) -> Option<u32> {
        let count = self.cluster_count;
        if count == 0 || self.free_clusters == 0 {
            return None;
        }
        let hint = self.alloc_hint;
        let mut scanned = 0u32;
        let mut i = hint.min(count - 1);
        while scanned < count {
            let byte_idx = i as usize / 8;
            if byte_idx >= self.bitmap.len() {
                return None;
            }
            if self.bitmap[byte_idx] == 0xFF && i % 8 == 0 && i + 8 <= count && scanned + 8 <= count
            {
                i = (i + 8) % count;
                scanned += 8;
                continue;
            }
            if self.is_cluster_free_idx(i) {
                return Some(i);
            }
            i = (i + 1) % count;
            scanned += 1;
        }
        None
    }

    fn find_free_run_idx(&self, needed: u32) -> Option<u32> {
        let count = self.cluster_count;
        if needed == 0 || needed > count || self.free_clusters < needed {
            return None;
        }
        let mut scanned = 0u32;
        let mut i = self.alloc_hint.min(count - 1);
        let mut run_start = 0u32;
        let mut run_len = 0u32;

        while scanned < count {
            if run_len == 0 {
                let byte_idx = i as usize / 8;
                if byte_idx >= self.bitmap.len() {
                    return None;
                }
                if self.bitmap[byte_idx] == 0xFF
                    && i % 8 == 0
                    && i + 8 <= count
                    && scanned + 8 <= count
                {
                    i = (i + 8) % count;
                    scanned += 8;
                    continue;
                }
            }

            if self.is_cluster_free_idx(i) && (run_len > 0 || i + needed <= count) {
                if run_len == 0 {
                    run_start = i;
                }
                run_len += 1;
                if run_len == needed {
                    return Some(run_start);
                }
            } else {
                run_len = 0;
            }

            let next = (i + 1) % count;
            if next <= i {
                run_len = 0;
            }
            i = next;
            scanned += 1;
        }

        None
    }

    /// Allocate a single cluster. Marks bitmap + writes EOC to FAT (deferred flush).
    fn alloc_cluster(&mut self) -> Result<u32, FsError> {
        for _ in 0..self.cluster_count {
            let Some(i) = self.find_free_cluster_idx() else {
                return Err(FsError::NoSpace);
            };
            if !self.fat_entry_is_free_idx(i) {
                self.mark_bitmap_allocated_for_stale_fat(i, "alloc_cluster");
                self.alloc_hint = (i + 1) % self.cluster_count.max(1);
                continue;
            }
            let cluster = i + 2;
            self.write_fat_entry(cluster, EXFAT_EOC)?;
            self.mark_cluster_allocated(i);
            self.alloc_hint = (i + 1) % self.cluster_count.max(1);
            self.metadata_dirty = true;
            return Ok(cluster);
        }
        Err(FsError::NoSpace)
    }

    /// Allocate `n` contiguous clusters if possible, otherwise allocate `n` clusters
    /// linked via FAT chain. Returns the first cluster.
    fn alloc_clusters(&mut self, n: u32) -> Result<u32, FsError> {
        if n == 0 {
            return Err(FsError::IoError);
        }
        if self.free_clusters < n {
            return Err(FsError::NoSpace);
        }
        if n == 1 {
            return self.alloc_cluster();
        }

        // Try contiguous allocation first.
        if let Some(base) = self.find_free_run_idx(n) {
            let mut run_clean = true;
            for k in 0..n {
                let i = base + k;
                if !self.fat_entry_is_free_idx(i) {
                    self.mark_bitmap_allocated_for_stale_fat(i, "alloc_clusters");
                    run_clean = false;
                }
            }
            if run_clean {
                // Found contiguous run — allocate all at once
                for k in 0..n {
                    let i = base + k;
                    let cluster = i + 2;
                    let next = if k + 1 < n { cluster + 1 } else { EXFAT_EOC };
                    self.write_fat_entry(cluster, next)?;
                    self.mark_cluster_allocated(i);
                }
                self.alloc_hint = (base + n) % self.cluster_count.max(1);
                self.metadata_dirty = true;
                return Ok(base + 2);
            }
        }

        // Fallback: non-contiguous chain
        let first = self.alloc_cluster()?;
        let mut prev = first;
        for _ in 1..n {
            let c = self.alloc_cluster()?;
            self.write_fat_entry(prev, c)?;
            prev = c;
        }
        self.metadata_dirty = true;
        Ok(first)
    }

    /// Allocate the whole write in a single run, but never link speculative
    /// clusters past DataLength. Other exFAT implementations treat excess
    /// links on a closed file as corruption.
    fn append_alloc_count(&self, data_len: usize, cs: u32) -> u32 {
        data_len.div_ceil(cs as usize).max(1) as u32
    }

    /// Convert an on-disk NoFatChain extent into explicit FAT links before a
    /// write mutates it. The UEFI image builder stores regular files
    /// contiguous for fast reads; the write path needs a real FAT chain once it
    /// may extend or fragment the file.
    fn materialize_contiguous_chain(
        &mut self,
        start_cluster: u32,
        data_length: u64,
    ) -> Result<(), FsError> {
        if start_cluster < 2 || data_length == 0 {
            return Ok(());
        }
        self.validate_cluster(start_cluster, "materialize_contiguous_chain")?;

        let clusters =
            ((data_length + self.cluster_size() as u64 - 1) / self.cluster_size() as u64) as u32;
        if clusters == 0 {
            return Ok(());
        }

        let last = start_cluster
            .checked_add(clusters - 1)
            .ok_or(FsError::IoError)?;
        self.validate_cluster(last, "materialize_contiguous_chain end")?;

        for i in 0..clusters {
            let cluster = start_cluster + i;
            let next = if i + 1 < clusters {
                cluster + 1
            } else {
                EXFAT_EOC
            };
            self.write_fat_entry(cluster, next)?;
        }
        self.metadata_dirty = true;
        Ok(())
    }

    fn zero_file_gap(&mut self, first: u32, old_size: u64, gap_end: u64) -> Result<(), FsError> {
        if first < 2 || gap_end <= old_size {
            return Ok(());
        }

        let cs = self.cluster_size() as u64;
        let mut cluster = first;
        let mut cluster_offset = 0u64;

        while cluster_offset + cs <= old_size {
            cluster_offset += cs;
            match self.next_cluster(cluster) {
                Some(next) => cluster = next,
                None => {
                    let new = self.alloc_cluster()?;
                    self.write_fat_entry(cluster, new)?;
                    cluster = new;
                }
            }
        }

        let mut pos = old_size;
        while pos < gap_end {
            while cluster_offset + cs <= pos {
                cluster_offset += cs;
                match self.next_cluster(cluster) {
                    Some(next) => cluster = next,
                    None => {
                        let new = self.alloc_cluster()?;
                        self.write_fat_entry(cluster, new)?;
                        cluster = new;
                    }
                }
            }

            let start_in = (pos - cluster_offset) as usize;
            let end_in = (gap_end - cluster_offset).min(cs) as usize;
            let mut cbuf = vec![0u8; cs as usize];
            if start_in != 0 || end_in != cs as usize {
                self.read_cluster(cluster, &mut cbuf)?;
            }
            for b in &mut cbuf[start_in..end_in] {
                *b = 0;
            }
            self.write_cluster(cluster, &cbuf)?;
            pos = cluster_offset + end_in as u64;
        }

        self.metadata_dirty = true;
        Ok(())
    }

    /// Free a cluster chain (FAT-chained or contiguous).
    fn free_chain(
        &mut self,
        start: u32,
        contiguous: bool,
        data_length: u64,
    ) -> Result<(), FsError> {
        if start < 2 {
            return Ok(());
        }
        if self.pinned_swap.contains(&start) {
            return Err(FsError::PermissionDenied);
        }
        self.unwritten.get_mut().remove(&start);
        if contiguous {
            let cs = self.cluster_size() as u64;
            let n = ((data_length + cs - 1) / cs) as u32;
            for j in 0..n {
                let idx = (start - 2 + j) as usize;
                self.mark_cluster_free(idx as u32);
            }
        } else {
            let mut c = start;
            loop {
                let next = self.next_cluster(c);
                let idx = (c - 2) as usize;
                self.write_fat_entry(c, EXFAT_FREE)?;
                self.mark_cluster_free(idx as u32);
                match next {
                    Some(n) => c = n,
                    None => break,
                }
            }
        }
        self.metadata_dirty = true;
        Ok(())
    }

    // =================================================================
    // Directory entry parsing
    // =================================================================

    /// Compute the exFAT entry-set checksum (skipping bytes 2-3 of the first entry).
    fn entry_set_checksum(data: &[u8], entry_count: usize) -> u16 {
        let total = entry_count * 32;
        let mut cs: u16 = 0;
        for i in 0..total.min(data.len()) {
            if i == 2 || i == 3 {
                continue;
            }
            cs = ((cs << 15) | (cs >> 1)).wrapping_add(data[i] as u16);
        }
        cs
    }

    /// Compute the exFAT name hash over a UTF-16 name (upper-cased).
    fn name_hash(name: &[u16]) -> u16 {
        let mut h: u16 = 0;
        for &ch in name {
            let uc = Self::upcase(ch);
            h = ((h << 15) | (h >> 1)).wrapping_add((uc & 0xFF) as u16);
            h = ((h << 15) | (h >> 1)).wrapping_add((uc >> 8) as u16);
        }
        h
    }

    /// Simple ASCII upper-case (sufficient for our OS — no full Unicode upcase table).
    #[inline]
    fn upcase(ch: u16) -> u16 {
        if ch >= 0x61 && ch <= 0x7A {
            ch - 0x20
        } else {
            ch
        }
    }

    /// Read all raw directory data from a cluster chain.
    fn read_dir_raw(&self, cluster: u32) -> Result<Vec<u8>, FsError> {
        let cs = self.cluster_size() as usize;
        let mut result = Vec::new();
        let mut cur = cluster;
        let mut chain_len = 0u32;
        loop {
            let mut cbuf = vec![0u8; cs];
            self.read_cluster(cur, &mut cbuf)?;
            result.extend_from_slice(&cbuf);
            chain_len += 1;
            let fat_off = (cur as usize) * 4;
            let fat_raw = if fat_off + 3 < self.fat_cache.len() {
                u32::from_le_bytes([
                    self.fat_cache[fat_off],
                    self.fat_cache[fat_off + 1],
                    self.fat_cache[fat_off + 2],
                    self.fat_cache[fat_off + 3],
                ])
            } else {
                0xDEAD_BEEF
            };
            // crate::serial_println!("  [exFAT] read_dir_raw: cluster={} fat_raw={:#010x} chain_pos={}",
            //     cur, fat_raw, chain_len);
            match self.next_cluster(cur) {
                Some(next) => {
                    cur = next;
                }
                None => break,
            }
        }
        // crate::serial_println!("  [exFAT] read_dir_raw: start={} chain={} total_bytes={}",
        //     cluster, chain_len, result.len());
        Ok(result)
    }

    /// Collect the UTF-16 name from an entry set starting at `base_offset` in `buf`.
    fn collect_name(
        buf: &[u8],
        base_offset: usize,
        secondary_count: u8,
        name_length: usize,
    ) -> Vec<u16> {
        let total = 1 + secondary_count as usize;
        let mut name = Vec::with_capacity(name_length);
        // FileName entries start at index 2 (after File + Stream)
        let mut fn_idx = 2;
        while fn_idx < total && name.len() < name_length {
            let off = base_offset + fn_idx * 32;
            if off + 32 > buf.len() || buf[off] != ENTRY_FILENAME {
                break;
            }
            for j in 0..15 {
                if name.len() >= name_length {
                    break;
                }
                let ch = u16::from_le_bytes([buf[off + 2 + j * 2], buf[off + 3 + j * 2]]);
                name.push(ch);
            }
            fn_idx += 1;
        }
        name
    }

    fn encode_name_utf16(name: &str) -> Vec<u16> {
        let mut out = Vec::new();
        for ch in name.chars() {
            let mut buf = [0u16; 2];
            let encoded = ch.encode_utf16(&mut buf);
            out.extend(encoded.iter().map(|&unit| allowed_unit(unit)));
        }
        out
    }

    fn utf16_name_to_string(name: &[u16]) -> Option<String> {
        let mut out = String::new();
        let mut i = 0;
        while i < name.len() {
            let ch = plain_unit(name[i]);
            if (0xD800..=0xDBFF).contains(&ch) {
                if i + 1 >= name.len() {
                    return None;
                }
                let lo = name[i + 1];
                if !(0xDC00..=0xDFFF).contains(&lo) {
                    return None;
                }
                let code = 0x10000 + (((ch as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
                out.push(core::char::from_u32(code)?);
                i += 2;
            } else if (0xDC00..=0xDFFF).contains(&ch) {
                return None;
            } else {
                out.push(core::char::from_u32(ch as u32)?);
                i += 1;
            }
        }
        Some(out)
    }

    /// Case-insensitive comparison of two UTF-16 names.
    fn names_equal_utf16(utf16: &[u16], rhs: &[u16]) -> bool {
        if utf16.len() != rhs.len() {
            return false;
        }
        for (i, &ch) in utf16.iter().enumerate() {
            // Older volumes hold forbidden characters as they are.
            if Self::upcase(allowed_unit(ch)) != Self::upcase(allowed_unit(rhs[i])) {
                return false;
            }
        }
        true
    }

    /// Find a named entry in a raw directory buffer.
    fn find_entry_in_buf(&self, buf: &[u8], name: &str) -> Option<FoundEntry> {
        let target_name = Self::encode_name_utf16(name);
        self.find_entry_in_buf_utf16(buf, &target_name)
    }

    /// Find a named entry in a raw directory buffer.
    fn find_entry_in_buf_utf16(&self, buf: &[u8], target_name: &[u16]) -> Option<FoundEntry> {
        let mut i = 0;
        while i + 32 <= buf.len() {
            let etype = buf[i];
            if etype == 0x00 {
                // Skip empty slots — directory may span multiple clusters
                i += 32;
                continue;
            }
            if etype != ENTRY_FILE {
                i += 32;
                continue;
            }

            let secondary_count = buf[i + 1];
            let attributes = u16::from_le_bytes([buf[i + 4], buf[i + 5]]);
            let total = 1 + secondary_count as usize;
            if total < 2 || i + total * 32 > buf.len() {
                break;
            }

            // Stream Extension at i+32
            let s = i + 32;
            if buf[s] != ENTRY_STREAM {
                i += 32;
                continue;
            }

            let general_flags = buf[s + 1];
            let contiguous = general_flags & FLAG_CONTIGUOUS != 0;
            let name_length = buf[s + 3] as usize;
            let first_cluster = u32::from_le_bytes(buf[s + 20..s + 24].try_into().ok()?);
            let data_length = u64::from_le_bytes(buf[s + 24..s + 32].try_into().ok()?);

            // Read uid/gid/mode from File Directory Entry reserved bytes 6-11
            let entry_uid = u16::from_le_bytes([buf[i + 6], buf[i + 7]]);
            let entry_gid = u16::from_le_bytes([buf[i + 8], buf[i + 9]]);
            let entry_mode = u16::from_le_bytes([buf[i + 10], buf[i + 11]]);
            let entry_mode = if entry_mode == 0 { 0xFFF } else { entry_mode };

            let collected = Self::collect_name(buf, i, secondary_count, name_length);
            if Self::names_equal_utf16(&collected, target_name) {
                return Some(FoundEntry {
                    unwritten: swap::unwritten_stream(attributes, data_length, &buf[s..]),
                    first_cluster,
                    data_length,
                    attributes,
                    contiguous,
                    file_entry_offset: i,
                    secondary_count,
                    uid: entry_uid,
                    gid: entry_gid,
                    mode: entry_mode,
                    times: timestamps::read(&buf[i..]),
                });
            }

            i += total * 32;
        }
        None
    }

    fn index_dir_entries_from_buf(&self, dir_cluster: u32, buf: &[u8]) -> bool {
        let mut complete = true;
        let mut i = 0;
        while i + 32 <= buf.len() {
            let etype = buf[i];
            if etype == 0x00 {
                i += 32;
                continue;
            }
            if etype != ENTRY_FILE {
                i += 32;
                continue;
            }

            let secondary_count = buf[i + 1];
            let total = 1 + secondary_count as usize;
            if total < 2 || i + total * 32 > buf.len() {
                break;
            }
            let s = i + 32;
            if buf[s] != ENTRY_STREAM {
                i += 32;
                continue;
            }

            let attributes = u16::from_le_bytes([buf[i + 4], buf[i + 5]]);
            let general_flags = buf[s + 1];
            let contiguous = general_flags & FLAG_CONTIGUOUS != 0;
            let name_length = buf[s + 3] as usize;
            let first_cluster = match buf[s + 20..s + 24].try_into() {
                Ok(bytes) => u32::from_le_bytes(bytes),
                Err(_) => break,
            };
            let data_length = match buf[s + 24..s + 32].try_into() {
                Ok(bytes) => u64::from_le_bytes(bytes),
                Err(_) => break,
            };
            let uid = u16::from_le_bytes([buf[i + 6], buf[i + 7]]);
            let gid = u16::from_le_bytes([buf[i + 8], buf[i + 9]]);
            let mode = u16::from_le_bytes([buf[i + 10], buf[i + 11]]);
            let mode = if mode == 0 { 0xFFF } else { mode };
            let collected = Self::collect_name(buf, i, secondary_count, name_length);
            if let Some(name) = Self::utf16_name_to_string(&collected) {
                complete &= self.dir_cache_insert(
                    dir_cluster,
                    &name,
                    FoundEntry {
                        unwritten: swap::unwritten_stream(attributes, data_length, &buf[s..]),
                        first_cluster,
                        data_length,
                        attributes,
                        contiguous,
                        file_entry_offset: i,
                        secondary_count,
                        uid,
                        gid,
                        mode,
                        times: timestamps::read(&buf[i..]),
                    },
                );
            }
            i += total * 32;
        }
        complete
    }

    fn ensure_dir_indexed(&self, dir_cluster: u32) -> Result<(), FsError> {
        if self.dir_cache_is_indexed(dir_cluster) {
            return Ok(());
        }
        self.dir_cache_clear_dir(dir_cluster);
        let raw = self.read_dir_raw(dir_cluster)?;
        if self.index_dir_entries_from_buf(dir_cluster, &raw) {
            self.dir_cache_mark_indexed(dir_cluster);
        }
        Ok(())
    }

    fn dir_cluster_chain(&self, start_cluster: u32) -> Result<Vec<u32>, FsError> {
        let mut clusters = Vec::new();
        let mut cur = start_cluster;
        loop {
            self.validate_cluster(cur, "dir_cluster_chain")?;
            clusters.push(cur);
            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => return Ok(clusters),
            }
        }
    }

    /// Parse directory entries for listing (readdir).
    fn parse_dir_entries(&self, buf: &[u8], entries: &mut Vec<DirEntry>) {
        let mut i = 0;
        while i + 32 <= buf.len() {
            let etype = buf[i];
            if etype == 0x00 {
                // Skip empty slots — directory may span multiple clusters
                i += 32;
                continue;
            }
            if etype != ENTRY_FILE {
                i += 32;
                continue;
            }

            let secondary_count = buf[i + 1];
            let attributes = u16::from_le_bytes([buf[i + 4], buf[i + 5]]);
            let total = 1 + secondary_count as usize;
            if total < 2 || i + total * 32 > buf.len() {
                break;
            }

            let s = i + 32;
            if s + 32 > buf.len() || buf[s] != ENTRY_STREAM {
                i += 32;
                continue;
            }

            let name_length = buf[s + 3] as usize;
            let data_length = match buf[s + 24..s + 32].try_into() {
                Ok(arr) => u64::from_le_bytes(arr),
                Err(_) => {
                    i += 32;
                    continue;
                }
            };

            let collected = Self::collect_name(buf, i, secondary_count, name_length);
            let name_str = Self::utf16_to_string(&collected);

            let file_type = if attributes & ATTR_DIRECTORY != 0 {
                FileType::Directory
            } else {
                FileType::Regular
            };

            let is_symlink = attributes & ATTR_SYMLINK != 0;

            // Read uid/gid/mode from File Directory Entry reserved bytes 6-11
            let uid = u16::from_le_bytes([buf[i + 6], buf[i + 7]]);
            let gid = u16::from_le_bytes([buf[i + 8], buf[i + 9]]);
            let mode = u16::from_le_bytes([buf[i + 10], buf[i + 11]]);
            // Default mode 0xFFF if unset (all zeros on disk means legacy/unset)
            let mode = if mode == 0 { 0xFFF } else { mode };

            if attributes & links::ATTR_LINK != 0 {
                let name = FoundEntry {
                    unwritten: false, first_cluster: 0, data_length: 0, attributes,
                    contiguous: false, file_entry_offset: i, secondary_count,
                    uid, gid, mode, times: FileTimes::default(),
                };
                if let Some(Ok(file)) = name.link().map(|id| self.object(id)) {
                    entries.push(DirEntry {
                        mtime: file.times.mtime,
                        dos_attrs: file.attributes as u8 & DOS_MASK,
                        name: name_str,
                        file_type,
                        size: file.data_length,
                        is_symlink: false,
                        uid: file.uid,
                        gid: file.gid,
                        mode: file.mode,
                    });
                    i += total * 32;
                    continue;
                }
            }

            entries.push(DirEntry {
                mtime: timestamps::read(&buf[i..i + 32]).mtime,
                dos_attrs: attributes as u8 & DOS_MASK,
                name: name_str,
                file_type,
                size: data_length,
                is_symlink,
                uid,
                gid,
                mode,
            });

            i += total * 32;
        }
    }

    fn dir_raw_has_active_entries(buf: &[u8]) -> bool {
        let mut i = 0;
        while i + 32 <= buf.len() {
            let etype = buf[i];
            if etype == 0x00 {
                i += 32;
                continue;
            }
            if etype != ENTRY_FILE {
                i += 32;
                continue;
            }
            return true;
        }
        false
    }

    fn validate_found_entry_cluster(&self, found: &FoundEntry, name: &str) -> Result<(), FsError> {
        if found.first_cluster >= 2 {
            self.validate_cluster(found.first_cluster, "directory entry")?;
            self.note_swap_stream(found);
            return Ok(());
        }
        if found.data_length == 0 && (found.attributes & ATTR_DIRECTORY) == 0 {
            return Ok(());
        }
        crate::serial_println!(
            "exFAT: entry '{}' has invalid first_cluster={} len={} attrs={:#x}",
            name,
            found.first_cluster,
            found.data_length,
            found.attributes
        );
        Err(FsError::IoError)
    }

    /// Convert UTF-16LE code units to a UTF-8 `String`.
    fn utf16_to_string(chars: &[u16]) -> String {
        let mut s = String::new();
        let mut i = 0;
        while i < chars.len() {
            let ch = plain_unit(chars[i]);
            if ch == 0 {
                break;
            }
            let scalar = if (0xD800..=0xDBFF).contains(&ch) && i + 1 < chars.len() {
                let lo = chars[i + 1];
                if (0xDC00..=0xDFFF).contains(&lo) {
                    i += 1;
                    let high = (ch as u32) - 0xD800;
                    let low = (lo as u32) - 0xDC00;
                    char::from_u32(0x1_0000 + ((high << 10) | low)).unwrap_or('\u{FFFD}')
                } else {
                    '\u{FFFD}'
                }
            } else if (0xDC00..=0xDFFF).contains(&ch) {
                '\u{FFFD}'
            } else {
                char::from_u32(ch as u32).unwrap_or('\u{FFFD}')
            };
            s.push(scalar);
            i += 1;
        }
        s
    }

    fn validate_name_utf16_len(name: &str) -> Result<Vec<u16>, FsError> {
        let utf16 = Self::encode_name_utf16(name);
        if utf16.is_empty() || utf16.len() > 255 {
            return Err(FsError::InvalidPath);
        }
        Ok(utf16)
    }

    fn build_entry_set_from_utf16(
        utf16: &[u16],
        attributes: u16,
        first_cluster: u32,
        data_length: u64,
        contiguous: bool,
        uid: u16,
        gid: u16,
        mode: u16,
    ) -> Vec<u8> {
        let name_len = utf16.len();
        let fn_entries = (name_len + 14) / 15;
        let secondary = 1 + fn_entries; // Stream + FileName(s)
        let total = 1 + secondary;
        let mut set = vec![0u8; total * 32];

        // -- File Directory Entry (0x85) --
        set[0] = ENTRY_FILE;
        set[1] = secondary as u8;
        // [2..3] = SetChecksum (filled last)
        set[4..6].copy_from_slice(&attributes.to_le_bytes());
        // [6..11] = uid/gid/mode in reserved bytes
        set[6..8].copy_from_slice(&uid.to_le_bytes());
        set[8..10].copy_from_slice(&gid.to_le_bytes());
        set[10..12].copy_from_slice(&mode.to_le_bytes());
        // [12..15] = LastModifiedTimestamp (exFAT format)
        let now = current_exfat_timestamp();
        set[12..16].copy_from_slice(&now.to_le_bytes());
        set[16..20].copy_from_slice(&now.to_le_bytes());

        // -- Stream Extension (0xC0) --
        let s = 32;
        set[s] = ENTRY_STREAM;
        let mut flags: u8 = 0x01; // AllocationPossible
        if contiguous {
            flags |= FLAG_CONTIGUOUS;
        }
        set[s + 1] = flags;
        set[s + 3] = name_len as u8;
        let nh = Self::name_hash(utf16);
        set[s + 4..s + 6].copy_from_slice(&nh.to_le_bytes());
        set[s + 8..s + 16].copy_from_slice(&data_length.to_le_bytes()); // ValidDataLength
        set[s + 20..s + 24].copy_from_slice(&first_cluster.to_le_bytes());
        set[s + 24..s + 32].copy_from_slice(&data_length.to_le_bytes()); // DataLength

        // -- FileName entries (0xC1) --
        for fi in 0..fn_entries {
            let f = (2 + fi) * 32;
            set[f] = ENTRY_FILENAME;
            for j in 0..15 {
                let ci = fi * 15 + j;
                let ch = if ci < utf16.len() { utf16[ci] } else { 0x0000 };
                set[f + 2 + j * 2..f + 4 + j * 2].copy_from_slice(&ch.to_le_bytes());
            }
        }

        // -- Checksum --
        let checksum = Self::entry_set_checksum(&set, total);
        set[2..4].copy_from_slice(&checksum.to_le_bytes());

        set
    }

    // =================================================================
    // Public API — lookup
    // =================================================================

    /// Look up a file/directory by path.
    /// Returns `(encoded_inode, file_type, size)` where encoded_inode has
    /// the contiguous bit set if the file uses NoFatChain.
    pub fn lookup(&self, path: &str) -> Result<(u32, FileType, u64), FsError> {
        // Used for directories only. Files need `resolve_exfat_path`.
        self.lookup_with_metadata(path)
            .map(|r| (r.inode, r.file_type, r.size))
            .map_err(FsError::as_parent)
    }

    pub(crate) fn lookup_with_metadata(&self, path: &str) -> Result<ResolvedEntry, FsError> {
        let path = path.trim_start_matches('/');
        if path.is_empty() {
            return Ok(ResolvedEntry {
                dos_attrs: 0,
                inode: self.root_cluster,
                file_type: FileType::Directory,
                size: 0,
                is_symlink: false,
                uid: 0,
                gid: 0,
                mode: 0xFFF,
                times: FileTimes::default(),
            });
        }

        let components: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let mut current_cluster = self.root_cluster;

        for (idx, component) in components.iter().enumerate() {
            let is_last = idx == components.len() - 1;
            let cached = self.dir_cache_lookup(current_cluster, component);
            let found = if let Some(found) = cached {
                Some(found)
            } else {
                let dir_data = self.read_dir_raw(current_cluster)?;
                let found = self.find_entry_in_buf(&dir_data, component);
                if let Some(found) = found {
                    self.dir_cache_insert(current_cluster, component, found);
                }
                found
            };

            match found {
                Some(found) => {
                    self.validate_found_entry_cluster(&found, component)?;
                    let is_dir = found.attributes & ATTR_DIRECTORY != 0;
                    if is_last {
                        let found = found.plain()?;
                        let ft = if is_dir {
                            FileType::Directory
                        } else {
                            FileType::Regular
                        };
                        let inode = encode_inode(found.first_cluster, found.contiguous);
                        return Ok(ResolvedEntry {
                            dos_attrs: found.attributes as u8 & DOS_MASK,
                            inode,
                            file_type: ft,
                            size: found.data_length,
                            is_symlink: found.attributes & ATTR_SYMLINK != 0,
                            uid: found.uid,
                            gid: found.gid,
                            mode: found.mode,
                            times: found.times,
                        });
                    } else if !is_dir {
                        return Err(FsError::NotADirectory);
                    } else {
                        current_cluster = found.first_cluster;
                    }
                }
                None => return Err(FsError::NotFound),
            }
        }

        Err(FsError::NotFound)
    }

    /// Look up a single name in a directory.
    /// Returns `(encoded_inode, file_type, size, is_symlink)`.
    /// Lookup a name in a directory.
    /// Returns (inode, file_type, size, is_symlink, uid, gid, mode, times).
    pub fn lookup_in_dir(
        &self,
        dir_cluster: u32,
        name: &str,
    ) -> Result<(u32, FileType, u64, bool, u16, u16, u16, FileTimes, u8), FsError> {
        if let Some(found) = self.dir_cache_lookup(dir_cluster, name) {
            self.validate_found_entry_cluster(&found, name)?;
            let found = found.plain()?;
            let is_symlink = found.attributes & ATTR_SYMLINK != 0;
            let is_dir = found.attributes & ATTR_DIRECTORY != 0;
            let ft = if is_dir {
                FileType::Directory
            } else {
                FileType::Regular
            };
            let inode = encode_inode(found.first_cluster, found.contiguous);
            return Ok((
                inode,
                ft,
                found.data_length,
                is_symlink,
                found.uid,
                found.gid,
                found.mode,
                found.times,
                found.attributes as u8 & DOS_MASK,
            ));
        }

        let raw = self.read_dir_raw(dir_cluster)?;
        match self.find_entry_in_buf(&raw, name) {
            Some(found) => {
                self.validate_found_entry_cluster(&found, name)?;
                self.dir_cache_insert(dir_cluster, name, found);
                let found = found.plain()?;
                let is_symlink = found.attributes & ATTR_SYMLINK != 0;
                let is_dir = found.attributes & ATTR_DIRECTORY != 0;
                let ft = if is_dir {
                    FileType::Directory
                } else {
                    FileType::Regular
                };
                let inode = encode_inode(found.first_cluster, found.contiguous);
                Ok((
                    inode,
                    ft,
                    found.data_length,
                    is_symlink,
                    found.uid,
                    found.gid,
                    found.mode,
                    found.times,
                    found.attributes as u8 & DOS_MASK,
                ))
            }
            None => Err(FsError::NotFound),
        }
    }

    /// Get the (uid, gid, mode) for a path.
    pub fn get_permissions(&self, path: &str) -> Result<(u16, u16, u16), FsError> {
        let path = path.trim_start_matches('/');
        if path.is_empty() {
            // Root directory: uid=0, gid=0, full access
            return Ok((0, 0, 0xFFF));
        }

        let components: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let mut current_cluster = self.root_cluster;

        for (idx, component) in components.iter().enumerate() {
            let is_last = idx == components.len() - 1;
            let dir_data = self.read_dir_raw(current_cluster)?;

            match self.find_entry_in_buf(&dir_data, component) {
                Some(found) => {
                    self.validate_found_entry_cluster(&found, component)?;
                    if is_last {
                        let found = found.plain()?;
                        return Ok((found.uid, found.gid, found.mode));
                    }
                    if found.attributes & ATTR_DIRECTORY != 0 {
                        current_cluster = found.first_cluster;
                    } else {
                        return Err(FsError::NotADirectory);
                    }
                }
                None => return Err(FsError::NotFound),
            }
        }

        Err(FsError::NotFound)
    }

    /// Set the mode bits for a path (update bytes 10-11 of the File Directory Entry).
    pub fn set_mode(&mut self, path: &str, mode: u16) -> Result<(), FsError> {
        self.patch_metadata(path, |entry, _| {
            entry[10..12].copy_from_slice(&mode.to_le_bytes());
            Ok(())
        }).map(|_| ())
    }

    pub fn set_owner(&mut self, path: &str, uid: u16, gid: u16) -> Result<(), FsError> {
        self.patch_metadata(path, |entry, _| {
            entry[6..8].copy_from_slice(&uid.to_le_bytes());
            entry[8..10].copy_from_slice(&gid.to_le_bytes());
            Ok(())
        }).map(|_| ())
    }

    pub(crate) fn set_dos_attributes(
        &mut self,
        path: &str,
        attrs: u8,
        checked: (u16, u16, u16),
    ) -> Result<(), FsError> {
        self.patch_metadata(path, |entry, found| {
            if checked != (found.uid, found.gid, found.mode)
                || found.attributes & ATTR_SYMLINK != 0
                || found.unwritten
            {
                return Err(FsError::PermissionDenied);
            }
            entry[4] = (entry[4] & !DOS_MASK) | (attrs & DOS_MASK);
            Ok(())
        }).map(|_| ())
    }

    pub(crate) fn set_times(
        &mut self,
        path: &str,
        change: TimeUpdate,
        checked_permissions: (u16, u16, u16),
    ) -> Result<FileTimes, FsError> {
        self.patch_metadata(path, |entry, found| {
            // Revalidate the caller's ownership / access check while holding
            // the volume lock, before touching the directory entry.
            if checked_permissions != (found.uid, found.gid, found.mode) {
                return Err(FsError::PermissionDenied);
            }
            if !timestamps::apply(entry, change) {
                return Err(FsError::InvalidPath);
            }
            Ok(())
        })
    }

    fn patch_metadata(
        &mut self,
        path: &str,
        patch: impl FnOnce(&mut [u8], FoundEntry) -> Result<(), FsError>,
    ) -> Result<FileTimes, FsError> {
        let path = path.trim_start_matches('/');
        if path.is_empty() {
            return Err(FsError::InvalidPath); // Can't change root
        }

        // Split into parent dir + filename
        let (parent_path, filename) = match path.rfind('/') {
            Some(pos) => (&path[..pos], &path[pos + 1..]),
            None => ("", path),
        };

        // Resolve parent cluster
        let parent_cluster = if parent_path.is_empty() {
            self.root_cluster
        } else {
            match self.lookup(parent_path)? {
                (cluster, FileType::Directory, _) => cluster,
                _ => return Err(FsError::NotADirectory),
            }
        };

        self.patch_metadata_in_dir(decode_inode(parent_cluster).0, filename, patch)
    }

    fn patch_metadata_in_dir(
        &mut self,
        parent_cluster: u32,
        filename: &str,
        patch: impl FnOnce(&mut [u8], FoundEntry) -> Result<(), FsError>,
    ) -> Result<FileTimes, FsError> {
        let cs = self.cluster_size() as usize;
        let mut cur = parent_cluster;
        loop {
            let mut cbuf = vec![0u8; cs];
            self.read_cluster(cur, &mut cbuf)?;

            if let Some(found) = self.find_entry_in_buf(&cbuf, filename) {
                if let Some(id) = found.link() {
                    return Err(FsError::HardLink(id));
                }
                if self.pinned_swap.contains(&found.first_cluster) {
                    return Err(FsError::PermissionDenied);
                }
                let i = found.file_entry_offset;
                patch(&mut cbuf[i..i + 32], found)?;
                // Recompute checksum
                let total = 1 + found.secondary_count as usize;
                let checksum = Self::entry_set_checksum(&cbuf[i..i + total * 32], total);
                cbuf[i + 2..i + 4].copy_from_slice(&checksum.to_le_bytes());
                // Write back
                self.write_cluster(cur, &cbuf)?;
                let updated = self.find_entry_in_buf(&cbuf[i..], filename).ok_or(FsError::IoError)?;
                self.dir_cache_insert(parent_cluster, filename, FoundEntry { file_entry_offset: i, ..updated });
                self.metadata_dirty = true;
                return Ok(updated.times);
            }

            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => return Err(FsError::NotFound),
            }
        }
    }

    // =================================================================
    // Public API — directory listing
    // =================================================================

    /// List all entries in a directory given its first cluster.
    pub fn read_dir(&self, cluster: u32) -> Result<Vec<DirEntry>, FsError> {
        let mut entries = Vec::new();
        let raw = self.read_dir_raw(cluster)?;
        self.parse_dir_entries(&raw, &mut entries);
        if cluster == self.root_cluster && links::any() {
            entries.retain(|e| e.name != links::STORE);
        }
        Ok(entries)
    }

    // =================================================================
    // Public API — file read
    // =================================================================

    /// Read bytes from a file starting at `offset` into `buf`.
    /// `inode` is the encoded inode (cluster + contiguous bit).
    pub fn read_file(&self, inode: u32, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let (start_cluster, contiguous) = decode_inode(inode);
        if let Some(size) = self.unwritten.borrow().get(&start_cluster).copied() {
            let n = size.saturating_sub(offset).min(buf.len() as u64) as usize;
            buf[..n].fill(0);
            return Ok(n);
        }
        if start_cluster < 2 || buf.is_empty() {
            return Ok(0);
        }

        let cs = self.cluster_size();
        let spc = self.sectors_per_cluster();

        if contiguous {
            return self.read_file_contiguous(start_cluster, offset, buf, cs, spc);
        }

        // Non-contiguous: follow FAT chain, batch contiguous runs
        let mut cluster = start_cluster;
        let mut bytes_skipped = 0u64;

        // Skip clusters before offset
        while bytes_skipped + cs as u64 <= offset {
            bytes_skipped += cs as u64;
            match self.next_cluster(cluster) {
                Some(next) => cluster = next,
                None => return Ok(0),
            }
        }

        let mut bytes_read = 0usize;

        loop {
            let start_in_run = if bytes_skipped < offset {
                (offset - bytes_skipped) as usize
            } else {
                0
            };
            let bytes_needed = buf.len() - bytes_read + start_in_run;
            let max_clusters = ((bytes_needed as u32 + cs - 1) / cs).max(1);

            let run_start_lba = self.cluster_to_lba(cluster)?;
            let mut run_clusters: u32 = 1;
            let mut last_cluster = cluster;

            while run_clusters < max_clusters {
                match self.next_cluster(last_cluster) {
                    Some(next) if next == last_cluster + 1 => {
                        run_clusters += 1;
                        last_cluster = next;
                    }
                    _ => break,
                }
            }

            let run_bytes = (run_clusters * cs) as usize;
            let available = run_bytes - start_in_run;
            let to_copy = available.min(buf.len() - bytes_read);

            if start_in_run == 0 && to_copy == run_bytes {
                self.read_sectors(
                    run_start_lba,
                    run_clusters * spc,
                    &mut buf[bytes_read..bytes_read + run_bytes],
                )?;
            } else {
                let mut tmp = vec![0u8; run_bytes];
                self.read_sectors(run_start_lba, run_clusters * spc, &mut tmp)?;
                buf[bytes_read..bytes_read + to_copy]
                    .copy_from_slice(&tmp[start_in_run..start_in_run + to_copy]);
            }

            bytes_read += to_copy;
            bytes_skipped += run_clusters as u64 * cs as u64;

            if bytes_read >= buf.len() {
                break;
            }

            match self.next_cluster(last_cluster) {
                Some(next) => cluster = next,
                None => break,
            }
        }

        Ok(bytes_read)
    }

    /// Optimized contiguous-file read (NoFatChain — clusters are sequential).
    fn read_file_contiguous(
        &self,
        start_cluster: u32,
        offset: u64,
        buf: &mut [u8],
        cs: u32,
        spc: u32,
    ) -> Result<usize, FsError> {
        // Cluster index after u64 division — exFAT cluster numbers are u32 on disk.
        let first_cluster = start_cluster + (offset / cs as u64) as u32;
        let byte_in_first = (offset % cs as u64) as usize;

        if byte_in_first == 0 {
            // Aligned — single batch read
            let needed_clusters = ((buf.len() as u32 + cs - 1) / cs).max(1);
            let total_sectors = needed_clusters * spc;
            let total_bytes = total_sectors as usize * 512;

            if total_bytes == buf.len() {
                let lba = self.cluster_to_lba(first_cluster)?;
                self.read_sectors(lba, total_sectors, buf)?;
            } else {
                let mut tmp = vec![0u8; total_bytes];
                let lba = self.cluster_to_lba(first_cluster)?;
                self.read_sectors(lba, total_sectors, &mut tmp)?;
                let copy_len = buf.len().min(total_bytes);
                buf[..copy_len].copy_from_slice(&tmp[..copy_len]);
            }
            return Ok(buf.len());
        }

        // Unaligned start — read first partial cluster, then batch the rest
        let mut bytes_read = 0usize;
        let first_avail = cs as usize - byte_in_first;
        let first_copy = first_avail.min(buf.len());

        let mut cbuf = vec![0u8; cs as usize];
        self.read_cluster(first_cluster, &mut cbuf)?;
        buf[..first_copy].copy_from_slice(&cbuf[byte_in_first..byte_in_first + first_copy]);
        bytes_read += first_copy;

        if bytes_read < buf.len() {
            let remaining = buf.len() - bytes_read;
            let needed_clusters = ((remaining as u32 + cs - 1) / cs).max(1);
            let total_sectors = needed_clusters * spc;
            let total_bytes = total_sectors as usize * 512;
            let next_cluster = first_cluster + 1;
            let lba = self.cluster_to_lba(next_cluster)?;

            if total_bytes <= remaining {
                self.read_sectors(
                    lba,
                    total_sectors,
                    &mut buf[bytes_read..bytes_read + total_bytes],
                )?;
                bytes_read += total_bytes;
            } else {
                let mut tmp = vec![0u8; total_bytes];
                self.read_sectors(lba, total_sectors, &mut tmp)?;
                let copy_len = remaining.min(total_bytes);
                buf[bytes_read..bytes_read + copy_len].copy_from_slice(&tmp[..copy_len]);
                bytes_read += copy_len;
            }
        }

        Ok(bytes_read)
    }

    /// Build a read plan (for lock-free I/O in `read_file_to_vec`).
    pub fn get_file_read_plan(&self, inode: u32, file_size: u64) -> ExFatReadPlan {
        let (start_cluster, contiguous) = decode_inode(inode);
        let zero_filled = self.is_unwritten(start_cluster);
        let spc = self.sectors_per_cluster();
        let mut runs = runs::Runs::default();

        if zero_filled || file_size == 0 || start_cluster < 2 {
            return ExFatReadPlan {
                runs,
                base_offset: 0,
                zero_filled,
                file_size,
                disk_id: self.device_id,
                hint_offset: 0,
                hint_cluster: 0,
            };
        }

        if contiguous {
            let cs = self.cluster_size() as u64;
            // Cluster count after u64 division — fits u32 (exFAT cluster numbers are u32 on disk).
            let n = ((file_size + cs - 1) / cs) as u32;
            let lba = match self.cluster_to_lba(start_cluster) {
                Ok(l) => l,
                Err(_) => {
                    // Corrupt start cluster: file is unreadable. Return an empty
                    // plan (short read upstream) rather than panicking.
                    return ExFatReadPlan {
                        runs: runs::Runs::default(),
                        base_offset: 0,
                        zero_filled,
                        file_size,
                        disk_id: self.device_id,
                        hint_offset: 0,
                        hint_cluster: 0,
                    };
                }
            };
            runs.push((lba, n * spc));
            return ExFatReadPlan {
                runs,
                base_offset: 0,
                zero_filled,
                file_size,
                disk_id: self.device_id,
                hint_offset: n.saturating_sub(1) as u64 * cs,
                hint_cluster: start_cluster.saturating_add(n.saturating_sub(1)),
            };
        }

        // Follow FAT chain, coalesce contiguous runs
        let mut cluster = start_cluster;
        loop {
            let run_start_lba = match self.cluster_to_lba(cluster) {
                Ok(l) => l,
                // Corrupt cluster mid-chain: stop, returning the truncated plan.
                Err(_) => break,
            };
            let mut run_clusters: u32 = 1;
            let mut last = cluster;
            while let Some(next) = self.next_cluster(last) {
                if next == last + 1 {
                    run_clusters += 1;
                    last = next;
                } else {
                    break;
                }
            }
            runs.push((run_start_lba, run_clusters * spc));
            match self.next_cluster(last) {
                Some(next) => cluster = next,
                None => break,
            }
        }

        ExFatReadPlan {
            runs,
            base_offset: 0,
            zero_filled,
            file_size,
            disk_id: self.device_id,
            hint_offset: 0,
            hint_cluster: 0,
        }
    }

    pub fn get_file_read_plan_range(
        &self,
        inode: u32,
        file_size: u64,
        offset: u64,
        len: usize,
        hint: Option<(u64, u32)>,
    ) -> ExFatReadPlan {
        let (start_cluster, contiguous) = decode_inode(inode);
        let zero_filled = self.is_unwritten(start_cluster);
        let spc = self.sectors_per_cluster();
        let cs = self.cluster_size() as u64;
        let mut runs = runs::Runs::default();

        if zero_filled || file_size == 0 || start_cluster < 2 || len == 0 || offset >= file_size {
            return ExFatReadPlan {
                runs,
                base_offset: 0,
                zero_filled,
                file_size,
                disk_id: self.device_id,
                hint_offset: 0,
                hint_cluster: 0,
            };
        }

        let wanted = (file_size - offset).min(len as u64);
        let first_idx = offset / cs;
        let base_offset = first_idx.saturating_mul(cs);
        let bytes_from_base = offset - base_offset + wanted;
        // A corrupt stream length must not wrap a cluster number or let an
        // aligned overwrite run off the end of the volume.
        let needed = bytes_from_base.div_ceil(cs);
        let available = if contiguous {
            self.cluster_count.saturating_sub(start_cluster - 2)
        } else {
            self.cluster_count
        };
        if first_idx + needed > u64::from(available) {
            return ExFatReadPlan {
                runs,
                base_offset,
                zero_filled,
                file_size,
                disk_id: self.device_id,
                hint_offset: 0,
                hint_cluster: 0,
            };
        }
        let needed_clusters = needed as u32;

        if contiguous {
            // Cluster index after u64 division — exFAT cluster numbers are u32 on disk.
            let first_cluster = start_cluster + first_idx as u32;
            let lba = match self.cluster_to_lba(first_cluster) {
                Ok(l) => l,
                Err(_) => {
                    return ExFatReadPlan {
                        runs: runs::Runs::default(),
                        base_offset,
                        zero_filled,
                        file_size,
                        disk_id: self.device_id,
                        hint_offset: 0,
                        hint_cluster: 0,
                    };
                }
            };
            runs.push((lba, needed_clusters * spc));
            return ExFatReadPlan {
                runs,
                base_offset,
                zero_filled,
                file_size,
                disk_id: self.device_id,
                hint_offset: base_offset + needed_clusters.saturating_sub(1) as u64 * cs,
                hint_cluster: first_cluster + needed_clusters.saturating_sub(1),
            };
        }

        let mut cluster = start_cluster;
        let mut cluster_idx = 0u64;
        if let Some((hint_offset, hint_cluster)) = hint {
            let hint_idx = hint_offset / cs;
            if hint_cluster >= 2 && hint_offset % cs == 0 && hint_idx <= first_idx {
                cluster = hint_cluster;
                cluster_idx = hint_idx;
            }
        }

        while cluster_idx < first_idx {
            match self.next_cluster(cluster) {
                Some(next) => {
                    cluster = next;
                    cluster_idx += 1;
                }
                None => {
                    return ExFatReadPlan {
                        runs,
                        base_offset,
                        zero_filled,
                        file_size,
                        disk_id: self.device_id,
                        hint_offset: 0,
                        hint_cluster: 0,
                    };
                }
            }
        }

        let mut remaining = needed_clusters;
        let mut last_cluster = cluster;
        let mut last_idx = cluster_idx;
        while remaining > 0 {
            let run_start = cluster;
            let mut run_clusters = 1u32;
            last_cluster = cluster;
            while run_clusters < remaining {
                match self.next_cluster(last_cluster) {
                    Some(next) if next == last_cluster + 1 => {
                        run_clusters += 1;
                        last_cluster = next;
                    }
                    _ => break,
                }
            }
            let run_start_lba = match self.cluster_to_lba(run_start) {
                Ok(l) => l,
                Err(_) => break,
            };
            runs.push((run_start_lba, run_clusters * spc));
            last_idx = cluster_idx + run_clusters as u64 - 1;
            remaining -= run_clusters;
            if remaining == 0 {
                break;
            }
            match self.next_cluster(last_cluster) {
                Some(next) => {
                    cluster = next;
                    cluster_idx = last_idx + 1;
                }
                None => break,
            }
        }

        ExFatReadPlan {
            runs,
            base_offset,
            zero_filled,
            file_size,
            disk_id: self.device_id,
            hint_offset: last_idx.saturating_mul(cs),
            hint_cluster: last_cluster,
        }
    }

    /// The bounded overwrite plan already lists exactly the affected
    /// clusters. Invalidate those runs directly, even after a partial I/O
    /// failure, without walking a multi-GiB file's FAT chain a second time.
    pub(super) fn invalidate_overwrite(&self, plan: &ExFatReadPlan) {
        let heap = self.partition_start_lba + self.cluster_heap_offset;
        let spc = self.sectors_per_cluster();
        let cache = unsafe { &mut *self.cluster_cache.get() };
        for &(lba, sectors) in plan.runs.iter() {
            let first = (lba - heap) / spc + 2;
            for i in 0..sectors / spc {
                cache.invalidate(first + i);
            }
        }
    }

    // =================================================================
    // Public API — file write
    // =================================================================

    /// Write data to a file at the given offset, allocating clusters as needed.
    /// Returns `(new_inode, new_size)`. The returned inode does NOT have the
    /// contiguous bit set (writes may fragment the file).
    pub fn write_file(
        &mut self,
        inode: u32,
        offset: u64,
        data: &[u8],
        old_size: u64,
    ) -> Result<(u32, u64), FsError> {
        let (new_inode, new_size, _, _) =
            self.write_file_with_hint(inode, offset, data, old_size, None)?;
        Ok((new_inode, new_size))
    }

    /// Write data to a file with an optional cluster-position hint.
    ///
    /// The hint is `(cluster_start_offset, cluster_number)` and is expected to
    /// identify the cluster containing `offset` or an earlier cluster in the
    /// same file. Sequential append workloads can keep this hot to avoid
    /// walking the FAT chain from the beginning on every 4 KiB write.
    ///
    /// Returns `(new_inode, new_size, last_cluster_start_offset, last_cluster)`.
    pub fn write_file_with_hint(
        &mut self,
        inode: u32,
        offset: u64,
        data: &[u8],
        old_size: u64,
        hint: Option<(u64, u32)>,
    ) -> Result<(u32, u64, u64, u32), FsError> {
        let (start_cluster, was_contiguous) = decode_inode(inode);
        if self.is_unwritten(start_cluster) {
            return Err(FsError::PermissionDenied);
        }
        if data.is_empty() {
            let hint_cluster = if start_cluster >= 2 { start_cluster } else { 0 };
            return Ok((start_cluster, old_size, 0, hint_cluster));
        }

        if was_contiguous {
            self.materialize_contiguous_chain(start_cluster, old_size)?;
        }

        let cs = self.cluster_size();
        let projected_size = old_size.saturating_add(data.len() as u64);
        let append_prealloc = offset == old_size
            && (data.len() >= APPEND_PREALLOC_MIN_BYTES
                || (data.len() >= APPEND_PREALLOC_SMALL_WRITE_MIN_BYTES
                    && projected_size >= APPEND_PREALLOC_MIN_BYTES as u64));
        let first = if start_cluster < 2 {
            if append_prealloc {
                self.alloc_clusters(self.append_alloc_count(data.len(), cs))?
            } else {
                self.alloc_cluster()?
            }
        } else {
            start_cluster
        };

        if offset > old_size {
            self.zero_file_gap(first, old_size, offset)?;
        }

        let mut cluster = first;
        let mut cluster_offset = 0u64;

        if let Some((hint_offset, hint_cluster)) = hint {
            if hint_cluster >= 2 && hint_offset <= offset {
                cluster = hint_cluster;
                cluster_offset = hint_offset;
            }
        }

        // Skip to the cluster containing `offset`
        while cluster_offset + cs as u64 <= offset {
            cluster_offset += cs as u64;
            match self.next_cluster(cluster) {
                Some(next) => cluster = next,
                None => {
                    let new = if append_prealloc {
                        self.alloc_clusters(self.append_alloc_count(data.len(), cs))?
                    } else {
                        self.alloc_cluster()?
                    };
                    self.write_fat_entry(cluster, new)?;
                    cluster = new;
                }
            }
        }

        let mut written = 0usize;
        let mut cur = cluster;
        let spc = self.sectors_per_cluster();
        let mut last_cluster = cur;
        let mut last_cluster_offset = cluster_offset;

        loop {
            let start_in = if cluster_offset < offset {
                (offset - cluster_offset) as usize
            } else {
                0
            };
            let space = cs as usize - start_in;
            let to_write = space.min(data.len() - written);

            // Check if we can do a multi-cluster sequential write
            if start_in == 0 && to_write == cs as usize && data.len() - written >= cs as usize {
                // Count how many consecutive full clusters we can write
                let mut run_clusters = 1u32;
                let mut probe = cur;
                let remaining_full = (data.len() - written) / cs as usize;
                while run_clusters < remaining_full as u32 {
                    match self.next_cluster(probe) {
                        Some(next) if next == probe + 1 => {
                            run_clusters += 1;
                            probe = next;
                        }
                        _ => break,
                    }
                }

                if run_clusters > 1 {
                    // Multi-cluster DMA write — single I/O for all consecutive clusters
                    let lba = self.cluster_to_lba(cur)?;
                    let total_sectors = run_clusters * spc;
                    let total_bytes = run_clusters as usize * cs as usize;
                    self.write_sectors(lba, total_sectors, &data[written..written + total_bytes])?;
                    // Invalidate cache for all written clusters
                    let cache = unsafe { &mut *self.cluster_cache.get() };
                    for k in 0..run_clusters {
                        cache.invalidate(cur + k);
                    }
                    written += total_bytes;
                    cluster_offset += run_clusters as u64 * cs as u64;
                    cur = probe;
                    last_cluster = probe;
                    last_cluster_offset = cluster_offset.saturating_sub(cs as u64);
                } else {
                    // Single full cluster write
                    self.write_cluster(cur, &data[written..written + cs as usize])?;
                    written += cs as usize;
                    cluster_offset += cs as u64;
                    last_cluster = cur;
                    last_cluster_offset = cluster_offset.saturating_sub(cs as u64);
                }
            } else {
                if start_in == 0 && to_write == cs as usize {
                    self.write_cluster(cur, &data[written..written + to_write])?;
                } else {
                    // Partial cluster — read-modify-write
                    let mut cbuf = vec![0u8; cs as usize];
                    self.read_cluster(cur, &mut cbuf)?;
                    cbuf[start_in..start_in + to_write]
                        .copy_from_slice(&data[written..written + to_write]);
                    self.write_cluster(cur, &cbuf)?;
                }
                written += to_write;
                cluster_offset += cs as u64;
                last_cluster = cur;
                last_cluster_offset = cluster_offset.saturating_sub(cs as u64);
            }

            if written >= data.len() {
                break;
            }

            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => {
                    // Pre-allocate remaining clusters in bulk
                    let remaining_bytes = data.len() - written;
                    let needed = if append_prealloc {
                        self.append_alloc_count(remaining_bytes, cs)
                    } else {
                        ((remaining_bytes as u32) + cs - 1) / cs
                    };
                    if needed > 1 {
                        let bulk_first = self.alloc_clusters(needed)?;
                        self.write_fat_entry(cur, bulk_first)?;
                        cur = bulk_first;
                    } else {
                        let new = self.alloc_cluster()?;
                        self.write_fat_entry(cur, new)?;
                        cur = new;
                    }
                }
            }
        }

        // Mark metadata as dirty — deferred flush on fsync/close/sync
        self.metadata_dirty = true;

        let new_size = (offset + data.len() as u64).max(old_size);
        Ok((first, new_size, last_cluster_offset, last_cluster))
    }

    // =================================================================
    // Public API — directory entry creation / deletion
    // =================================================================

    /// Build a complete entry set (File + Stream + FileName entries) as raw bytes.
    fn build_entry_set(
        name: &str,
        attributes: u16,
        first_cluster: u32,
        data_length: u64,
        contiguous: bool,
        uid: u16,
        gid: u16,
        mode: u16,
    ) -> Vec<u8> {
        match Self::validate_name_utf16_len(name) {
            Ok(utf16) => Self::build_entry_set_from_utf16(
                &utf16,
                attributes,
                first_cluster,
                data_length,
                contiguous,
                uid,
                gid,
                mode,
            ),
            Err(_) => Vec::new(),
        }
    }

    /// Find `count` consecutive free 32-byte entry slots in a directory buffer.
    fn find_free_entries(buf: &[u8], count: usize) -> Option<usize> {
        let max = buf.len() / 32;
        let mut run_start = 0;
        let mut run_len = 0;

        for idx in 0..max {
            let off = idx * 32;
            let etype = buf[off];

            if etype == 0x00 {
                // End-of-directory — all remaining slots are free
                if run_len == 0 {
                    run_start = idx;
                }
                let available = max - run_start;
                return if available >= count {
                    Some(run_start * 32)
                } else {
                    None
                };
            }

            if etype & 0x80 == 0 {
                // Deleted entry (InUse bit cleared)
                if run_len == 0 {
                    run_start = idx;
                }
                run_len += 1;
                if run_len >= count {
                    return Some(run_start * 32);
                }
            } else {
                run_len = 0;
            }
        }
        None
    }

    /// Create a new file or directory entry in a parent directory.
    pub fn create_entry(
        &mut self,
        parent_cluster: u32,
        name: &str,
        is_dir: bool,
        first_cluster: u32,
        data_length: u64,
        contiguous: bool,
    ) -> Result<(), FsError> {
        self.create_entry_with_mode(
            parent_cluster, name, is_dir, first_cluster, data_length, contiguous, None,
        )
    }

    fn create_entry_with_mode(
        &mut self, parent_cluster: u32, name: &str, is_dir: bool, first_cluster: u32,
        data_length: u64, contiguous: bool, mode: Option<u16>,
    ) -> Result<(), FsError> {
        let attr = if is_dir { ATTR_DIRECTORY } else { ATTR_ARCHIVE };
        let mode = mode.unwrap_or(crate::fs::permissions::DEFAULT_MODE);
        let uid = crate::task::scheduler::current_thread_uid();
        let gid = crate::task::scheduler::current_thread_gid();
        let entry_set = Self::build_entry_set(
            name,
            attr,
            first_cluster,
            data_length,
            contiguous,
            uid,
            gid,
            mode,
        );
        if entry_set.is_empty() {
            return Err(FsError::InvalidPath);
        }
        let entry = FoundEntry {
            unwritten: false,
            first_cluster,
            data_length,
            attributes: attr,
            contiguous,
            file_entry_offset: 0,
            secondary_count: entry_set[1],
            uid,
            gid,
            mode,
            times: timestamps::read(&entry_set),
        };
        self.insert_entry_set(parent_cluster, name, &entry_set, entry)
    }

    // exFAT has no ".." entry. Use the parent learned during traversal,
    // rechecking the stream by cluster rather than trusting a cached offset.
    fn directory_stream(&self, dir: u32) -> Result<(u32, u32, Vec<u8>, usize), FsError> {
        let parent = *self.dir_parents.borrow().get(&dir).ok_or(FsError::NotFound)?;
        let mut buf = vec![0u8; self.cluster_size() as usize];
        for cluster in self.dir_cluster_chain(parent)? {
            self.read_cluster(cluster, &mut buf)?;
            for off in (0..buf.len().saturating_sub(63)).step_by(32) {
                let set = &buf[off..];
                if set[0] != ENTRY_FILE || set[4] & ATTR_DIRECTORY as u8 == 0
                    || set[32] != ENTRY_STREAM || set[52..56] != dir.to_le_bytes()
                {
                    continue;
                }
                let count = 1 + set[1] as usize;
                if count < 3 || count * 32 > set.len()
                    || set[2..4] != Self::entry_set_checksum(set, count).to_le_bytes()
                {
                    return Err(FsError::IoError);
                }
                // A multi-cluster contiguous stream cannot be extended by
                // following FAT links. Never truncate its existing extent.
                if set[33] & FLAG_CONTIGUOUS != 0
                    && u64::from_le_bytes(set[56..64].try_into().unwrap()) > buf.len() as u64
                {
                    return Err(FsError::IoError);
                }
                return Ok((parent, cluster, buf, off));
            }
        }
        Err(FsError::NotFound)
    }

    fn extend_directory(&mut self, dir: u32, tail: u32, entry: &[u8]) -> Result<u32, FsError> {
        let cs = self.cluster_size() as usize;
        let chain = self.dir_cluster_chain(dir)?;
        if entry.len() > cs || chain.last() != Some(&tail) {
            return Err(FsError::IoError);
        }
        let stream = if dir == self.root_cluster { None } else { Some(self.directory_stream(dir)?) };
        let mut buf = vec![0u8; cs];
        self.read_cluster(tail, &mut buf)?;
        // An end marker terminates the entire directory, even across FAT links.
        // Leave unused slots reusable as inactive entries.
        let mut padded = false;
        for slot in buf.chunks_exact_mut(32) {
            if slot[0] == 0 {
                slot[0] = 1;
                padded = true;
            }
        }
        if padded {
            self.write_cluster(tail, &buf)?;
        }
        buf.fill(0);
        buf[..entry.len()].copy_from_slice(entry);
        let new = self.alloc_cluster()?;
        let result = (|| {
            self.write_cluster(new, &buf)?;
            if stream.as_ref().is_some_and(|(parent, ..)| *parent == self.link_store) {
                self.link_barrier()?;
            }
            self.write_fat_entry(tail, new)?;
            if let Some((parent, cluster, mut data, off)) = stream {
                let set = &mut data[off..];
                let size = ((chain.len() as u64 + 1) * cs as u64).to_le_bytes();
                set[33] = (set[33] & !FLAG_CONTIGUOUS) | 1;
                set[40..48].copy_from_slice(&size);
                set[56..64].copy_from_slice(&size);
                let checksum = Self::entry_set_checksum(set, 1 + set[1] as usize);
                set[2..4].copy_from_slice(&checksum.to_le_bytes());
                self.write_cluster(cluster, &data)?;
                self.dir_cache_clear_dir(parent);
            }
            Ok(())
        })();
        if let Err(err) = result {
            self.write_fat_entry(tail, EXFAT_EOC)?;
            self.free_chain(new, false, cs as u64)?;
            return Err(err);
        }
        self.metadata_dirty = true;
        self.set_dir_insert_hint(dir, new);
        Ok(new)
    }

    fn insert_entry_set(
        &mut self,
        parent_cluster: u32,
        name: &str,
        entry_set: &[u8],
        entry: FoundEntry,
    ) -> Result<(), FsError> {
        let num = entry_set.len() / 32;
        let cs = self.cluster_size() as usize;
        self.ensure_dir_indexed(parent_cluster)?;
        let indexed = self.dir_cache_is_indexed(parent_cluster);
        if indexed {
            if self.dir_cache_lookup(parent_cluster, name).is_some() {
                return Err(FsError::AlreadyExists);
            }
        } else {
            let target_name = Self::encode_name_utf16(name);
            let mut cur = parent_cluster;
            loop {
                let mut cbuf = vec![0u8; cs];
                self.read_cluster(cur, &mut cbuf)?;

                if self.find_entry_in_buf_utf16(&cbuf, &target_name).is_some() {
                    return Err(FsError::AlreadyExists);
                }

                if let Some(off) = Self::find_free_entries(&cbuf, num) {
                    cbuf[off..off + entry_set.len()].copy_from_slice(entry_set);
                    self.write_cluster(cur, &cbuf)?;
                    self.metadata_dirty = true;
                    self.set_dir_insert_hint(parent_cluster, cur);
                    self.dir_cache_insert(
                        parent_cluster,
                        name,
                        FoundEntry { file_entry_offset: off, ..entry },
                    );
                    return Ok(());
                }

                match self.next_cluster(cur) {
                    Some(next) => cur = next,
                    None => {
                        self.extend_directory(parent_cluster, cur, entry_set)?;
                        self.dir_cache_insert(parent_cluster, name, entry);
                        return Ok(());
                    }
                }
            }
        }

        let chain = self.dir_cluster_chain(parent_cluster)?;
        let hint = self
            .dir_insert_hint(parent_cluster)
            .unwrap_or(parent_cluster);
        let start_idx = chain
            .iter()
            .position(|&cluster| cluster == hint)
            .unwrap_or(0);

        for step in 0..chain.len() {
            let cur = chain[(start_idx + step) % chain.len()];
            let mut cbuf = vec![0u8; cs];
            self.read_cluster(cur, &mut cbuf)?;

            if let Some(off) = Self::find_free_entries(&cbuf, num) {
                cbuf[off..off + entry_set.len()].copy_from_slice(entry_set);
                self.write_cluster(cur, &cbuf)?;
                self.metadata_dirty = true;
                self.set_dir_insert_hint(parent_cluster, cur);
                self.dir_cache_insert(
                    parent_cluster,
                    name,
                    FoundEntry { file_entry_offset: off, ..entry },
                );
                return Ok(());
            }
        }

        let tail = *chain.last().ok_or(FsError::IoError)?;
        self.extend_directory(parent_cluster, tail, entry_set)?;
        self.dir_cache_insert(parent_cluster, name, entry);
        Ok(())
    }

    /// Create a new empty file.
    pub fn create_file(&mut self, parent_cluster: u32, name: &str) -> Result<(), FsError> {
        self.create_entry(parent_cluster, name, false, 0, 0, false)
    }

    pub(crate) fn create_file_with_mode(
        &mut self, parent_cluster: u32, name: &str, mode: Option<u16>,
    ) -> Result<(), FsError> {
        self.create_entry_with_mode(parent_cluster, name, false, 0, 0, false, mode)
    }

    /// Create a new subdirectory. Returns the new cluster.
    pub fn create_dir(&mut self, parent_cluster: u32, name: &str) -> Result<u32, FsError> {
        self.create_dir_with_mode(parent_cluster, name, None)
    }

    pub(crate) fn create_dir_with_mode(
        &mut self, parent_cluster: u32, name: &str, mode: Option<u16>,
    ) -> Result<u32, FsError> {
        let cluster = self.alloc_cluster()?;
        let cs = self.cluster_size() as usize;
        let zeros = vec![0u8; cs];
        // Even an empty directory owns one full cluster. A zero DataLength
        // coupled with an allocated first cluster is invalid on exFAT.
        if let Err(err) = self.write_cluster(cluster, &zeros).and_then(|_| {
            self.create_entry_with_mode(parent_cluster, name, true, cluster, cs as u64, false, mode)
        }) {
            let _ = self.free_chain(cluster, false, cs as u64);
            return Err(err);
        }
        Ok(cluster)
    }

    /// The folder for a new name, if the caller may change it. An existing
    /// name is reported first: `mkdir -p` relies on that.
    pub(crate) fn folder_for_new(&self, dir: &ResolvedEntry, name: &str) -> Result<u32, FsError> {
        if dir.file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let (cluster, _) = decode_inode(dir.inode);
        if !dir.accepts_change(PERM_CREATE) {
            return Err(match self.lookup_in_dir(cluster, name) {
                Ok(_) | Err(FsError::HardLink(_)) => FsError::AlreadyExists,
                Err(FsError::NotFound) => FsError::PermissionDenied,
                Err(e) => e,
            });
        }
        Ok(cluster)
    }

    /// Resolve the directory and enforce its rights and restricted deletion
    /// under the same volume lock as the mutation, including a replacement
    /// target.
    fn checked_parent(&self, parent: &str, name: &str, new: bool) -> Result<u32, FsError> {
        let dir = self.lookup_with_metadata(parent).map_err(FsError::as_parent)?;
        if dir.file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let (cluster, _) = decode_inode(dir.inode);
        if !dir.accepts_change(if new { PERM_CREATE } else { needed_to_delete(dir.mode) }) {
            return Err(match self.lookup_in_dir(cluster, name) {
                Err(FsError::NotFound) if !new => FsError::NotFound,
                Ok(_) | Err(FsError::NotFound | FsError::HardLink(_)) => FsError::PermissionDenied,
                Err(e) => e,
            });
        }
        if crate::fs::permissions::posix::sticky(dir.mode) {
            let uid = crate::task::scheduler::current_thread_uid();
            if uid != dir.uid && !crate::fs::permissions::may_override(
                uid, crate::task::linux_identity::CAP_FOWNER,
            ) {
                match self.lookup_in_dir(cluster, name) {
                    Ok((_, _, _, _, owner, ..)) if uid != owner => {
                        return Err(FsError::PermissionDenied);
                    }
                    Err(FsError::HardLink(id)) if self.object(id).is_ok_and(|f| uid != f.uid) => {
                        return Err(FsError::PermissionDenied);
                    }
                    Ok(_) | Err(FsError::NotFound | FsError::HardLink(_)) => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(cluster)
    }

    /// Rename (move) a file: remove old entry (keeping clusters), create new entry.
    pub fn rename_entry(
        &mut self,
        old_parent: u32,
        old_name: &str,
        new_parent: u32,
        new_name: &str,
    ) -> Result<(), FsError> {
        if old_parent == new_parent && old_name == new_name {
            return Ok(());
        }

        // Find old entry to get metadata
        let raw = self.read_dir_raw(old_parent)?;
        let found = self
            .find_entry_in_buf(&raw, old_name)
            .ok_or(FsError::NotFound)?;
        if found.unwritten || self.pinned_swap.contains(&found.first_cluster) {
            return Err(FsError::PermissionDenied);
        }
        let cluster = found.first_cluster;
        let size = found.data_length;
        let new_name_utf16 = Self::validate_name_utf16_len(new_name)?;
        let contiguous = found.contiguous;
        let src = found.file_entry_offset;

        match self.lookup_in_dir(new_parent, new_name) {
            // Two names of one file: POSIX requires that nothing happens.
            Err(FsError::HardLink(id)) if found.link() == Some(id)
                && !(old_parent == new_parent && old_name.eq_ignore_ascii_case(new_name)) => return Ok(()),
            Ok(_) | Err(FsError::HardLink(_))
                if !(found.link().is_some() && old_parent == new_parent && old_name.eq_ignore_ascii_case(new_name)) =>
            {
                self.delete_file(new_parent, new_name)?;
            }
            _ => {}
        }

        if let Some(id) = found.link() {
            let same_name = old_parent == new_parent && old_name.eq_ignore_ascii_case(new_name);
            if !same_name {
                return self.rename_link(id, old_parent, old_name, new_parent, new_name);
            }
            self.begin_link_change()?;
        }
        // Delete old directory entries WITHOUT freeing cluster chain
        let cs = self.cluster_size() as usize;
        let mut cur = old_parent;
        loop {
            let mut cbuf = vec![0u8; cs];
            self.read_cluster(cur, &mut cbuf)?;
            if let Some(f) = self.find_entry_in_buf(&cbuf, old_name) {
                let total = 1 + f.secondary_count as usize;
                let off = f.file_entry_offset;
                for e in 0..total {
                    let eoff = off + e * 32;
                    if eoff < cbuf.len() {
                        cbuf[eoff] &= 0x7F; // clear InUse bit
                    }
                }
                self.write_cluster(cur, &cbuf)?;
                self.dir_cache_remove(old_parent, old_name);
                self.set_dir_insert_hint(old_parent, cur);
                break;
            }
            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => return Err(FsError::NotFound),
            }
        }
        // A NoFatChain (contiguous) source carries no FAT links. Propagating
        // the contiguous flag is only safe if the clusters are still physically
        // contiguous; rather than trust that, materialize a real FAT chain and
        // store the renamed entry as a normal FAT-backed file. This prevents a
        // reader from either following a non-existent chain (truncated reads,
        // "file too short") or walking start..start+n that is no longer
        // contiguous (garbage / "Invalid archive member header").
        let store_contiguous = if contiguous && cluster >= 2 && size > 0 {
            self.materialize_contiguous_chain(cluster, size)?;
            false
        } else {
            contiguous
        };

        // Preserve attributes (including symlinks), ownership and all timestamp
        // bytes in the original write, without a second directory scan or I/O.
        let mut set = Self::build_entry_set_from_utf16(
            &new_name_utf16, found.attributes, cluster, size, store_contiguous,
            found.uid, found.gid, found.mode,
        );
        set[6..25].copy_from_slice(&raw[src + 6..src + 25]);
        if found.link().is_some() {
            Self::copy_link(&raw[src..], &mut set);
        }
        let checksum = Self::entry_set_checksum(&set, set.len() / 32);
        set[2..4].copy_from_slice(&checksum.to_le_bytes());
        let entry = FoundEntry {
            contiguous: store_contiguous,
            file_entry_offset: 0,
            secondary_count: set[1],
            ..found
        };
        self.insert_entry_set(new_parent, new_name, &set, entry)
    }

    /// Delete a file or directory and free its cluster chain.
    pub fn delete_file(&mut self, parent_cluster: u32, name: &str) -> Result<(), FsError> {
        let cs = self.cluster_size() as usize;
        let mut cur = parent_cluster;

        loop {
            let mut cbuf = vec![0u8; cs];
            self.read_cluster(cur, &mut cbuf)?;

            if let Some(found) = self.find_entry_in_buf(&cbuf, name) {
                if self.pinned_swap.contains(&found.first_cluster) {
                    return Err(FsError::PermissionDenied);
                }
                if found.attributes & ATTR_DIRECTORY != 0 && found.first_cluster >= 2 {
                    let child_raw = self.read_dir_raw(found.first_cluster)?;
                    if Self::dir_raw_has_active_entries(&child_raw) {
                        return Err(FsError::DirectoryNotEmpty);
                    }
                }
                if let Some(id) = found.link() {
                    self.begin_name_removal(id)?;
                }
                let total = 1 + found.secondary_count as usize;
                let off = found.file_entry_offset;
                // Mark all entries as deleted (clear InUse bit 7)
                for e in 0..total {
                    let eoff = off + e * 32;
                    if eoff < cbuf.len() {
                        cbuf[eoff] &= 0x7F;
                    }
                }
                self.write_cluster(cur, &cbuf)?;
                self.dir_cache_remove(parent_cluster, name);
                self.set_dir_insert_hint(parent_cluster, cur);
                if found.attributes & ATTR_DIRECTORY != 0 {
                    self.dir_parents.get_mut().remove(&found.first_cluster);
                    self.dir_cache_clear_dir(found.first_cluster);
                }
                if let Some(id) = found.link() {
                    self.metadata_dirty = true;
                    return self.drop_link(id);
                }
                if found.first_cluster >= 2 {
                    self.free_chain(found.first_cluster, found.contiguous, found.data_length)?;
                }
                return Ok(());
            }

            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => return Err(FsError::NotFound),
            }
        }
    }

    /// Update a file's size and first cluster in its directory entry.
    pub fn update_entry(
        &mut self,
        parent_cluster: u32,
        name: &str,
        new_size: u64,
        new_cluster: u32,
    ) -> Result<(), FsError> {
        self.validate_cluster(parent_cluster, "update_entry parent")?;
        if new_cluster >= 2 {
            self.validate_cluster(new_cluster, "update_entry first_cluster")?;
        } else if new_size != 0 {
            crate::serial_println!(
                "exFAT: refusing update_entry '{}' with empty cluster and size {}",
                name,
                new_size
            );
            return Err(FsError::IoError);
        }
        let cs = self.cluster_size() as usize;
        // A new file is usually where the last entry was added.
        let hint = match self.dir_insert_hint(parent_cluster) {
            Some(hint) if self.dir_cluster_chain(parent_cluster)?.contains(&hint) => Some(hint),
            _ => None,
        };
        let mut at_hint = hint.is_some();
        let mut cur = hint.unwrap_or(parent_cluster);

        loop {
            let mut cbuf = vec![0u8; cs];
            self.read_cluster(cur, &mut cbuf)?;

            if let Some(found) = self.find_entry_in_buf(&cbuf, name) {
                if let Some(id) = found.link() {
                    // The file was linked while a write was on its way.
                    let shard = self.shard(id)?;
                    return self.update_entry(shard, &links::object_name(id), new_size, new_cluster);
                }
                if self.pinned_swap.contains(&found.first_cluster) || (found.unwritten && new_size != 0) {
                    return Err(FsError::PermissionDenied);
                }
                let off = found.file_entry_offset;
                let s = off + 32; // Stream Extension offset
                let sz = new_size;

                // Update LastModifiedTimestamp in File Directory Entry
                let now = current_exfat_timestamp();
                cbuf[off + 12..off + 16].copy_from_slice(&now.to_le_bytes());
                cbuf[off + 16..off + 20].copy_from_slice(&now.to_le_bytes());
                // Never retain an earlier caller-supplied fraction or offset.
                cbuf[off + 21] = 0;
                cbuf[off + 23..off + 25].fill(0);

                cbuf[s + 8..s + 16].copy_from_slice(&sz.to_le_bytes()); // ValidDataLength
                cbuf[s + 20..s + 24].copy_from_slice(&new_cluster.to_le_bytes());
                cbuf[s + 24..s + 32].copy_from_slice(&sz.to_le_bytes()); // DataLength

                // Clear contiguous flag (writes may fragment)
                cbuf[s + 1] = (cbuf[s + 1] & !FLAG_CONTIGUOUS) | 0x01;

                // Recompute checksum
                let total = 1 + found.secondary_count as usize;
                let checksum = Self::entry_set_checksum(&cbuf[off..], total);
                cbuf[off + 2..off + 4].copy_from_slice(&checksum.to_le_bytes());

                self.write_cluster(cur, &cbuf)?;
                self.metadata_dirty = true;
                self.dir_cache_insert(
                    parent_cluster,
                    name,
                    FoundEntry {
                        unwritten: false,
                        first_cluster: new_cluster,
                        data_length: sz,
                        attributes: found.attributes,
                        contiguous: false,
                        file_entry_offset: found.file_entry_offset,
                        secondary_count: found.secondary_count,
                        uid: found.uid,
                        gid: found.gid,
                        mode: found.mode,
                        times: timestamps::read(&cbuf[off..]),
                    },
                );
                return Ok(());
            }

            if at_hint {
                at_hint = false;
                cur = parent_cluster;
                continue;
            }
            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => return Err(FsError::NotFound),
            }
        }
    }

    /// Resize an open file and update its directory entry.
    ///
    /// `inode`/`old_size` may describe newer in-memory write state than the
    /// directory entry currently on disk.  This matters for POSIX
    /// `ftruncate()`: callers often write a replacement file and then trim it
    /// to the final offset before the VFS has committed the exFAT stream entry.
    pub fn truncate_open_file_to(
        &mut self,
        parent_cluster: u32,
        name: &str,
        inode: u32,
        old_size: u64,
        new_size: u64,
    ) -> Result<u32, FsError> {
        let (start_cluster, was_contiguous) = decode_inode(inode);

        if self.pinned_swap.contains(&start_cluster)
            || (new_size != 0 && self.is_unwritten(start_cluster))
        {
            return Err(FsError::PermissionDenied);
        }

        // Reserve checks happen under the volume lock, before touching the
        // old FAT chain. A large failed extension must not fill the volume
        // with partially allocated, unreachable clusters.
        let cs = self.cluster_size() as u64;
        let needed = new_size.div_ceil(cs).saturating_sub(old_size.div_ceil(cs));
        if needed > self.free_clusters as u64 {
            return Err(FsError::NoSpace);
        }

        if new_size == 0 {
            if start_cluster >= 2 {
                self.free_chain(start_cluster, was_contiguous, old_size)?;
            }
            self.update_entry(parent_cluster, name, 0, 0)?;
            return Ok(0);
        }

        let mut current_inode = start_cluster;
        if current_inode >= 2 && was_contiguous {
            self.materialize_contiguous_chain(current_inode, old_size)?;
        }

        if new_size <= old_size {
            if current_inode < 2 {
                return Err(FsError::IoError);
            }
            let keep = new_size.div_ceil(self.cluster_size() as u64);
            let mut last = current_inode;
            for _ in 1..keep {
                last = self.next_cluster(last).ok_or(FsError::IoError)?;
            }
            // Publish the shorter stream before returning clusters to the allocator.
            self.update_entry(parent_cluster, name, new_size, current_inode)?;
            if let Some(tail) = self.next_cluster(last) {
                self.write_fat_entry(last, EXFAT_EOC)?;
                self.free_chain(tail, false, 0)?;
            }
            return Ok(current_inode);
        }

        let mut current_size = old_size;
        let mut hint: Option<(u64, u32)> = None;
        // Use the existing multi-cluster DMA path for bulk zero-fill (notably
        // first-boot swap). A 4 KiB loop fills the dirty metadata cache and
        // repeatedly forces writeback. Keep the final partial write exact.
        let chunk_len = (new_size - old_size).min(256 * 1024) as usize;
        let zeros = vec![0u8; chunk_len];
        while current_size < new_size {
            let remaining = (new_size - current_size) as usize;
            let write_len = remaining.min(zeros.len());
            let (new_inode, new_file_size, hint_offset, hint_cluster) = self.write_file_with_hint(
                current_inode,
                current_size,
                &zeros[..write_len],
                current_size,
                hint,
            )?;
            current_inode = new_inode;
            current_size = new_file_size;
            hint = Some((hint_offset, hint_cluster));
        }

        self.update_entry(parent_cluster, name, new_size, current_inode)?;
        Ok(current_inode)
    }

    /// Truncate/extend a file to an arbitrary length.
    pub fn truncate_file_to(
        &mut self,
        parent_cluster: u32,
        name: &str,
        new_size: u64,
    ) -> Result<(), FsError> {
        let raw = self.read_dir_raw(parent_cluster)?;
        let found = self
            .find_entry_in_buf(&raw, name)
            .ok_or(FsError::NotFound)?
            .plain()?;
        if found.attributes & ATTR_DIRECTORY != 0 {
            return Err(FsError::IsADirectory);
        }
        self.validate_found_entry_cluster(&found, name)?;
        let old_size = found.data_length;
        let inode = encode_inode(found.first_cluster, found.contiguous);
        self.truncate_open_file_to(parent_cluster, name, inode, old_size, new_size)?;
        Ok(())
    }

    /// Truncate a file to zero length.
    pub fn truncate_file(&mut self, parent_cluster: u32, name: &str) -> Result<(), FsError> {
        self.truncate_file_to(parent_cluster, name, 0)
    }

    // =================================================================
    // Public API — symlinks
    // =================================================================

    /// Create a symbolic link. The link's content is the target path stored as file data.
    pub fn create_symlink(
        &mut self,
        parent_cluster: u32,
        name: &str,
        target: &str,
    ) -> Result<(), FsError> {
        let raw = self.read_dir_raw(parent_cluster)?;
        if self.find_entry_in_buf(&raw, name).is_some() {
            return Err(FsError::AlreadyExists);
        }

        // Allocate a cluster and write the target path into it.
        let cluster = self.alloc_cluster()?;
        let cs = self.cluster_size() as usize;
        let target_bytes = target.as_bytes();
        if target_bytes.len() > cs {
            self.free_chain(cluster, true, 0)?;
            return Err(FsError::IoError);
        }
        let mut cbuf = vec![0u8; cs];
        cbuf[..target_bytes.len()].copy_from_slice(target_bytes);
        self.write_cluster(cluster, &cbuf)?;

        // Create a directory entry with ATTR_SYMLINK set.
        self.create_entry_with_attr(
            parent_cluster,
            name,
            ATTR_SYMLINK | ATTR_ARCHIVE,
            cluster,
            target_bytes.len() as u64,
        )
    }

    /// Read the target of a symbolic link. `inode` is the encoded inode of the link.
    pub fn readlink(&self, inode: u32, size: u64) -> Result<String, FsError> {
        let mut buf = vec![0u8; size as usize];
        let n = self.read_file(inode, 0, &mut buf)?;
        let s = core::str::from_utf8(&buf[..n]).map_err(|_| FsError::IoError)?;
        Ok(String::from(s))
    }

    /// Check if a given entry is a symlink by looking up its attributes.
    pub fn is_symlink(&self, parent_cluster: u32, name: &str) -> bool {
        if let Ok(raw) = self.read_dir_raw(parent_cluster) {
            if let Some(found) = self.find_entry_in_buf(&raw, name) {
                return found.attributes & ATTR_SYMLINK != 0;
            }
        }
        false
    }

    /// Create a directory entry with explicit attributes.
    fn create_entry_with_attr(
        &mut self,
        parent_cluster: u32,
        name: &str,
        attr: u16,
        first_cluster: u32,
        data_length: u64,
    ) -> Result<(), FsError> {
        let uid = crate::task::scheduler::current_thread_uid();
        let gid = crate::task::scheduler::current_thread_gid();
        let entry_set = Self::build_entry_set(
            name,
            attr,
            first_cluster,
            data_length,
            false,
            uid,
            gid,
            0xFFF,
        );
        if entry_set.is_empty() {
            return Err(FsError::InvalidPath);
        }
        let entry = FoundEntry {
            unwritten: false,
            first_cluster,
            data_length,
            attributes: attr,
            contiguous: false,
            file_entry_offset: 0,
            secondary_count: entry_set[1],
            uid,
            gid,
            mode: 0xFFF,
            times: timestamps::read(&entry_set),
        };
        self.insert_entry_set(parent_cluster, name, &entry_set, entry)
    }
}

// ===========================================================================
// ExFatFsDriver — `Filesystem`-Trait-Adapter um die bestehende `ExFatFs`.
// ===========================================================================
//
// Wraps the cluster-based, mostly-`&mut self`-flavoured `ExFatFs` API in a
// path/inode-based Trait that the VFS dispatch layer can consume
// generically (Phase 6 Step 3 of the FS-Abstraktion — siehe
// memory/phase6-fs-abstraction-plan.md).
//
// Scope of this commit (read path + read-only metadata):
//
//   * `lookup`, `read`, `readdir`        — direct or near-direct mapping
//   * `stat`, `statfs`, `sync`           — wrap existing inherent fns
//   * `read_only`                        — false (ExFat is RW)
//
// `write`, `create`, `delete`, `truncate`, `rename`, `set_mode`,
// `set_owner`, `create_symlink`, `readlink` are **stubbed** to
// `PermissionDenied` for now — their underlying `ExFatFs` methods take
// signatures (parent_cluster + name, inode + old_size, …) that don't map
// 1:1 to the trait without an inode↔directory-position cache.  The VFS
// keeps using the existing `state.exfat_fs` direct-call paths for those
// operations until the VfsState refactor (Phase 6 Step 6) shows what
// shape the trait should take.

use crate::fs::vfs::{Filesystem, FsError as VfsFsError, StatFs, StatResult};
use crate::sync::mutex::Mutex;

/// Trait-shaped wrapper around [`ExFatFs`].  Owns the underlying FS
/// behind a [`Mutex`] so the trait's `&self` methods can mutate the
/// FAT cache / bitmap / dirent buffers via interior locking — same
/// pattern as `CoreFsDriver`.
pub struct ExFatFsDriver {
    pub(crate) volume_serial: u32,
    inner: Mutex<ExFatFs>,
    /// Immutable volume size (bytes), captured at mount time.
    stats_total_bytes: u64,
    /// Immutable cluster size (bytes), captured at mount time.
    stats_cluster_size: u64,
    /// Lock-free mirror of the inner FS's free-cluster count.
    stats_free_clusters: Arc<AtomicU64>,
}

impl ExFatFsDriver {
    /// Construct a driver from an already-mounted [`ExFatFs`].
    pub fn new(fs: ExFatFs) -> Self {
        let (stats_total_bytes, stats_cluster_size, stats_free_clusters) = fs.stats_handles();
        Self {
            volume_serial: fs.volume_serial,
            inner: Mutex::new(fs),
            stats_total_bytes,
            stats_cluster_size,
            stats_free_clusters,
        }
    }

    pub(crate) fn delete_at(&self, parent: &str, name: &str) -> Result<(), FsError> {
        let mut fs = self.inner.lock();
        let cluster = fs.checked_parent(parent, name, false)?;
        fs.delete_file(cluster, name)
    }

    pub(crate) fn mkdir_at(&self, parent: &str, name: &str, mode: Option<u16>) -> Result<(), FsError> {
        let mut fs = self.inner.lock();
        let dir = fs.lookup_with_metadata(parent).map_err(FsError::as_parent)?;
        let cluster = fs.folder_for_new(&dir, name)?;
        fs.create_dir_with_mode(cluster, name, mode).map(|_| ())
    }

    pub(crate) fn cluster_bytes(&self) -> u32 {
        self.stats_cluster_size as u32
    }

    /// Lock-free (total_bytes, free_bytes) snapshot.
    ///
    /// `statfs()` must never wait on the inner FS lock: writers hold it
    /// across disk I/O for hundreds of milliseconds, and statfs used to be
    /// called with the global VFS lock held — stalling the whole VFS.
    pub fn cached_stats(&self) -> (u64, u64) {
        let free = self
            .stats_free_clusters
            .load(AtomicOrdering::Relaxed)
            .saturating_mul(self.stats_cluster_size);
        (self.stats_total_bytes, free)
    }

    /// Map a resident span using only arithmetic or one in-memory FAT link.
    /// No chain walk, allocation or blocking driver lock under VFS. The
    /// caller clamps to EOF and keeps file metadata stable until the copy.
    #[cfg(target_arch = "x86_64")]
    #[inline]
    pub(super) fn try_resident_read(
        &self, inode: u32, pos: u64, len: usize, hint: (u64, u32),
        copy: impl FnOnce(&[u8]) -> bool,
    ) -> Option<(u64, u32)> {
        let fs = self.inner.try_lock()?;
        let (start, contiguous) = decode_inode(inode);
        if !fs.is_valid_cluster(start) || fs.is_unwritten(start) {
            return None;
        }
        let cs = u64::from(fs.cluster_size());
        let within = pos & (cs - 1);
        let base = pos - within;
        let cluster = if contiguous {
            let capacity = u64::from(fs.cluster_count - (start - 2)) * cs;
            if pos >= capacity || len as u64 > capacity - pos {
                return None;
            }
            start + (base / cs) as u32
        } else {
            if len as u64 > cs - within {
                return None;
            }
            if base == 0 {
                start
            } else if base == cs {
                fs.next_cluster(start)?
            } else if fs.is_valid_cluster(hint.1) && hint.0 == base {
                hint.1
            } else if fs.is_valid_cluster(hint.1) && hint.0 == base - cs {
                fs.next_cluster(hint.1)?
            } else {
                return None;
            }
        };
        let lba = fs.cluster_to_lba(cluster).ok()?.checked_add((within / 512) as u32)?;
        let disk = fs.device_id as u8;
        drop(fs);
        crate::drivers::storage::try_resident_bytes(disk, lba, (within % 512) as usize, len, copy)
            .then_some((base, cluster))
    }

    /// Nonblocking plan for use under the VFS metadata lock. NoFatChain
    /// streams are arithmetic. For a FAT chain only the first cluster or
    /// the exact cluster named by a valid seek hint can skip FAT access.
    pub(super) fn try_inline_read_plan(
        &self, inode: u32, size: u64, pos: u64, len: usize, hint: Option<(u64, u32)>,
    ) -> Option<ExFatReadPlan> {
        let fs = self.inner.try_lock()?;
        if !decode_inode(inode).1 {
            let cluster = fs.cluster_size() as u64;
            let base = pos - pos % cluster;
            if len as u64 > cluster - (pos - base)
                || (base != 0 && !matches!(hint, Some((at, id)) if at == base && id >= 2))
            {
                return None;
            }
        }
        Some(fs.get_file_read_plan_range(inode, size, pos, len, hint))
    }

    /// Borrow the inner FS directly — escape hatch for the few VFS
    /// call sites that still use exFAT-specific APIs (cluster-based
    /// directory traversal, parent_cluster tracking in OpenFile, …)
    /// and haven't been migrated to the trait yet.
    pub fn lock_inner(&self) -> crate::sync::mutex::MutexGuard<'_, ExFatFs> {
        self.inner.lock()
    }

    pub(super) fn try_lock_inner(&self) -> Option<crate::sync::mutex::MutexGuard<'_, ExFatFs>> {
        self.inner.try_lock()
    }
}

impl Filesystem for ExFatFsDriver {
    // -----------------------------------------------------------------
    // Required: read path
    // -----------------------------------------------------------------

    fn read(&self, inode: u32, offset: u64, buf: &mut [u8]) -> Result<usize, VfsFsError> {
        self.inner.lock().read_file(inode, offset, buf)
    }

    fn lookup(&self, path: &str) -> Result<(u32, FileType, u64), VfsFsError> {
        self.inner.lock().lookup(path)
    }

    fn readdir(&self, inode: u32) -> Result<Vec<DirEntry>, VfsFsError> {
        // VFS inode → exFAT cluster.  Files have inode == encoded cluster +
        // contiguous flag; for directories the cluster is the directory's
        // own first cluster.
        let (cluster, _contiguous) = decode_inode(inode);
        self.inner.lock().read_dir(cluster)
    }

    // -----------------------------------------------------------------
    // Write path
    //
    // `write(inode, offset, buf)` still needs (parent_cluster, old_size)
    // context that only the VFS OpenFile carries — leave it NotSupported
    // until OpenFile is refactored.  The namespace ops below (create /
    // delete / rename) translate cleanly because `parent_inode` already
    // encodes the directory's first cluster.
    // -----------------------------------------------------------------

    fn write(&self, _inode: u32, _offset: u64, _buf: &[u8]) -> Result<usize, VfsFsError> {
        Err(VfsFsError::NotSupported)
    }

    fn create(
        &self,
        parent_inode: u32,
        name: &str,
        file_type: FileType,
    ) -> Result<u32, VfsFsError> {
        self.create_with_mode(parent_inode, name, file_type, None)
    }

    fn create_with_mode(
        &self, parent_inode: u32, name: &str, file_type: FileType, mode: Option<u16>,
    ) -> Result<u32, VfsFsError> {
        let (parent_cluster, _) = decode_inode(parent_inode);
        let mut fs = self.inner.lock();
        match file_type {
            FileType::Directory => fs.create_dir_with_mode(parent_cluster, name, mode),
            _ => {
                fs.create_file_with_mode(parent_cluster, name, mode)?;
                // create_file returns (), re-lookup the new child's inode.
                let (child_inode, ..) = fs.lookup_in_dir(parent_cluster, name)?;
                Ok(child_inode)
            }
        }
    }

    fn delete(&self, parent_inode: u32, name: &str) -> Result<(), VfsFsError> {
        let (parent_cluster, _) = decode_inode(parent_inode);
        self.inner.lock().delete_file(parent_cluster, name)
    }

    fn rename(&self, old_path: &str, new_path: &str) -> Result<(), VfsFsError> {
        // exFAT's rename_entry takes (parent_cluster, name) × 2.  We
        // resolve both sides under a single lock to keep the op atomic.
        fn split<'a>(p: &'a str) -> Result<(&'a str, &'a str), VfsFsError> {
            let trimmed = p.trim_end_matches('/');
            let (parent, name) = match trimmed.rfind('/') {
                Some(0) => ("/", &trimmed[1..]),
                Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
                None => ("/", trimmed),
            };
            if name.is_empty() {
                return Err(VfsFsError::InvalidPath);
            }
            Ok((parent, name))
        }
        let (old_parent, old_name) = split(old_path)?;
        let (new_parent, new_name) = split(new_path)?;
        let mut fs = self.inner.lock();
        let op_cluster = fs.checked_parent(old_parent, old_name, false)?;
        let np_cluster = fs.checked_parent(new_parent, new_name, true)?;
        fs.rename_entry(op_cluster, old_name, np_cluster, new_name)
    }

    fn set_mode(&self, _inode: u32, _mode: u16) -> Result<(), VfsFsError> {
        // exFAT stores permission bits on the directory entry, which is
        // keyed by (parent_cluster, name) — not recoverable from the
        // encoded inode alone.  Prefer `set_mode_by_path`.
        Err(VfsFsError::NotSupported)
    }

    fn set_owner(&self, _inode: u32, _uid: u16, _gid: u16) -> Result<(), VfsFsError> {
        Err(VfsFsError::NotSupported)
    }

    fn create_symlink(&self, link_path: &str, target: &str) -> Result<(), VfsFsError> {
        fn split<'a>(p: &'a str) -> Result<(&'a str, &'a str), VfsFsError> {
            let trimmed = p.trim_end_matches('/');
            let (parent, name) = match trimmed.rfind('/') {
                Some(0) => ("/", &trimmed[1..]),
                Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
                None => ("/", trimmed),
            };
            if name.is_empty() {
                return Err(VfsFsError::InvalidPath);
            }
            Ok((parent, name))
        }
        let (parent_path, link_name) = split(link_path)?;
        let mut fs = self.inner.lock();
        let (pr_inode, pr_type, _) = fs.lookup(parent_path)?;
        if pr_type != FileType::Directory {
            return Err(VfsFsError::NotADirectory);
        }
        let (pc, _) = decode_inode(pr_inode);
        fs.create_symlink(pc, link_name, target)
    }

    fn readlink(&self, inode: u32) -> Result<String, VfsFsError> {
        // ExFatFs stores the target bytes in the file's cluster chain and
        // needs the size to know how many bytes to read.  Use the
        // cluster→size map we can derive from the dir walk at the top
        // level where `stat` already gave us both.  Here we have inode
        // only — re-read the first cluster and use the dirent size
        // recorded during open/lstat.  To keep this simple, look up the
        // inode's size by scanning common roots isn't feasible; instead
        // return NotSupported and let callers use the path-based
        // `resolve_exfat_path` variant surfaced via the legacy VFS path
        // (the root-dispatch site has `readlink_by_path` context).
        Err(VfsFsError::NotSupported)
    }

    fn truncate_by_path(&self, path: &str) -> Result<(), VfsFsError> {
        fn split<'a>(p: &'a str) -> Result<(&'a str, &'a str), VfsFsError> {
            let trimmed = p.trim_end_matches('/');
            let (parent, name) = match trimmed.rfind('/') {
                Some(0) => ("/", &trimmed[1..]),
                Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
                None => ("/", trimmed),
            };
            if name.is_empty() {
                return Err(VfsFsError::InvalidPath);
            }
            Ok((parent, name))
        }
        let (parent_path, filename) = split(path)?;
        let mut fs = self.inner.lock();
        let (pr_inode, _, _) = fs.lookup(parent_path)?;
        let (pc, _) = decode_inode(pr_inode);
        fs.truncate_file(pc, filename)
    }

    fn set_mode_by_path(&self, path: &str, mode: u16) -> Result<(), VfsFsError> {
        self.inner.lock().set_mode(path, mode)
    }

    fn set_owner_by_path(&self, path: &str, uid: u16, gid: u16) -> Result<(), VfsFsError> {
        self.inner.lock().set_owner(path, uid, gid)
    }

    // -----------------------------------------------------------------
    // Metadata overrides (defaults would lose uid/gid/mode/mtime info)
    // -----------------------------------------------------------------

    fn stat(&self, path: &str) -> Result<StatResult, VfsFsError> {
        let fs = self.inner.lock();
        // Resolve the path to recover (inode, file_type, size,
        // is_symlink, uid/gid/mode/mtime).  resolve_exfat_path lives
        // in fs::vfs::path and walks symlinks at intermediate
        // components; here we want lstat-style behaviour (don't follow
        // a final symlink) so the caller can also use this for
        // readlink discovery.
        let entry =
            crate::fs::vfs::path::resolve_exfat_path(&fs, path, /* follow_last = */ false)?;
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

    fn statfs(&self) -> Result<StatFs, VfsFsError> {
        let (total, free) = self.inner.lock().fs_stats();
        Ok(StatFs {
            total_bytes: total,
            used_bytes: total.saturating_sub(free),
            free_bytes: free,
        })
    }

    // -----------------------------------------------------------------
    // Lifecycle
    // -----------------------------------------------------------------

    fn sync(&self) -> Result<(), VfsFsError> {
        self.inner.lock().flush_metadata()
    }

    fn read_only(&self) -> bool {
        // ExFat is mounted read-write by default in anyOS; volumes
        // mounted ro would set this via a future flag on ExFatFs.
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
    ) -> Result<(), VfsFsError> {
        // exFAT close-time dirent commit: write back the updated
        // (size, first_cluster) pair so subsequent mounts see the
        // post-write state.  Mirrors the legacy `commit_open_exfat_entry`
        // path that lived in `vfs::mod.rs`.
        let (parent_cluster, _) = decode_inode(parent_inode);
        self.inner
            .lock()
            .update_entry(parent_cluster, name, new_size, new_inode)
    }
}

/// Probe + mount this filesystem at the root path.
///
/// Returns a fully-mounted [`ExFatFsDriver`] boxed as
/// `Box<dyn Filesystem + Send + Sync>` if the on-disk VBR's OEM
/// identifier reads `"EXFAT   "`.  Returns `None` if the volume is
/// not exFAT (the next probe in the registry takes over).
///
/// `_partition_sectors` is accepted for signature uniformity with the
/// other FS probes but unused here — `ExFatFs::new` reads the size
/// from the VBR itself.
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
) -> Option<ExFatFsDriver> {
    let mut buf = [0u8; 512];
    if !disk_read_sectors(device_id, partition_lba, 1, &mut buf) {
        return None;
    }
    if &buf[3..11] != b"EXFAT   " {
        return None;
    }
    ExFatFs::new(device_id, partition_lba)
        .ok()
        .map(ExFatFsDriver::new)
}
