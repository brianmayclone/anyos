//! The order in which changes reach a disk.
//!
//! An entry of a folder names clusters, and a computer can lose power at any
//! moment. The content of a file, its chain and the allocation therefore have
//! to be on the medium before the entry that refers to them. Each pass of the
//! writeback first writes everything else, then lets the drive empty its own
//! cache, and writes the entries last.
//!
//! The other way round, clusters of a deleted file must stay as they are until
//! the medium no longer has an entry for them. Passes have numbers for that:
//! a volume remembers the number at the time of a change and waits until that
//! pass is `durable`.
use super::MAX_DISKS;
use core::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum When {
    /// Nothing on the disk depends on when this arrives.
    First,
    /// Before all entries of its pass, and of no use without them. It waits for
    /// that pass, so that many of them are one write.
    WithLate,
    /// After everything that was written before it.
    Late,
    /// `First` as long as the pass with this number has not begun. Used for
    /// folders that are too new to have an entry on the disk.
    LateFrom(u64),
}

/// The number of the next pass.
static NEXT: [AtomicU64; MAX_DISKS] = [const { AtomicU64::new(1) }; MAX_DISKS];
/// All passes before this number are complete.
static WRITTEN: [AtomicU64; MAX_DISKS] = [const { AtomicU64::new(0) }; MAX_DISKS];
/// All passes before this number are on the medium.
static DURABLE: [AtomicU64; MAX_DISKS] = [const { AtomicU64::new(0) }; MAX_DISKS];

/// The pass that takes a change made now.
pub(crate) fn next(disk: u8) -> u64 {
    NEXT.get(disk as usize).map_or(0, |n| n.load(Ordering::Acquire))
}

/// Whether what the pass with this number took is on the medium.
pub(crate) fn durable(disk: u8, number: u64) -> bool {
    // Without the cache every write goes to the disk at once.
    !super::is_ready() || DURABLE.get(disk as usize).is_none_or(|n| n.load(Ordering::Acquire) > number)
}

/// Under the lock of the sector cache, so that a pass takes the change either
/// way it is marked.
pub(super) fn is_late(disk: u8, when: When) -> bool {
    match when {
        When::First | When::WithLate => false,
        When::Late => true,
        When::LateFrom(number) => next(disk) > number,
    }
}

/// A pass took all changes. Under the lock of the sector cache.
pub(super) fn begin(disk: u8) -> u64 {
    NEXT.get(disk as usize).map_or(0, |n| n.fetch_add(1, Ordering::AcqRel))
}

/// The pass wrote everything. Passes of one disk never overlap.
pub(super) fn written(disk: u8, number: u64) {
    if let Some(n) = WRITTEN.get(disk as usize) {
        n.fetch_max(number + 1, Ordering::AcqRel);
    }
}

/// What may become durable with a flush of the drive that begins now.
pub(crate) fn before_flush(disk: u8) -> u64 {
    WRITTEN.get(disk as usize).map_or(0, |n| n.load(Ordering::Acquire))
}

pub(crate) fn after_flush(disk: u8, written: u64) {
    if let Some(n) = DURABLE.get(disk as usize) {
        n.fetch_max(written, Ordering::AcqRel);
    }
}

/// Everything written so far is on the medium when this returns true.
pub(crate) fn barrier(disk: u8) -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::drivers::storage::flush_disk_checked(disk);
    #[cfg(target_arch = "aarch64")]
    {
        let written = before_flush(disk);
        crate::drivers::storage::flush();
        after_flush(disk, written);
        true
    }
}
