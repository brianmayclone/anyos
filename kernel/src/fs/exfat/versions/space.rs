// SPDX-License-Identifier: MIT
//! Recover version space under the existing volume lock. No VFS entry and
//! no cluster allocation for the store while reclaiming.
use super::{ExFatFs, FsError};

const BATCH_BYTES: u64 = 256 << 20;
/// Versions that a writer removes for later ones. Each is a change of a folder.
const BATCH: u32 = 1024;

impl ExFatFs {
    /// Keep the common case independent of the version index. Use u64 here
    /// because truncate can request more clusters than fit in a u32.
    #[inline]
    pub(in crate::fs::exfat) fn ensure_free(&mut self, needed: u64) -> Result<(), FsError> {
        if needed <= u64::from(self.free_clusters) {
            return Ok(());
        }
        if self.versions.busy || needed > self.free_or_versions() {
            return Err(FsError::NoSpace);
        }
        self.versions.busy = true;
        let result = self.reclaim_versions(needed);
        self.versions.busy = false;
        result
    }

    /// Before a write up to `end`, all or nothing: one that cannot fit must not
    /// cost versions.
    pub(in crate::fs::exfat) fn ensure_write(&mut self, first: u32, size: u64, end: u64) -> Result<(), FsError> {
        let cluster = u64::from(self.cluster_size());
        let wanted = end.div_ceil(cluster);
        if wanted.saturating_sub(size.div_ceil(cluster)) <= u64::from(self.free_clusters) {
            return Ok(());
        }
        // Some can have been allocated in advance.
        let there = if first < 2 { 0 } else { self.chain_count(first, false, size) };
        self.ensure_free(wanted.saturating_sub(u64::from(there)))
    }

    #[cold]
    fn reclaim_versions(&mut self, needed: u64) -> Result<(), FsError> {
        let batch = BATCH_BYTES.div_ceil(u64::from(self.cluster_size()));
        while u64::from(self.free_clusters) < needed {
            let target = needed.max(u64::from(self.free_clusters) + batch);
            let before = self.free_clusters;
            let mut removed = 0;
            while u64::from(self.free_clusters) < if removed < BATCH { target } else { needed } {
                if !self.reclaim_oldest()? {
                    break;
                }
                removed += 1;
            }
            if self.free_clusters == before {
                return Err(FsError::NoSpace);
            }
            // free_when_forgotten credits space immediately. Only the ordered
            // writeback and barrier let release_freed clear the bitmap.
            if !self.make_room() {
                return Err(FsError::IoError);
            }
        }
        Ok(())
    }
}

/// What stays really free: 3 %, in whole clusters. A fast writer takes hundreds
/// of megabytes until the next pass of the writeback has given more back, and
/// would have to wait for that pass.
fn reserve_clusters(total: u32, cluster_size: u32) -> u32 {
    let size = u64::from(cluster_size);
    let bytes = (u64::from(total) * size)
        .saturating_mul(3)
        .div_ceil(100)
        .clamp(64 << 20, 4 << 30);
    bytes.div_ceil(size).min(u64::from(total)) as u32
}

impl ExFatFs {
    fn reclaim_oldest(&mut self) -> Result<bool, FsError> {
        let Some(id) = self.versions.index.oldest() else {
            return Ok(false);
        };
        let previous = self.free_clusters;
        self.remove_version(id);
        // Failed directory or record I/O must not cost more histories.
        if self.free_clusters == previous {
            return Err(FsError::IoError);
        }
        Ok(true)
    }

    /// Called only by periodic writeback, under the volume lock. Bound the
    /// number of directory edits and use the daemon's regular pass and flush.
    /// Pending removals already count towards the target. Their bitmap bits
    /// stay set until release_freed observes a durable pass. Returns whether
    /// some were removed: then the disk is short of space, and should not wait
    /// for the next regular flush of the drive.
    pub(crate) fn replenish_version_reserve(&mut self) -> bool {
        const STEPS: usize = 64;
        // Also when no new ones are made: those that exist still give way.
        if self.versions.busy || self.versions.clusters() == 0 {
            return false;
        }
        let target = reserve_clusters(self.cluster_count, self.cluster_size());
        let before = self.free_clusters;
        self.versions.busy = true;
        for _ in 0..STEPS {
            if self.free_clusters >= target || !matches!(self.reclaim_oldest(), Ok(true)) {
                break;
            }
        }
        self.versions.busy = false;
        self.free_clusters > before
    }
}

#[cfg(test)]
#[test]
fn reserve_limits_and_rounding() {
    const MIB: u32 = 1 << 20;
    assert_eq!(reserve_clusters(256, 4096), 256);
    assert_eq!(reserve_clusters(1024, MIB), 64);
    assert_eq!(reserve_clusters(10_000, MIB), 300);
    assert_eq!(reserve_clusters(10_001, MIB), 301);
    assert_eq!(reserve_clusters(300_000, MIB), 4096);
    assert_eq!(reserve_clusters(u32::MAX, 512), 8 << 20);
}
