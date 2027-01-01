//! Preallocated exFAT swap. The stream reserves its entire DataLength but
//! ValidDataLength stays zero, including across reboot. Only the pager owns
//! the physical extent map. Its slot bitmap is deliberately volatile.

use super::*;

pub(crate) struct SwapExtent {
    driver: Arc<ExFatFsDriver>,
    first: u32,
    runs: Vec<SwapRun>,
    disk: u8,
}

struct SwapRun {
    start_sector: u32,
    lba: u32,
    sectors: u32,
}

impl SwapRun {
    // All slots and clusters are sector aligned. A single 4 KiB page can
    // straddle multiple physical extents on a fragmented volume.
    fn transfer(
        runs: &[Self],
        offset: u64,
        bytes: usize,
        mut io: impl FnMut(u32, u32, core::ops::Range<usize>) -> bool,
    ) -> Result<usize, FsError> {
        if offset % 512 != 0 || bytes == 0 || bytes % 512 != 0 {
            return Err(FsError::InvalidPath);
        }
        let mut sector = u32::try_from(offset / 512).map_err(|_| FsError::IoError)?;
        let mut done = 0;
        let idx = runs.partition_point(|r| r.start_sector <= sector);
        for run in &runs[idx.saturating_sub(1)..] {
            let at = sector
                .checked_sub(run.start_sector)
                .ok_or(FsError::IoError)?;
            if at >= run.sectors {
                return Err(FsError::IoError);
            }
            let n = (run.sectors - at).min(((bytes - done) / 512) as u32);
            let end = done + n as usize * 512;
            if !io(run.lba + at, n, done..end) {
                return Err(FsError::IoError);
            }
            if end == bytes {
                return Ok(bytes);
            }
            sector += n;
            done = end;
        }
        Err(FsError::IoError)
    }
}

impl SwapExtent {
    pub(crate) fn read_page(&self, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let disk = self.disk;
        SwapRun::transfer(&self.runs, offset, buf.len(), |lba, count, range| {
            #[cfg(target_arch = "x86_64")]
            return crate::drivers::storage::read_swap_sectors(disk, lba, count, &mut buf[range]);
            #[cfg(target_arch = "aarch64")]
            return disk_read_sectors(disk as u32, lba, count, &mut buf[range]);
        })
    }

    pub(crate) fn write_page(&self, offset: u64, buf: &[u8]) -> Result<usize, FsError> {
        let disk = self.disk;
        SwapRun::transfer(&self.runs, offset, buf.len(), |lba, count, range| {
            #[cfg(target_arch = "x86_64")]
            {
                let ok = crate::drivers::storage::write_sectors_direct_on_disk(
                    disk,
                    lba,
                    count,
                    &buf[range],
                );
                crate::fs::blockcache::invalidate(disk, lba, count);
                ok
            }
            #[cfg(target_arch = "aarch64")]
            disk_write_sectors(disk as u32, lba, count, &buf[range])
        })
    }
}

impl Drop for SwapExtent {
    fn drop(&mut self) {
        self.driver.lock_inner().pinned_swap.remove(&self.first);
    }
}

const SWAP_MODE: u16 = 0x300; // anyOS owner read + modify
const ATTR_SYSTEM: u16 = 0x0004;

impl ExFatFs {
    /// Mark a system stream as all-zero on the ordinary file API. This is
    /// also applied to entries loaded afresh from disk before swap activation.
    pub(super) fn note_swap_stream(&self, found: &FoundEntry) {
        if found.unwritten {
            self.unwritten
                .borrow_mut()
                .insert(found.first_cluster, found.data_length);
        }
    }

    pub(crate) fn is_unwritten(&self, first: u32) -> bool {
        self.unwritten.borrow().contains_key(&first)
    }

