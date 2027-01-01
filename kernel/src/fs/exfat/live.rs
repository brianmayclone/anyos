//! The live system keeps changes in memory, on the stick or in a file, see
//! `drivers/storage/live`. Its volume is much larger than what can be stored.
use super::{ExFatFs, FsError};
#[cfg(target_arch = "x86_64")]
use crate::drivers::storage::live;

/// Size and free space in bytes: less than those of the volume.
pub(super) fn stats(disk: u32, total: u64, free: u64) -> (u64, u64) {
    #[cfg(target_arch = "x86_64")]
    return live::stats(disk as u8, total, free);
    #[cfg(not(target_arch = "x86_64"))]
    (total, free)
}

/// Clusters and sectors that the tables have to cover: only what can be stored.
pub(super) fn tables(disk: u32, clusters: u32, fat_length: u32) -> (u32, u32) {
    #[cfg(target_arch = "x86_64")]
    if let Some(limit) = live::cluster_limit(disk as u8).filter(|&limit| limit < clusters) {
        return (limit, (limit + 2).div_ceil(128));
    }
    (clusters, fat_length)
}

/// Fails when another cluster cannot be stored.
pub(super) fn check(disk: u32) -> Result<(), FsError> {
    #[cfg(target_arch = "x86_64")]
    if live::is_exhausted(disk as u8) {
        return Err(FsError::NoSpace);
    }
    Ok(())
}

impl ExFatFs {
    /// Returns (total_bytes, free_bytes) for this filesystem.
    pub fn fs_stats(&self) -> (u64, u64) {
        let cluster_size = 1u64 << (self.bytes_per_sector_shift + self.sectors_per_cluster_shift);
        let total = self.cluster_count as u64 * cluster_size;
        stats(self.device_id, total, self.free_clusters as u64 * cluster_size)
    }
}
