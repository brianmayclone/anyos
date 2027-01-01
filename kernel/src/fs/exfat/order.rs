//! What a loss of power at any moment must not break: an entry on the medium
//! refers to clusters that have the content of the file, a complete chain and
//! an allocation. See `blockcache::order` for how the disk gets it that way.
//!
//! The FAT and the bitmap are in memory. They go to the sector cache before
//! any entry does, so the same or an earlier pass of the writeback takes them.
use super::*;
use crate::fs::blockcache::order as passes;
use core::ops::Range;

/// Clusters of a file whose entry is gone.
pub(super) struct Freed {
    start: u32,
    /// Without a chain in the FAT.
    contiguous: bool,
    count: u32,
    /// The pass that takes the change of the entry.
    pass: u64,
}

pub(super) fn widen(span: &mut Range<usize>, at: usize) {
    *span = if span.is_empty() { at..at + 1 } else { span.start.min(at)..span.end.max(at + 1) };
}

/// The next run of set bits from `at`, looking at the bytes of `span` only.
fn next_run(bits: &[u8], span: &Range<usize>, at: usize) -> Option<Range<usize>> {
    let end = span.end.min(bits.len()) * 8;
    let set = |i: usize| bits[i / 8] & 1 << (i % 8) != 0;
    let mut start = at.max(span.start * 8);
    while start < end && !set(start) {
        start += if start % 8 == 0 && bits[start / 8] == 0 { 8 } else { 1 };
    }
    (start < end).then(|| start..(start..end).find(|&i| !set(i)).unwrap_or(end))
}