    // Prefer a NoFatChain extent. For fragmented volumes use the regular
    // FAT allocator and validate all links before publishing the entry.
    fn alloc_swap_clusters(&mut self, n: u32) -> Result<(u32, bool), FsError> {
        self.make_room();
        if let Some(base) = self.find_free_run_idx(n) {
            if (base..base + n).all(|idx| self.fat_entry_is_free_idx(idx)) {
                // find_free_run_idx verified every bit under this mutex.
                // Publish the free-count mirror only once per reservation.
                for idx in base..base + n {
                    self.bitmap[idx as usize / 8] |= 1 << (idx % 8);
                }
                for sector in (base / 4096)..=((base + n - 1) / 4096) {
                    self.mark_bitmap_dirty(sector as usize * 512);
                }
                self.set_free_clusters(self.free_clusters - n);
                self.alloc_hint = (base + n) % self.cluster_count;
                self.metadata_dirty = true;
                return Ok((base + 2, true));
            }
        }
        Ok((self.alloc_clusters(n)?, false))
    }

    fn swap_plan(&self, first: u32, contiguous: bool, bytes: u64) -> Result<Vec<SwapRun>, FsError> {
        let clusters = bytes.div_ceil(self.cluster_size() as u64);
        if clusters == 0 || clusters > self.cluster_count as u64 {
            return Err(FsError::IoError);
        }
        let spc = self.sectors_per_cluster();
        let sectors = spc.checked_mul(clusters as u32).ok_or(FsError::IoError)?;
        let mut runs: Vec<SwapRun> = Vec::new();
        if contiguous {
            let last = first
                .checked_add(clusters as u32 - 1)
                .ok_or(FsError::IoError)?;
            self.validate_cluster(first, "swap start")?;
            self.validate_cluster(last, "swap end")?;
            if (last - 2) as usize / 8 >= self.bitmap.len()
                || (first..=last).any(|c| self.is_cluster_free_idx(c - 2))
            {
                return Err(FsError::IoError);
            }
            let lba = self.cluster_to_lba(first)?;
            lba.checked_add(sectors).ok_or(FsError::IoError)?;
            runs.push(SwapRun {
                start_sector: 0,
                lba,
                sectors,
            });
            return Ok(runs);
        }
        let mut cluster = first;
        for i in 0..clusters as u32 {
            self.validate_cluster(cluster, "swap extent")?;
            if (cluster - 2) as usize / 8 >= self.bitmap.len()
                || self.is_cluster_free_idx(cluster - 2)
            {
                return Err(FsError::IoError);
            }
            let lba = self.cluster_to_lba(cluster)?;
            lba.checked_add(spc).ok_or(FsError::IoError)?;
            match runs.last_mut() {
                Some(run) if run.lba.checked_add(run.sectors) == Some(lba) => run.sectors += spc,
                _ => {
                    runs.try_reserve(1).map_err(|_| FsError::NoSpace)?;
                    runs.push(SwapRun {
                        start_sector: i * spc,
                        lba,
                        sectors: spc,
                    });
                }
            }
            // Require a genuine EOC at the declared length. next_cluster()
            // also returns None for a free or broken FAT link.
            if i + 1 == clusters as u32 {
                let off = cluster as usize * 4;
                let entry = self.fat_cache.get(off..off + 4).ok_or(FsError::IoError)?;
                if u32::from_le_bytes(entry.try_into().unwrap()) < 0xfffffff8 {
                    return Err(FsError::IoError);
                }
            } else {
                cluster = self.next_cluster(cluster).ok_or(FsError::IoError)?;
            }
        }
        Ok(runs)
    }

    fn sync_swap_metadata(&mut self) -> Result<(), FsError> {
        if self.has_growth() {
            self.link_barrier()?;
        }
        if self.metadata_dirty {
            self.flush_metadata()?;
        }
        #[cfg(target_arch = "x86_64")]
        {
            let disk = self.device_id as u8;
            if !crate::fs::blockcache::writeback_flush_checked(disk).1
                || !crate::drivers::storage::flush_disk_checked(disk)
            {
                return Err(FsError::IoError);
            }
        }
        Ok(())
    }

