//! Global block cache for sector-level read caching.
//!
//! Transparently caches disk sectors in RAM to avoid redundant I/O.
//! Uses LRU eviction with a hash table for O(1) lookups.
//! Dirty blocks support write-back for deferred metadata flushing.
//!
//! The cache is global and protected by its own spinlock (not the VFS mutex),
//! so lookups can proceed without holding the heavyweight VFS lock.

use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

#[cfg(target_arch = "x86_64")]
pub(crate) mod large_reads;
pub(crate) mod order;

/// Physical pages held by the reclaimable block buffers. The fixed sector
/// cache below is kernel heap storage and cannot be returned to the VM.
pub(crate) fn buffer_frames() -> usize {
    #[cfg(target_arch = "x86_64")]
    {
        large_reads::resident_frames()
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        0
    }
}

/// Number of cached sectors. 16384 × 512 = 8 MiB cache.
const CACHE_SECTORS: usize = 16384;

/// Sectors compared under one lock after they were written.
const FLUSH_PART: usize = 64;

/// What a flush gives to the drive at once.
const FLUSH_RUNS: usize = 32;
const FLUSH_SECTORS: usize = 1024;

/// Flush dirty data before write-back pressure gets close to eviction.
pub(crate) const DIRTY_FLUSH_HIGH_WATERMARK: u32 = (CACHE_SECTORS as u32 * 3) / 4;

/// Hash table size (power of two, ~2× slots for low collision rate).
const HASH_SIZE: usize = 32768;

/// Sentinel value for empty hash slots.
const EMPTY: u16 = 0xFFFF;

/// Disk IDs use 8 bits and LBAs 32 bits. Zero is a valid composite key.
const EMPTY_KEY: u64 = u64::MAX;

/// For very large ranges a single cache scan is cheaper than probing each LBA.
const RANGE_SCAN_THRESHOLD: u32 = 1024;

/// Clean read-cache inserts must stay cheap under streaming I/O.  A perfect
/// LRU victim scan over all 16K sectors costs more than the NVMe read it is
/// trying to cache, so clean inserts sample a small ring window and skip the
/// insert if that window is all dirty.
const CLEAN_INSERT_SCAN_LIMIT: usize = 128;

pub(crate) const MAX_DISKS: usize = 32;
const KEY_SEAL: u64 = 0xB10C_CACE_D15C_5AFE;

static WRITE_RANGE_START: [AtomicU64; MAX_DISKS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_DISKS]
};
static WRITE_RANGE_END: [AtomicU64; MAX_DISKS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_DISKS]
};
static DIRTY_ESTIMATE: [AtomicU32; MAX_DISKS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_DISKS]
};
static WRITEBACK_IN_PROGRESS: [AtomicBool; MAX_DISKS] = {
    const INIT: AtomicBool = AtomicBool::new(false);
    [INIT; MAX_DISKS]
};
static CORRUPT_CACHE_LOGS: AtomicU32 = AtomicU32::new(0);

pub(crate) struct WritebackGuard {
    disk_id: usize,
}

impl Drop for WritebackGuard {
    fn drop(&mut self) {
        WRITEBACK_IN_PROGRESS[self.disk_id].store(false, Ordering::Release);
    }
}

pub(crate) fn try_enter_writeback(disk_id: usize) -> Option<WritebackGuard> {
    WRITEBACK_IN_PROGRESS[disk_id]
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
        .then(|| WritebackGuard { disk_id }) // built only by its owner, dropping it releases
}

/// Serialize a dirty snapshot with foreground writes that bypass the cache.
/// A caller may yield while waiting, so it must hold no spinlock. Internal
/// writeback and swap bypass this gate to avoid recursive acquisition.
pub(crate) fn enter_writeback(disk_id: u8) -> Option<WritebackGuard> {
    let idx = disk_id as usize;
    if idx >= MAX_DISKS {
        return None;
    }
    let mut attempts = 0u32;
    loop {
        if let Some(guard) = try_enter_writeback(idx) {
            return Some(guard);
        }
        if crate::task::scheduler::current_tid() > 0 {
            crate::task::scheduler::contention_backoff(&mut attempts);
        } else {
            core::hint::spin_loop();
        }
    }
}

/// A cached sector entry.
struct CacheEntry {
    /// Composite key: (disk_id << 32) | lba.  EMPTY_KEY = empty slot.
    key: u64,
    /// Integrity seal for `key`. If random RAM scribbles turn a cache entry
    /// into a different LBA, writeback must drop it instead of persisting it.
    key_check: u64,
    /// LRU tick (higher = more recently used).
    tick: u32,
    /// Dirty flag — if true, must be flushed before eviction.
    dirty: bool,
    /// Refers to other things on the disk, see `order`.
    late: bool,
}

/// Global block cache with hash-accelerated LRU.
pub struct BlockCache {
    slots: Vec<CacheEntry>,
    /// Same indices and lifetime as slots. Keeping payloads consecutive
    /// allows a page hit to use one copy without interleaved metadata.
    data: Vec<[u8; 512]>,
    hash_table: Vec<u16>,
    tick: u32,
    next_free_hint: usize,
    /// Statistics
    hits: u64,
    misses: u64,
}

impl BlockCache {
    pub fn new() -> Self {
        BlockCache {
            slots: Vec::new(),
            data: Vec::new(),
            hash_table: Vec::new(),
            tick: 0,
            next_free_hint: 0,
            hits: 0,
            misses: 0,
        }
    }

    /// Initialize the cache (called once during boot, after heap is available).
    pub fn init(&mut self) {
        if !self.slots.is_empty() {
            return; // Already initialized
        }
        self.data = vec![[0; 512]; CACHE_SECTORS];
        self.slots.reserve(CACHE_SECTORS);
        for _ in 0..CACHE_SECTORS {
            self.slots.push(CacheEntry {
                key: EMPTY_KEY,
                key_check: 0,
                tick: 0,
                dirty: false,
                late: false,
            });
        }
        self.hash_table = vec![EMPTY; HASH_SIZE];
        self.next_free_hint = 0;
    }

    #[inline(always)]
    fn make_key(disk_id: u8, lba: u32) -> u64 {
        ((disk_id as u64) << 32) | (lba as u64)
    }