impl ExFatFs {
    /// Only local drives with ordered writeback separate the FAT from the
    /// entries and track when a removed entry has reached the medium.
    pub(super) fn ordered_entries(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            let disk = self.device_id as u8;
            (disk as usize) < crate::fs::blockcache::MAX_DISKS
                && crate::fs::blockcache::is_ready()
                && !crate::drivers::storage::network_block::owns(disk)
        }
        #[cfg(not(target_arch = "x86_64"))]
        { false }
    }

    /// Put changed sectors of the FAT and the bitmap into the sector cache.
    pub(super) fn store_tables(&mut self) -> Result<(), FsError> {
        let mut at = 0;
        while let Some(run) = next_run(&self.fat_dirty, &self.fat_span, at) {
            let sectors = run.start..run.end.min(self.fat_length as usize);
            if sectors.is_empty() { break; }
            let bytes = sectors.start * 512..(sectors.end * 512).min(self.fat_cache.len());
            let lba = self.partition_start_lba + self.fat_offset + sectors.start as u32;
            if self.has_growth() {
                let mut part = self.fat_cache[bytes.clone()].to_vec();
                self.without_growth(bytes.start, &mut part);
                self.write_sectors(lba, sectors.len() as u32, &part)?;
            } else {
                self.write_sectors(lba, sectors.len() as u32, &self.fat_cache[bytes])?;
            }
            at = run.end;
        }
        let used = core::mem::take(&mut self.fat_span);
        self.fat_dirty[used].fill(0);

        let per_cluster = self.sectors_per_cluster() as usize;
        at = 0;
        while let Some(run) = next_run(&self.bitmap_dirty, &self.bitmap_span, at) {
            let sectors = run.start..run.end.min(self.bitmap.len().div_ceil(512));
            if sectors.is_empty() { break; }
            // The bitmap is contiguous.
            let cluster = self.bitmap_cluster + (sectors.start / per_cluster) as u32;
            let lba = self.cluster_to_lba(cluster)? + (sectors.start % per_cluster) as u32;
            let bytes = sectors.start * 512..(sectors.end * 512).min(self.bitmap.len());
            if bytes.len() == sectors.len() * 512 {
                self.write_sectors(lba, sectors.len() as u32, &self.bitmap[bytes])?;
            } else {
                let mut padded = vec![0u8; sectors.len() * 512];
                padded[..bytes.len()].copy_from_slice(&self.bitmap[bytes]);
                self.write_sectors(lba, sectors.len() as u32, &padded)?;
            }
            at = run.end;
        }
        let used = core::mem::take(&mut self.bitmap_span);
        self.bitmap_dirty[used].fill(0);
        Ok(())
    }

    /// Write one cluster of a folder.
    pub(super) fn write_entries(&mut self, cluster: u32, data: &[u8]) -> Result<(), FsError> {
        self.validate_cluster(cluster, "write_entries")?;
        self.store_tables()?;
        let next = passes::next(self.device_id as u8);
        self.new_dirs.retain(|_, pass| *pass >= next);
        // Nothing leads to a new folder yet. Its entry in the parent follows
        // later, and must find these entries there.
        let when = self.entries_when(cluster);
        let size = self.cluster_size() as usize;
        let data = data.get(..size).ok_or(FsError::IoError)?;
        let lba = self.cluster_to_lba(cluster)?;
        #[cfg(target_arch = "x86_64")]
        let done = crate::drivers::storage::write_entries_on_disk(
            self.device_id as u8, lba, self.sectors_per_cluster(), data, when,
        );
        #[cfg(target_arch = "aarch64")]
        let done = { let _ = when; disk_write_sectors(self.device_id, lba, self.sectors_per_cluster(), data) };
        if !done {
            return Err(FsError::IoError);
        }
        unsafe { &mut *self.cluster_cache.get() }.insert(cluster, data);
        Ok(())
    }

    /// Call before the first write to the cluster of a folder that has no
    /// entry yet.
    pub(super) fn note_new_dir(&mut self, cluster: u32) {
        self.new_dirs.insert(cluster, passes::next(self.device_id as u8));
    }

    pub(super) fn chain_count(&self, start: u32, contiguous: bool, size: u64) -> u32 {
        if contiguous {
            return size.div_ceil(self.cluster_size() as u64) as u32;
        }
        let mut count = 1;
        let mut at = start;
        while let Some(next) = self.next_cluster(at).filter(|_| count < self.cluster_count) {
            at = next;
            count += 1;
        }
        count
    }

    /// Returns how many of the clusters were in use.
    fn clear_chain(&mut self, start: u32, contiguous: bool, count: u32) -> u32 {
        let mut cleared = 0;
        let mut at = start;
        for _ in 0..count {
            let next = if contiguous { Some(at + 1) } else { self.next_cluster(at) };
            if !contiguous && self.write_fat_entry(at, EXFAT_FREE).is_err() { break; }
            if self.clear_cluster(at - 2) {
                cleared += 1;
                #[cfg(target_arch = "x86_64")]
                if let Ok(lba) = self.cluster_to_lba(at) {
                    crate::drivers::storage::live::discard(self.device_id as u8, lba, self.sectors_per_cluster());
                }
            }
            match next {
                Some(next) => at = next,
                None => break,
            }
        }
        cleared
    }

    /// These clusters count as free from now on, but are given out only when
    /// the medium has the changed entry.
    pub(super) fn free_when_forgotten(&mut self, start: u32, contiguous: bool, size: u64) {
        self.forget_growth(start);
        let count = self.chain_count(start, contiguous, size);
        let pass = passes::next(self.device_id as u8);
        self.freed.push_back(Freed { start, contiguous, count, pass });
        self.set_free_clusters(self.free_clusters.saturating_add(count).min(self.cluster_count));
    }

    /// Free what no entry on the medium refers to any more.
    pub(super) fn release_freed(&mut self) {
        let disk = self.device_id as u8;
        // First, because they can lie in a folder that is freed below.
        self.clear_rests();
        while self.freed.front().is_some_and(|freed| passes::durable(disk, freed.pass)) {
            let Some(freed) = self.freed.pop_front() else { return };
            let cleared = self.clear_chain(freed.start, freed.contiguous, freed.count);
            // Clusters that were free already have been counted twice.
            self.set_free_clusters(self.free_clusters.saturating_sub(freed.count - cleared));
            self.metadata_dirty = true;
        }
    }

    pub(crate) fn has_freed(&self) -> bool {
        !self.freed.is_empty() || !self.rests.is_empty()
    }

    /// Flush until deleted files give their clusters back. False if there are
    /// none, or if the disk fails.
    pub(crate) fn make_room(&mut self) -> bool {
        let before = self.freed.len();
        if !self.has_freed() {
            return false;
        }
        let disk = self.device_id as u8;
        if self.store_tables().is_err()
            || !crate::fs::blockcache::writeback_flush_checked(disk).1
            || !crate::fs::blockcache::order::barrier(disk)
        {
            return false;
        }
        self.release_freed();
        self.freed.len() < before
    }

    /// Nothing waits for the medium any more. For the end of a volume.
    pub(crate) fn finish(&mut self) -> Result<(), FsError> {
        if self.has_growth() {
            self.link_barrier()?;
        }
        // The change of a file, the entry of its version, the end of the record,
        // and many of them need several rounds. What is left is for the next mount.
        for _ in 0..24 {
            if !self.versions_unsettled() { break; }
            self.hurry_versions();
            self.link_barrier()?;
        }
        self.make_room();
        self.flush_metadata()
    }
}

/// Tests place entry sets as other systems do, also across two sectors.
#[cfg(feature = "kunit")]
pub(super) static ACROSS_SECTORS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub(super) fn test_across_sectors() -> bool {
    #[cfg(feature = "kunit")]
    return ACROSS_SECTORS.load(core::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "kunit"))]
    false
}