    /// The caller excludes existing open descriptors for this file, holds
    /// the driver mutex, and has checked the sysadmin privilege.
    pub(crate) fn reserve_swap(
        &mut self,
        driver: Arc<ExFatFsDriver>,
        parent: u32,
        name: &str,
        bytes: u64,
    ) -> Result<SwapExtent, FsError> {
        let mut cur = parent;
        let mut buf = vec![0; self.cluster_size() as usize];
        let found = loop {
            self.read_cluster(cur, &mut buf)?;
            if let Some(entry) = self.find_entry_in_buf(&buf, name) {
                break entry;
            }
            cur = self.next_cluster(cur).ok_or(FsError::NotFound)?;
        };
        let off = found.file_entry_offset;
        let checksum = Self::entry_set_checksum(&buf[off..], 1 + found.secondary_count as usize);
        if buf[off + 2..off + 4] != checksum.to_le_bytes() {
            return Err(FsError::IoError);
        }
        if found.attributes & (ATTR_DIRECTORY | ATTR_SYMLINK) != 0
            || found.uid != 0
            || self.pinned_swap.contains(&found.first_cluster)
        {
            return Err(FsError::PermissionDenied);
        }
        let count = bytes.div_ceil(self.cluster_size() as u64);
        if count == 0 || count > self.cluster_count as u64 {
            return Err(FsError::NoSpace);
        }
        let replace = found.data_length != bytes;
        if replace && found.first_cluster >= 2 {
            // Validate the old allocation before eventually freeing it.
            self.swap_plan(found.first_cluster, found.contiguous, found.data_length)?;
        }
        let (first, contiguous) = if replace {
            self.alloc_swap_clusters(count as u32)?
        } else {
            (found.first_cluster, found.contiguous)
        };
        // Order reservation -> stream publication -> release old chain.
        // Before attempting the directory write we can safely roll back
        // new clusters. After that, even a failed write may have landed.
        let publish = replace || !found.unwritten || found.mode != SWAP_MODE || found.gid != 0;
        let runs = self.swap_plan(first, contiguous, bytes).and_then(|runs| {
            if publish {
                self.sync_swap_metadata()?;
            }
            Ok(runs)
        });
        let runs = match runs {
            Ok(runs) => runs,
            Err(e) => {
                if replace {
                    self.free_chain(first, contiguous, bytes)?;
                }
                return Err(e);
            }
        };
        if publish {
            let s = off + 32;
            let attributes = found.attributes | ATTR_SYSTEM;
            buf[off + 4..off + 6].copy_from_slice(&attributes.to_le_bytes());
            buf[off + 6..off + 10].fill(0);
            buf[off + 10..off + 12].copy_from_slice(&SWAP_MODE.to_le_bytes());
            buf[s + 1] = 1 | if contiguous { FLAG_CONTIGUOUS } else { 0 };
            buf[s + 8..s + 16].fill(0);
            buf[s + 20..s + 24].copy_from_slice(&first.to_le_bytes());
            buf[s + 24..s + 32].copy_from_slice(&bytes.to_le_bytes());
            let sum = Self::entry_set_checksum(&buf[off..], 1 + found.secondary_count as usize);
            buf[off + 2..off + 4].copy_from_slice(&sum.to_le_bytes());
            self.swap_barrier_pending = true;
            let written = self.write_entries(cur, &buf);
            self.changed(&[parent], written)?;
            self.dir_cache_insert(
                parent,
                name,
                FoundEntry {
                    attributes,
                    first_cluster: first,
                    contiguous,
                    data_length: bytes,
                    unwritten: true,
                    valid_length: 0,
                    uid: 0,
                    gid: 0,
                    mode: SWAP_MODE,
                    ..found
                },
            );
            self.unwritten.get_mut().insert(first, bytes);
            self.sync_swap_metadata()?;
            self.swap_barrier_pending = false;
            if replace && found.first_cluster >= 2 {
                self.free_chain(found.first_cluster, found.contiguous, found.data_length)?;
                self.sync_swap_metadata()?;
            }
        }
        if self.swap_barrier_pending {
            // A previous activation in this boot may have failed after
            // updating a cached directory entry but before its barrier.
            self.sync_swap_metadata()?;
            self.swap_barrier_pending = false;
        }
        self.unwritten.get_mut().insert(first, bytes);
        self.pinned_swap.insert(first);
        Ok(SwapExtent {
            driver,
            first,
            runs,
            disk: self.device_id as u8,
        })
    }
}

