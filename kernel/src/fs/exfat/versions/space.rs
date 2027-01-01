// SPDX-License-Identifier: MIT
//! Recover version space under the existing volume lock. No VFS entry and
//! no cluster allocation for the store while reclaiming.
use super::{ExFatFs, FsError};

const BATCH_BYTES: u64 = 256 << 20;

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

    #[cold]
    fn reclaim_versions(&mut self, needed: u64) -> Result<(), FsError> {
        let batch = BATCH_BYTES.div_ceil(u64::from(self.cluster_size()));
        while u64::from(self.free_clusters) < needed {
            let target = needed.max(u64::from(self.free_clusters) + batch);
            let before = self.free_clusters;
            while u64::from(self.free_clusters) < target {
                let Some(id) = self.versions.index.oldest() else {
                    break;
                };
                let previous = self.free_clusters;
                self.remove_version(id);
                // Failed directory or record I/O must not cost more histories.
                if self.free_clusters == previous {
                    return Err(FsError::IoError);
                }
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