    #[inline(always)]
    fn make_key_check(key: u64, slot: usize) -> u64 {
        key ^ KEY_SEAL ^ (slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }

    #[inline(always)]
    fn slot_key_valid(&self, slot: usize) -> bool {
        slot < self.slots.len()
            && self.slots[slot].key != EMPTY_KEY
            && self.slots[slot].key_check == Self::make_key_check(self.slots[slot].key, slot)
    }

    #[inline(always)]
    fn set_slot_key(&mut self, slot: usize, key: u64) {
        self.slots[slot].key = key;
        self.slots[slot].key_check = if key == EMPTY_KEY {
            0
        } else {
            Self::make_key_check(key, slot)
        };
    }

    fn report_corrupt_slot(&self, slot: usize, context: &str) {
        if CORRUPT_CACHE_LOGS.fetch_add(1, Ordering::Relaxed) < 16 {
            let entry = &self.slots[slot];
            let slot_virt = entry as *const CacheEntry as u64;
            let slot_phys = crate::memory::virtual_mem::virt_to_phys(
                crate::memory::address::VirtAddr::new(slot_virt),
            )
            .unwrap_or(0);
            crate::serial_println!(
                "[blockcache] corrupt cache slot during {}: slot={} virt={:#018x} phys={:#018x} key={:#018x} check={:#018x} expected={:#018x} dirty={}",
                context,
                slot,
                slot_virt,
                slot_phys,
                entry.key,
                entry.key_check,
                Self::make_key_check(entry.key, slot),
                entry.dirty
            );
        }
    }

    fn quarantine_slot(&mut self, slot: usize, context: &str) {
        if slot >= self.slots.len() {
            return;
        }
        if self.slots[slot].key != EMPTY_KEY && !self.slot_key_valid(slot) {
            self.report_corrupt_slot(slot, context);
            // A corrupted key no longer identifies its original hash bucket.
            if let Some(idx) = self.hash_table.iter().position(|&s| s as usize == slot) {
                self.remove_hash_at(idx);
            }
            self.set_slot_key(slot, EMPTY_KEY);
            self.slots[slot].dirty = false;
            self.slots[slot].tick = 0;
        }
    }

    #[inline(always)]
    fn hash(key: u64) -> usize {
        // Fibonacci hashing for good distribution
        (key.wrapping_mul(11400714819323198485)) as usize >> (64 - 15) // >> to get HASH_SIZE=32768 index
    }

    /// Look up a sector in the cache. Returns true if found and copies data to `buf`.
    pub fn lookup(&mut self, disk_id: u8, lba: u32, buf: &mut [u8]) -> bool {
        let key = Self::make_key(disk_id, lba);
        let Some(idx) = self.find_hash_index(key) else {
            self.misses += 1;
            return false;
        };
        let index = self.hash_table[idx] as usize;
        let slot = &mut self.slots[index];
        let n = buf.len().min(512);
        buf[..n].copy_from_slice(&self.data[index][..n]);
        self.tick = self.tick.wrapping_add(1);
        slot.tick = self.tick;
        self.hits += 1;
        true
    }

    /// Look up a prefix of consecutive sectors, stopping at the first miss.
    pub fn lookup_range(&mut self, disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> u32 {
        let n = (buf.len() / 512).min(count as usize);
        (self.copy_cached_prefix(disk_id, lba, 0, &mut buf[..n * 512]) / 512) as u32
    }

    /// Copy only requested bytes, including partial first and last sectors.
    /// Sequential inserts usually occupy adjacent slots. The hint is local to
    /// this locked lookup, and every hit still validates the full key and seal.
    #[inline]
    fn copy_cached_prefix(&mut self, disk: u8, lba: u32, mut skip: usize, out: &mut [u8]) -> usize {
        let mut copied = 0;
        let mut hits = 0u32;
        while copied < out.len() {
            let Some(sector) = lba.checked_add(hits) else { break };
            let key = Self::make_key(disk, sector);
            let Some(idx) = self.find_hash_index(key) else {
                self.misses += 1;
                break;
            };
            let first = self.hash_table[idx] as usize;
            let mut end = first;
            let remaining = out.len() - copied;
            loop {
                hits += 1;
                self.slots[end].tick = self.tick.wrapping_add(hits);
                end += 1;
                if (end - first) * 512 - skip >= remaining || end == self.slots.len() {
                    break;
                }
                let Some(next) = lba.checked_add(hits) else { break };
                if self.slots[end].key != Self::make_key(disk, next) || !self.slot_key_valid(end) {
                    break;
                }
            }
            let run = &self.data[first..end].as_flattened()[skip..];
            let n = remaining.min(run.len());
            out[copied..copied + n].copy_from_slice(&run[..n]);
            copied += n;
            skip = 0;
        }
        self.tick = self.tick.wrapping_add(hits);
        self.hits += hits as u64;
        copied
    }

    /// Overlay all cached sectors in a range onto `buf`, without stopping at
    /// the first miss. This keeps disk reads coherent with dirty write-back
    /// entries that may live later in the requested range.
    pub fn overlay_range(&mut self, disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> u32 {
        if count == 0 {
            return 0;
        }
        if count > RANGE_SCAN_THRESHOLD {
            return self.overlay_range_by_slot_scan(disk_id, lba, count, buf);
        }

        let mut found = 0u32;
        for i in 0..count {
            let offset = i as usize * 512;
            if offset + 512 > buf.len() {
                break;
            }
            if self.lookup(disk_id, lba + i, &mut buf[offset..offset + 512]) {
                found += 1;
            }
        }
        found
    }

    fn overlay_range_by_slot_scan(
        &mut self,
        disk_id: u8,
        lba: u32,
        count: u32,
        buf: &mut [u8],
    ) -> u32 {
        let end = (lba as u64).saturating_add(count as u64);
        let mut found = 0u32;
        for i in 0..self.slots.len() {
            self.quarantine_slot(i, "overlay-range");
            if !self.slot_key_valid(i) || (self.slots[i].key >> 32) != disk_id as u64 {
                continue;
            }
            let slot_lba = self.slots[i].key & 0xFFFF_FFFF;
            if slot_lba < lba as u64 || slot_lba >= end {
                continue;
            }
            let offset = (slot_lba - lba as u64) as usize * 512;
            if offset + 512 > buf.len() {
                continue;
            }
            buf[offset..offset + 512].copy_from_slice(&self.data[i]);
            self.tick = self.tick.wrapping_add(1);
            self.slots[i].tick = self.tick;
            self.hits += 1;
            found += 1;
        }
        found
    }

    /// Insert a sector into the cache (clean, read-cache entry).
    pub fn insert(&mut self, disk_id: u8, lba: u32, data: &[u8]) {
        // Clean insert: choose_insert_victim never displaces a dirty slot when
        // dirty=false, so there is never anything to write through.
        let _ = self.insert_with_dirty(disk_id, lba, data, false, "insert-scan");
    }

    /// Insert a sector, optionally as dirty (write-back).
    ///
    /// Returns `Some((disk_id, lba, data))` when the chosen victim slot still
    /// held *unflushed dirty* data that had to be displaced. The caller MUST
    /// write that sector through to disk; dropping it silently is on-disk data
    /// corruption (a lost FAT/directory/bitmap write → truncated files,
    /// "file too short", "Invalid archive member header"). Update-in-place and
    /// clean-victim insertions return `None`.
    #[must_use]
    fn insert_with_dirty(
        &mut self,
        disk_id: u8,
        lba: u32,
        data: &[u8],
        dirty: bool,
        scan_context: &str,
    ) -> Option<(u8, u32, [u8; 512])> {
        if self.slots.is_empty() {
            return None; // Not initialized
        }
        let key = Self::make_key(disk_id, lba);

        if let Some(idx) = self.find_hash_index(key) {
            let index = self.hash_table[idx] as usize;
            let slot = &mut self.slots[index];
            // A disk read can finish after a concurrent write to the same LBA.
            // Never replace newer, unflushed data with a clean read result.
            if dirty || !slot.dirty {
                let n = data.len().min(512);
                self.data[index][..n].copy_from_slice(&data[..n]);
                slot.dirty = dirty;
                slot.late = false;
            }
            self.tick = self.tick.wrapping_add(1);
            slot.tick = self.tick;
            return None;
        }

        let Some(victim) = self.choose_insert_victim(dirty, scan_context) else {
            return None;
        };

        // Remove old entry from hash table
        let old_key = self.slots[victim].key;
        // If we are about to overwrite a slot whose dirty bytes are not yet on
        // disk, hand them back to the caller for a synchronous write-through.
        // Never reuse a dirty slot before its bytes reach the disk.
        let evicted = if self.slots[victim].dirty && old_key != EMPTY_KEY && self.slot_key_valid(victim) {
            Some((
                (old_key >> 32) as u8,
                (old_key & 0xFFFF_FFFF) as u32,
                self.data[victim],
            ))
        } else {
            None
        };
        if old_key != EMPTY_KEY {
            self.remove_from_hash(old_key, victim);
        }

        // Write new entry
        let n = data.len().min(512);
        self.data[victim][..n].copy_from_slice(&data[..n]);
        if n < 512 {
            // Zero-fill remainder
            for b in &mut self.data[victim][n..] {
                *b = 0;
            }
        }
        self.set_slot_key(victim, key);
        self.slots[victim].dirty = dirty;
        self.slots[victim].late = false;
        self.tick = self.tick.wrapping_add(1);
        self.slots[victim].tick = self.tick;

        // Eviction can move a probe chain, so find the free bucket afterwards.
        self.insert_hash(key, victim as u16);
        evicted
    }

    fn choose_insert_victim(&mut self, dirty: bool, scan_context: &str) -> Option<usize> {
        let len = self.slots.len();
        if len == 0 {
            return None;
        }

        let scan_limit = CLEAN_INSERT_SCAN_LIMIT.min(len);
        let mut first_clean = None;
        let mut dirty_victim = None;
        let mut min_dirty_tick = u32::MAX;
        for step in 0..scan_limit {
            let i = (self.next_free_hint + step) % len;
            self.quarantine_slot(i, scan_context);
            if self.slots[i].key == EMPTY_KEY {
                self.next_free_hint = (i + 1) % len;
                return Some(i);
            }
            if !self.slots[i].dirty && first_clean.is_none() {
                first_clean = Some(i);
                if !dirty {
                    break;
                }
            }
            if dirty && !self.slots[i].late && self.slots[i].tick < min_dirty_tick {
                min_dirty_tick = self.slots[i].tick;
                dirty_victim = Some(i);
            }
        }

        if let Some(i) = first_clean {
            self.next_free_hint = (i + 1) % len;
            return Some(i);
        }

        if !dirty {
            return None;
        }

        for step in scan_limit..len {
            let i = (self.next_free_hint + step) % len;
            self.quarantine_slot(i, scan_context);
            if self.slots[i].key == EMPTY_KEY || !self.slots[i].dirty {
                self.next_free_hint = (i + 1) % len;
                return Some(i);
            }
            if !self.slots[i].late && self.slots[i].tick < min_dirty_tick {
                min_dirty_tick = self.slots[i].tick;
                dirty_victim = Some(i);
            }
        }

        // Writers flush long before every place holds an entry of a folder.
        let i = dirty_victim.unwrap_or(self.next_free_hint);
        self.next_free_hint = (i + 1) % len;
        Some(i)
    }

    /// Insert multiple consecutive sectors from a buffer.
    pub fn insert_range(&mut self, disk_id: u8, lba: u32, count: u32, data: &[u8]) {
        for i in 0..count {
            let offset = i as usize * 512;
            if offset + 512 <= data.len() {
                self.insert(disk_id, lba + i, &data[offset..offset + 512]);
            }
        }
    }

    /// Insert a dirty sector (for write-back caching).
    /// Insert a dirty (write-back) sector. Returns an evicted-but-unflushed
    /// dirty sector `(disk_id, lba, data)` that the caller MUST write through
    /// to disk so it is never lost.
    #[must_use]
    pub fn insert_dirty(
        &mut self,
        disk_id: u8,
        lba: u32,
        data: &[u8],
    ) -> Option<(u8, u32, [u8; 512])> {
        self.insert_with_dirty(disk_id, lba, data, true, "insert-dirty-scan")
    }

    /// Invalidate a cached sector (e.g. after direct disk write).
    pub fn invalidate(&mut self, disk_id: u8, lba: u32) {
        if let Some(idx) = self.find_hash_index(Self::make_key(disk_id, lba)) {
            let slot = self.hash_table[idx] as usize;
            self.remove_hash_at(idx);
            self.set_slot_key(slot, EMPTY_KEY);
            self.slots[slot].dirty = false;
        }
    }

    /// Invalidate a range of sectors.
    pub fn invalidate_range(&mut self, disk_id: u8, lba: u32, count: u32) {
        self.finish_direct_write(disk_id, lba, count, true);
    }

    /// A failed multi-command write may have updated a prefix. Clean data
    /// must be re-read, but keep unflushed dirty sectors available for retry.
    fn finish_direct_write(&mut self, disk_id: u8, lba: u32, count: u32, ok: bool) {
        if count == 0 {
            return;
        }
        if !ok || count > RANGE_SCAN_THRESHOLD {
            let end = (lba as u64).saturating_add(count as u64);
            for i in 0..self.slots.len() {
                self.quarantine_slot(i, "invalidate-range");
                if !ok && self.slots[i].dirty {
                    continue;
                }
                if !self.slot_key_valid(i) || (self.slots[i].key >> 32) != disk_id as u64 {
                    continue;
                }
                let slot_lba = self.slots[i].key & 0xFFFF_FFFF;
                if slot_lba < lba as u64 || slot_lba >= end {
                    continue;
                }
                let key = self.slots[i].key;
                self.remove_from_hash(key, i);
                self.set_slot_key(i, EMPTY_KEY);
                self.slots[i].dirty = false;
                self.slots[i].tick = 0;
                self.next_free_hint = i;
            }
            return;
        }

        for i in 0..count {
            self.invalidate(disk_id, lba + i);
        }
    }

    /// Flush all dirty sectors for a given disk by calling the provided write function.
    /// Returns true if all writes succeeded.
    pub fn flush_dirty<F>(&mut self, disk_id: u8, mut write_fn: F) -> bool
    where
        F: FnMut(u32, &[u8]) -> bool, // (lba, data) -> success
    {
        let mut i = 0;
        let mut all_ok = true;
        while i < self.slots.len() {
            self.quarantine_slot(i, "flush-dirty");
            if self.slots[i].dirty
                && self.slot_key_valid(i)
                && (self.slots[i].key >> 32) == disk_id as u64
            {
                let start_lba = (self.slots[i].key & 0xFFFFFFFF) as u32;
                self.slots[i].dirty = false;

                // Simple single-sector flush (coalescing would require sorting)
                if !write_fn(start_lba, &self.data[i]) {
                    all_ok = false;
                    self.slots[i].dirty = true; // Re-mark on failure
                }
            }
            i += 1;
        }
        all_ok
    }

    /// Get cache statistics: (hits, misses, hit_rate_percent).
    pub fn stats(&self) -> (u64, u64, u32) {
        let total = self.hits + self.misses;
        let rate = if total > 0 {
            (self.hits * 100 / total) as u32
        } else {
            0
        };
        (self.hits, self.misses, rate)
    }

    /// Linear probing with at most 50% occupancy. Every live mapping is in
    /// its own probe chain, including runs longer than 32 collisions.
    fn find_hash_index(&self, key: u64) -> Option<usize> {
        let start = Self::hash(key);
        for probe in 0..self.hash_table.len() {
            let idx = (start + probe) & (HASH_SIZE - 1);
            let slot = self.hash_table[idx];
            if slot == EMPTY {
                break;
            }
            let si = slot as usize;
            if si < self.slots.len() && self.slots[si].key == key && self.slot_key_valid(si) {
                return Some(idx);
            }
        }
        None
    }

    fn insert_hash(&mut self, key: u64, slot: u16) {
        let start = Self::hash(key);
        for probe in 0..self.hash_table.len() {
            let idx = (start + probe) & (HASH_SIZE - 1);
            if self.hash_table[idx] == EMPTY {
                self.hash_table[idx] = slot;
                return;
            }
        }
        crate::serial_println!("[blockcache] hash table full for key={:#x}", key);
    }

    fn remove_from_hash(&mut self, key: u64, slot: usize) {
        if let Some(idx) = self.find_hash_index(key) {
            if self.hash_table[idx] as usize == slot {
                self.remove_hash_at(idx);
            }
        }
    }

    /// Backward-shift deletion keeps a true empty bucket at the end of
    /// each chain. Repeated eviction cannot fill the table with tombstones.
    fn remove_hash_at(&mut self, mut hole: usize) {
        let mask = HASH_SIZE - 1;
        let mut next = (hole + 1) & mask;
        self.hash_table[hole] = EMPTY;
        for _ in 0..HASH_SIZE {
            let slot = self.hash_table[next];
            if slot == EMPTY {
                break;
            }
            if let Some(entry) = self.slots.get(slot as usize) {
                let home = Self::hash(entry.key);
                // Move an entry only if its probe path crosses the hole.
                if (hole.wrapping_sub(home) & mask) < (next.wrapping_sub(home) & mask) {
                    self.hash_table[hole] = slot;
                    self.hash_table[next] = EMPTY;
                    hole = next;
                }
            }
            next = (next + 1) & mask;
        }
    }
}

// ── Global instance ─────────────────────────────────────────────────────────

use crate::sync::spinlock::Spinlock;

/// Fast check — avoids touching the Spinlock before the cache is ready.
static CACHE_READY: AtomicBool = AtomicBool::new(false);

static BLOCK_CACHE: Spinlock<BlockCache> = Spinlock::new(BlockCache {
    slots: Vec::new(),
    data: Vec::new(),
    hash_table: Vec::new(),
    tick: 0,
    next_free_hint: 0,
    hits: 0,
    misses: 0,
});

/// Returns true if the block cache has been initialized and is ready to use.
#[inline]
pub fn is_ready() -> bool {
    CACHE_READY.load(Ordering::Acquire)
}

/// Initialize the global block cache (call once after heap init).
pub fn init() {
    BLOCK_CACHE.lock().init();
    CACHE_READY.store(true, Ordering::Release);
}

/// Limit lazy write-back for a physical disk to the mounted system partition.
///
/// Reads may still cover the whole disk (partition scanning, ESP access), but
/// write-back should never be able to persist a corrupted cache key into GPT,
/// the ESP, or LBA0.
pub fn set_write_range(disk_id: u8, start_lba: u64, sector_count: u64) {
    let idx = disk_id as usize;
    if idx >= MAX_DISKS || sector_count == 0 {
        return;
    }
    let end = start_lba.saturating_add(sector_count);
    WRITE_RANGE_START[idx].store(start_lba, Ordering::Release);
    WRITE_RANGE_END[idx].store(end, Ordering::Release);
    crate::serial_verbose_println!(
        "[blockcache] disk {} write-back range set to [{}..{})",
        disk_id,
        start_lba,
        end
    );
}

/// Temporarily restrict a private test disk, restoring even an unset range.
#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) fn with_test_write_range<T>(disk: u8, start: u64, count: u64, run: impl FnOnce() -> T) -> T {
    let i = disk as usize;
    let old_start = WRITE_RANGE_START[i].load(Ordering::Acquire);
    let old_end = WRITE_RANGE_END[i].load(Ordering::Acquire);
    set_write_range(disk, start, count);
    let result = run();
    WRITE_RANGE_START[i].store(old_start, Ordering::Release);
    WRITE_RANGE_END[i].store(old_end, Ordering::Release);
    result
}

#[inline]
pub fn write_range_allows(disk_id: u8, lba: u32, count: u32) -> bool {
    let idx = disk_id as usize;
    if idx >= MAX_DISKS {
        return true;
    }
    let end = WRITE_RANGE_END[idx].load(Ordering::Acquire);
    if end == 0 {
        return true;
    }
    let start = WRITE_RANGE_START[idx].load(Ordering::Acquire);
    let req_start = lba as u64;
    let req_end = req_start.saturating_add(count as u64);
    req_start >= start && req_end <= end
}

/// Try to read `count` sectors from cache. Returns number of sectors served
/// from cache (starting from lba, stops at first miss).
pub fn cached_read(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> u32 {
    if !CACHE_READY.load(Ordering::Acquire) {
        return 0;
    }
    BLOCK_CACHE.lock().lookup_range(disk_id, lba, count, buf)
}

/// A miss can leave a prefix in the destination. The storage layer falls
/// back to a normal coherent sector read for the entire requested range.
pub(crate) fn cached_bytes(disk: u8, lba: u32, skip: usize, out: &mut [u8]) -> bool {
    if skip >= 512 || !is_ready() {
        return false;
    }
    BLOCK_CACHE.lock().copy_cached_prefix(disk, lba, skip, out) == out.len()
}

/// Expose a single validated span only for the lifetime of the cache guard.
/// A partial hit must not change the destination, even if a later read fails.
#[cfg(target_arch = "x86_64")]
pub(crate) fn try_cached_span(
    disk: u8, lba: u32, skip: usize, len: usize, copy: impl FnOnce(&[u8]) -> bool,
) -> bool {
    if skip >= 512 || !(1..=4096).contains(&len) || !is_ready() {
        return false;
    }
    let Some(mut cache) = BLOCK_CACHE.try_lock() else { return false };
    let key = BlockCache::make_key(disk, lba);
    let Some(index) = cache.find_hash_index(key) else { return false };
    let first = cache.hash_table[index] as usize;
    let count = (skip + len).div_ceil(512);
    if first + count > cache.slots.len() || lba.checked_add(count as u32 - 1).is_none() {
        return false;
    }
    for i in 1..count {
        if cache.slots[first + i].key != key + i as u64 || !cache.slot_key_valid(first + i) {
            return false;
        }
    }
    let span = cache.data[first..first + count].as_flattened();
    if !copy(&span[skip..skip + len]) {
        return false;
    }
    let tick = cache.tick;
    for (i, slot) in cache.slots[first..first + count].iter_mut().enumerate() {
        slot.tick = tick.wrapping_add(i as u32 + 1);
    }
    cache.tick = tick.wrapping_add(count as u32);
    cache.hits += count as u64;
    true
}

/// Overlay cached sectors anywhere in the range onto `buf`.
///
/// Unlike `cached_read`, this intentionally scans the whole range. It is used
/// after a backend read to restore read-after-write coherence for dirty
/// write-back sectors when the range had an earlier cache miss.
pub fn overlay_cached(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> u32 {
    if !CACHE_READY.load(Ordering::Acquire) {
        return 0;
    }
    BLOCK_CACHE.lock().overlay_range(disk_id, lba, count, buf)
}

/// Check for redundant speculative I/O without copying or changing LRU state.
pub fn range_cached(disk_id: u8, lba: u32, count: u32) -> bool {
    if !CACHE_READY.load(Ordering::Acquire) {
        return false;
    }
    let cache = BLOCK_CACHE.lock();
    (0..count).all(|offset| {
        cache.find_hash_index(BlockCache::make_key(disk_id, lba + offset)).is_some()
    })
}

/// Recheck after locking for every batch. A concurrent bulk write can
/// invalidate cache entries while the reader yields between batches.
#[cfg(target_arch = "x86_64")]
pub fn populate(disk_id: u8, lba: u32, count: u32, data: &[u8], generation: u64) -> bool {
    if !CACHE_READY.load(Ordering::Acquire) {
        return false;
    }
    let mut cache = BLOCK_CACHE.lock();
    if crate::drivers::storage::changed_since(disk_id, generation, lba, count) {
        return false;
    }
    cache.insert_range(disk_id, lba, count, data);
    true
}

/// Invalidate cached sectors (after a direct write to disk).
pub fn invalidate(disk_id: u8, lba: u32, count: u32) {
    if !CACHE_READY.load(Ordering::Acquire) {
        return;
    }
    BLOCK_CACHE.lock().invalidate_range(disk_id, lba, count);
    #[cfg(target_arch = "x86_64")]
    large_reads::invalidate(disk_id, lba, count as u64);
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn finish_direct_write(disk_id: u8, lba: u32, count: u32, ok: bool) {
    if !CACHE_READY.load(Ordering::Acquire) {
        crate::drivers::storage::note_disk_write(disk_id, lba, count as u64);
        return;
    }
    // A concurrent prefetch must not see the new generation, copy the old
    // cached sectors over its buffer, then republish them after invalidation.
    // Advance the generation under the same lock used by overlay and populate.
    let mut cache = BLOCK_CACHE.lock();
    crate::drivers::storage::note_disk_write(disk_id, lba, count as u64);
    cache.finish_direct_write(disk_id, lba, count, ok);
    drop(cache);
    large_reads::invalidate(disk_id, lba, count as u64);
}

#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) fn test_direct_write_order(ctx: &mut crate::kunit::TestContext) {
    use crate::drivers::storage::{disk_write_generation, ordered_direct_write};
    // No disk access. Verify the foreground path participates in the same
    // ordering as writeback, including when a transfer fails partway.
    const DISK: u8 = 14;
    let before = disk_write_generation(DISK);
    let mut held = false;
    let ok = ordered_direct_write(DISK, 10, 2, || {
        held = WRITEBACK_IN_PROGRESS[DISK as usize].load(Ordering::Acquire)
            && !WRITEBACK_IN_PROGRESS[0].load(Ordering::Acquire);
        false
    });
    ctx.expect_true(!ok && held, "raw write excludes a snapshot only on its own disk");
    ctx.expect_true(!WRITEBACK_IN_PROGRESS[DISK as usize].load(Ordering::Acquire),
                    "failed direct write releases the disk");
    ctx.expect_true(disk_write_generation(DISK) != before, "failed writes cancel old reads");

    let mut cache = BlockCache::new();
    cache.init();
    cache.insert(DISK, 10, &[3; 512]);
    cache.insert(0, 10, &[4; 512]);
    let _ = cache.insert_dirty(DISK, 11, &[5; 512]);
    let mut sector = [0; 512];
    cache.finish_direct_write(DISK, 10, 2, false);
    ctx.expect_true(!cache.lookup(DISK, 10, &mut sector), "drop a possibly written clean prefix");
    ctx.expect_true(cache.lookup(0, 10, &mut sector) && sector[0] == 4, "other disk untouched");
    ctx.expect_true(cache.lookup(DISK, 11, &mut sector) && sector[0] == 5,
                    "failure preserves dirty bytes");
    cache.finish_direct_write(DISK, 10, 2, true);
    ctx.expect_true(!cache.lookup(DISK, 11, &mut sector), "success supersedes the older dirty data");
}

/// Invalidate all cached sectors for a disk.
pub fn invalidate_disk(disk_id: u8) {
    if !CACHE_READY.load(Ordering::Acquire) {
        return;
    }
    let mut cache = BLOCK_CACHE.lock();
    #[cfg(target_arch = "x86_64")]
    crate::drivers::storage::note_disk_write(disk_id, 0, 1 << 32);
    for i in 0..cache.slots.len() {
        cache.quarantine_slot(i, "invalidate-disk");
        if cache.slot_key_valid(i) && (cache.slots[i].key >> 32) == disk_id as u64 {
            let key = cache.slots[i].key;
            cache.remove_from_hash(key, i);
            cache.set_slot_key(i, EMPTY_KEY);
            cache.slots[i].dirty = false;
        }
    }
    drop(cache);
    #[cfg(target_arch = "x86_64")]
    large_reads::invalidate(disk_id, 0, 1 << 32);
}

/// Insert sectors as dirty (write-back caching). The data is cached in RAM
/// and will be written to disk later during writeback.
pub fn write_back(disk_id: u8, lba: u32, count: u32, data: &[u8]) {
    write_back_as(disk_id, lba, count, data, order::When::First)
}

pub(crate) fn write_back_as(disk_id: u8, lba: u32, count: u32, data: &[u8], when: order::When) {
    if !CACHE_READY.load(Ordering::Acquire) {
        return;
    }
    if !write_range_allows(disk_id, lba, count) {
        crate::serial_println!(
            "[blockcache] refusing write-back outside system partition: disk={} lba={} count={}",
            disk_id,
            lba,
            count
        );
        return;
    }
    // Dirty sectors displaced from the cache while inserting these write-back
    // entries. They are written through to disk AFTER releasing the cache lock,
    // so we never (a) lose unflushed dirty data, nor (b) hold the cache spinlock
    // across disk I/O.
    let mut evicted: alloc::vec::Vec<(u8, u32, [u8; 512])> = alloc::vec::Vec::new();
    let mut accepted = 0u32;
    {
        let mut cache = BLOCK_CACHE.lock();
        let late = order::is_late(disk_id, when);
        for i in 0..count {
            let offset = i as usize * 512;
            if offset + 512 <= data.len() {
                if let Some(ev) = cache.insert_dirty(disk_id, lba + i, &data[offset..offset + 512])
                {
                    evicted.push(ev);
                }
                if late {
                    if let Some(idx) = cache.find_hash_index(BlockCache::make_key(disk_id, lba + i)) {
                        let slot = cache.hash_table[idx] as usize;
                        cache.slots[slot].late = true;
                    }
                }
                accepted += 1;
            }
        }
    }
    #[cfg(target_arch = "x86_64")]
    large_reads::invalidate(disk_id, lba, count as u64);
    for (ev_disk, ev_lba, ev_data) in &evicted {
        crate::drivers::storage::write_sectors_direct_on_disk(*ev_disk, *ev_lba, 1, ev_data);
    }
    if (disk_id as usize) < MAX_DISKS && accepted > 0 {
        DIRTY_ESTIMATE[disk_id as usize].fetch_add(accepted, Ordering::Relaxed);
    }
}

/// Return true when another write-back batch would push the cache into a
/// range where dirty eviction becomes likely.
pub fn should_flush_before_write_back(disk_id: u8, incoming_count: u32) -> bool {
    if !CACHE_READY.load(Ordering::Acquire) {
        return false;
    }
    let idx = disk_id as usize;
    if idx >= MAX_DISKS {
        return false;
    }
    let estimate = DIRTY_ESTIMATE[idx].load(Ordering::Relaxed);
    if estimate.saturating_add(incoming_count) < DIRTY_FLUSH_HIGH_WATERMARK {
        return false;
    }

    let mut cache = BLOCK_CACHE.lock();
    let mut dirty = 0u32;
    for i in 0..cache.slots.len() {
        cache.quarantine_slot(i, "dirty-pressure");
        let slot = &cache.slots[i];
        if slot.dirty && cache.slot_key_valid(i) && (slot.key >> 32) == disk_id as u64 {
            dirty += 1;
        }
    }
    DIRTY_ESTIMATE[idx].store(dirty, Ordering::Relaxed);
    dirty.saturating_add(incoming_count) >= DIRTY_FLUSH_HIGH_WATERMARK
}

/// A changed sector as it was when the flush began.
struct DirtyCopy {
    key: u64,
    lba: u32,
    slot: usize,
    late: bool,
    data: [u8; 512],
}

/// Tests of what happens without memory for the copies
#[cfg(feature = "kunit")]
pub(crate) static NO_ROOM: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Write runs of consecutive sectors and mark them as clean. Returns how many
/// sectors reached the disk.
fn flush_runs(disk_id: u8, snapshot: &[DirtyCopy], runs: &[core::ops::Range<usize>]) -> u32 {
    // No cache lock while the disk works: the copies are ours.
    let sectors: usize = runs.iter().map(|r| r.len()).sum();
    let mut buf = Vec::new();
    let room = buf.try_reserve_exact(sectors * 512).is_ok();
    #[cfg(feature = "kunit")]
    let room = room && !NO_ROOM.load(Ordering::Acquire);
    // The memory can only get free if the cache does. Halves need less, and a
    // single sector needs none.
    if !room && sectors > 1 {
        if let [run] = runs {
            let middle = run.start + run.len() / 2;
            return flush_runs(disk_id, snapshot, &[run.start..middle])
                + flush_runs(disk_id, snapshot, &[middle..run.end]);
        }
        let (some, others) = runs.split_at(runs.len() / 2);
        return flush_runs(disk_id, snapshot, some) + flush_runs(disk_id, snapshot, others);
    }
    if !room {
        let snap = &snapshot[runs[0].start];
        let ok = crate::drivers::storage::write_sectors_direct_on_disk(disk_id, snap.lba, 1, &snap.data);
        return clean_runs(snapshot, runs, &[ok]);
    }
    for snap in runs.iter().flat_map(|r| &snapshot[r.clone()]) {
        buf.extend_from_slice(&snap.data);
    }
    let mut rest = &buf[..];
    let writes: Vec<(u32, &[u8])> = runs.iter().map(|r| {
        let (data, after) = rest.split_at(r.len() * 512);
        rest = after;
        (snapshot[r.start].lba, data)
    }).collect();
    clean_runs(snapshot, runs, &crate::drivers::storage::write_back_runs(disk_id, &writes))
}

/// Returns how many sectors are written.
fn clean_runs(snapshot: &[DirtyCopy], runs: &[core::ops::Range<usize>], written: &[bool]) -> u32 {
    // Reconcile dirty flags under the lock, checking key identity per slot:
    //   * write succeeded + slot still holds our key      → clear dirty
    //   * write failed  + slot still holds our key        → leave dirty
    //   * slot was evicted/repopulated (key differs)      → don't touch;
    //     whatever is there now has its own dirty flag lifecycle
    let mut flushed = 0;
    for (run, &ok) in runs.iter().zip(written) {
        if !ok {
            continue;
        }
        flushed += run.len() as u32;
        for part in snapshot[run.clone()].chunks(FLUSH_PART) {
            let mut cache = BLOCK_CACHE.lock();
            for snap in part {
                if snap.slot < cache.slots.len()
                    && cache.slots[snap.slot].key == snap.key
                    && cache.slots[snap.slot].key_check == BlockCache::make_key_check(snap.key, snap.slot)
                    && cache.data[snap.slot] == snap.data
                {
                    cache.slots[snap.slot].dirty = false;
                }
            }
        }
    }
    flushed
}

/// Flush all dirty sectors to disk. Uses the provided write function to
/// perform the actual I/O. Coalesces consecutive dirty sectors into single
/// multi-sector writes for efficiency.
/// Returns number of sectors flushed.
pub fn writeback_flush(disk_id: u8) -> u32 {
    writeback_flush_checked(disk_id).0
}

/// A zero count can also mean that every write failed. Structural updates
/// must distinguish that from an empty dirty list before publishing links.
pub(crate) fn writeback_flush_checked(disk_id: u8) -> (u32, bool) {
    flush_pass(disk_id, false)
}

/// Make place for a writer, who has no use for a slow flush of the drive. The
/// entries of folders stay for the next pass, unless they take the place.
pub(crate) fn writeback_relieve(disk_id: u8) {
    writeback_early(disk_id);
}

/// Write everything but entries of folders. The drive can still hold it.
pub(crate) fn writeback_early(disk_id: u8) -> bool {
    flush_pass(disk_id, true).1 || flush_pass(disk_id, false).1
}

/// `early` writes only what does not have to wait for anything, and is not a
/// pass in the sense of `order`. It fails if that is too little.
fn flush_pass(disk_id: u8, early: bool) -> (u32, bool) {
    if !CACHE_READY.load(Ordering::Acquire) {
        return (0, true);
    }
    let _writeback_guard = match enter_writeback(disk_id) {
        Some(guard) => guard,
        None => return (0, false),
    };

    // Snapshot dirty blocks as (lba, 512-byte data) pairs under a single lock.
    //
    // Previously this function collected `(lba, slot_index)`, dropped the lock,
    // then re-acquired it later and read cache.data[slot_index]. Between
    // the two lock windows another CPU could call `insert()` / `populate()`
    // and EVICT the dirty slot, filling it with data for a different LBA.
    // Writeback would then flush the wrong bytes to the wrong sector — silent
    // data corruption plus a free-list-level inconsistency when the evictor's
    // allocator touched the same memory region. Snapshotting the data while
    // we still hold the lock removes the window entirely.
    //
    // `key` is captured together with (lba,data) so the re-lock below can
    // verify the slot still holds the same entry before clearing the dirty
    // flag. If it was evicted and repopulated we leave dirty=true on the new
    // occupant so a subsequent writeback cycle flushes whatever belongs there.

    // Reserve outside the IRQ-disabled cache lock. If the estimate was
    // low, retry the complete snapshot instead of growing under the lock.
    let mut snapshot: alloc::vec::Vec<DirtyCopy> = alloc::vec::Vec::new();
    let mut number = 0;
    let mut left = 0;
    let mut needed =
        (DIRTY_ESTIMATE[disk_id as usize].load(Ordering::Relaxed) as usize).min(CACHE_SECTORS);
    loop {
        snapshot.clear();
        if snapshot.try_reserve_exact(needed).is_err() {
            return (0, false);
        }
        let mut cache = BLOCK_CACHE.lock();
        needed = 0;
        left = 0;
        for i in 0..cache.slots.len() {
            cache.quarantine_slot(i, "writeback-snapshot");
            let entry = &cache.slots[i];
            if entry.dirty && cache.slot_key_valid(i) && (entry.key >> 32) == disk_id as u64 {
                if early && entry.late {
                    left += 1;
                    continue;
                }
                needed += 1;
                if needed > snapshot.capacity() {
                    continue;
                }
                let lba = (entry.key & 0xFFFFFFFF) as u32;
                snapshot.push(DirtyCopy {
                    key: entry.key,
                    lba,
                    slot: i,
                    late: entry.late,
                    data: cache.data[i],
                });
            }
        }
        if snapshot.len() == needed {
            if !early {
                number = order::begin(disk_id);
            }
            break;
        }
    }

    if snapshot.is_empty() {
        if (disk_id as usize) < MAX_DISKS {
            DIRTY_ESTIMATE[disk_id as usize].store(left, Ordering::Relaxed);
        }
        if !early {
            order::written(disk_id, number);
        }
        return (0, left < DIRTY_FLUSH_HIGH_WATERMARK / 2);
    }

    // What entries of folders refer to comes first, see `order`. Within both
    // parts, sort by LBA so coalescing works regardless of slot-order.
    snapshot.sort_unstable_by_key(|c| (c.late, c.lba));
    let first_late = snapshot.partition_point(|c| !c.late);

    let mut flushed = 0u32;
    let mut dropped = 0;
    let mut runs: Vec<core::ops::Range<usize>> = Vec::with_capacity(FLUSH_RUNS);
    let mut i = 0;
    while i < snapshot.len() {
        if i == first_late {
            if !runs.is_empty() {
                flushed += flush_runs(disk_id, &snapshot, &runs);
                runs.clear();
            }
            // The next pass tries again what did not work. The drive can also
            // still hold something of the last pass.
            if flushed as usize + dropped != first_late || !order::barrier(disk_id) {
                break;
            }
        }
        // Find run of consecutive LBAs.
        let run_start_lba = snapshot[i].lba;
        let mut run_len = 1usize;
        while i + run_len < if i < first_late { first_late } else { snapshot.len() }
            && snapshot[i + run_len].lba == run_start_lba + run_len as u32
        {
            run_len += 1;
        }

        let disk_sectors = crate::drivers::storage::disk_sector_count(disk_id);
        if !write_range_allows(disk_id, run_start_lba, run_len as u32) {
            crate::serial_println!(
                "[blockcache] dropping dirty run outside system partition: disk={} lba={} count={}",
                disk_id,
                run_start_lba,
                run_len
            );
            {
                let mut cache = BLOCK_CACHE.lock();
                for j in 0..run_len {
                    let snap = &snapshot[i + j];
                    if snap.slot >= cache.slots.len() {
                        continue;
                    }
                    if cache.slots[snap.slot].key == snap.key && cache.slot_key_valid(snap.slot) {
                        cache.remove_from_hash(snap.key, snap.slot);
                        cache.set_slot_key(snap.slot, EMPTY_KEY);
                        cache.slots[snap.slot].dirty = false;
                    }
                }
            }
            i += run_len;
            dropped += run_len;
            continue;
        }

        if disk_sectors > 0 && (run_start_lba as u64).saturating_add(run_len as u64) > disk_sectors
        {
            crate::serial_println!(
                "[blockcache] dropping corrupt dirty run: disk={} lba={} count={} sectors={}",
                disk_id,
                run_start_lba,
                run_len,
                disk_sectors
            );
            {
                let mut cache = BLOCK_CACHE.lock();
                for j in 0..run_len {
                    let snap = &snapshot[i + j];
                    if snap.slot >= cache.slots.len() {
                        continue;
                    }
                    if cache.slots[snap.slot].key == snap.key && cache.slot_key_valid(snap.slot) {
                        cache.remove_from_hash(snap.key, snap.slot);
                        cache.set_slot_key(snap.slot, EMPTY_KEY);
                        cache.slots[snap.slot].dirty = false;
                    }
                }
            }
            i += run_len;
            dropped += run_len;
            continue;
        }

        // Many runs are short, a file and its entry each. The drive gets them
        // together instead of one after the other.
        runs.push(i..i + run_len);
        i += run_len;
        let sectors = i - runs[0].start;
        if i < snapshot.len() && sectors < FLUSH_SECTORS && runs.len() < FLUSH_RUNS {
            continue;
        }
        flushed += flush_runs(disk_id, &snapshot, &runs);
        runs.clear();
        if i < snapshot.len() && crate::task::scheduler::current_tid() > 0 {
            crate::task::scheduler::schedule();
        }
    }
    if !runs.is_empty() {
        flushed += flush_runs(disk_id, &snapshot, &runs);
    }

    if (disk_id as usize) < MAX_DISKS && flushed > 0 {
        let estimate = DIRTY_ESTIMATE[disk_id as usize].load(Ordering::Relaxed);
        DIRTY_ESTIMATE[disk_id as usize].store(estimate.saturating_sub(flushed), Ordering::Relaxed);
    }

    if !early && flushed as usize + dropped == snapshot.len() {
        order::written(disk_id, number);
    }
    (flushed, flushed as usize == snapshot.len() && left < DIRTY_FLUSH_HIGH_WATERMARK / 2)
}

/// Return the number of dirty sectors in the cache.
pub fn dirty_count(disk_id: u8) -> u32 {
    if !CACHE_READY.load(Ordering::Acquire) {
        return 0;
    }
    let mut cache = BLOCK_CACHE.lock();
    let mut count = 0u32;
    for i in 0..cache.slots.len() {
        cache.quarantine_slot(i, "dirty-count");
        let slot = &cache.slots[i];
        if slot.dirty && cache.slot_key_valid(i) && (slot.key >> 32) == disk_id as u64 {
            count += 1;
        }
    }
    count
}

/// Get cache stats: (hits, misses, hit_rate_percent).
pub fn stats() -> (u64, u64, u32) {
    if !CACHE_READY.load(Ordering::Acquire) {
        return (0, 0, 0);
    }
    BLOCK_CACHE.lock().stats()
}