/// Fully uninitialized system streams are private scratch space. A normal
/// reader sees zeros for every byte, even after an unclean reboot.
pub(super) fn unwritten_stream(attributes: u16, len: u64, stream: &[u8]) -> bool {
    attributes & (ATTR_SYSTEM | ATTR_DIRECTORY | ATTR_SYMLINK) == ATTR_SYSTEM
        && len != 0
        && stream[8..16] == [0; 8]
}

#[cfg(feature = "kunit")]
pub(crate) fn test_zero_stream(ctx: &mut crate::kunit::TestContext) {
    let mut entry = ExFatFs::build_entry_set("swap", ATTR_SYSTEM, 3, 4096, true, 0, 0, SWAP_MODE);
    ctx.expect_false(
        unwritten_stream(ATTR_SYSTEM, 4096, &entry[32..]),
        "ordinary valid data",
    );
    entry[40..48].fill(0);
    ctx.expect_true(
        unwritten_stream(ATTR_SYSTEM, 4096, &entry[32..]),
        "private on remount",
    );
    let plan = ExFatReadPlan {
        zero_filled: true,
        valid: u64::MAX,
        file_size: 4096,
        base_offset: 0,
        disk_id: 0,
        hint_offset: 0,
        hint_cluster: 0,
        runs: Default::default(),
    };
    let mut buf = [0xaa; 8];
    ctx.expect_eq(
        plan.execute_range(4092, &mut buf).ok(),
        Some(4),
        "short tail",
    );
    ctx.expect_eq(
        buf,
        [0, 0, 0, 0, 0xaa, 0xaa, 0xaa, 0xaa],
        "zeros only to EOF",
    );
    ctx.expect_eq(plan.execute_range(4096, &mut buf).ok(), Some(0), "EOF");
    ctx.expect_true(
        plan.execute_write_range(0, &[1; 512]).is_err(),
        "regular writes denied",
    );
}

#[cfg(feature = "kunit")]
pub(crate) fn test_split_page(ctx: &mut crate::kunit::TestContext) {
    // One 4 KiB page over three fragmented 1 KiB cluster runs. A failed
    // middle write must not continue to the last run or publish the slot.
    let runs = [
        SwapRun {
            start_sector: 0,
            lba: 90,
            sectors: 10,
        },
        SwapRun {
            start_sector: 10,
            lba: 12,
            sectors: 2,
        },
        SwapRun {
            start_sector: 12,
            lba: 44,
            sectors: 4,
        },
    ];
    let mut pieces = Vec::new();
    let result = SwapRun::transfer(&runs, 4096, 4096, |lba, count, range| {
        pieces.push((lba, count, range));
        true
    });
    ctx.expect_eq(result.ok(), Some(4096), "complete page");
    ctx.expect_eq(
        pieces,
        vec![(98, 2, 0..1024), (12, 2, 1024..2048), (44, 4, 2048..4096)],
        "fragment order and byte boundaries",
    );
    let mut calls = 0;
    let result = SwapRun::transfer(&runs, 4096, 4096, |_, _, _| {
        calls += 1;
        calls != 2
    });
    ctx.expect_true(result.is_err(), "short transfer reported");
    ctx.expect_eq(calls, 2, "stopped at failed extent");
    ctx.expect_true(
        SwapRun::transfer(&runs, 8192, 4096, |_, _, _| true).is_err(),
        "no transfer after extent end",
    );
}
