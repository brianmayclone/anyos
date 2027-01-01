//! Writes when every place of the cache holds something that is not on a disk
//! yet, also of other disks. Nothing of it gives way: an entry of a folder
//! must not overtake what it refers to, and only who writes can be told that a
//! disk fails.
use super::{flush_pass, order::{self, When}, write_back_as};
use crate::drivers::storage::{ordered_direct_write, write_sectors_direct_on_disk};
use alloc::vec::Vec;

/// Through the cache if it has room. False if the disk fails.
pub(crate) fn write(disk: u8, lba: u32, count: u32, data: &[u8], when: When) -> bool {
    let mut left = write_back_as(disk, lba, count, data, when);
    if left.is_empty() {
        return true;
    }
    let sector = |at: u32| &data[at as usize * 512..][..512];
    if order::is_late(disk, when) {
        // What these entries refer to comes first. That also makes room,
        // unless everything belongs to other disks.
        if !flush_pass(disk, false).1 {
            return false;
        }
        left = left.into_iter().filter(|&at| !write_back_as(disk, lba + at, 1, sector(at), when).is_empty()).collect::<Vec<_>>();
        if left.is_empty() {
            return true;
        }
        if !order::barrier(disk) {
            return false;
        }
    }
    left.into_iter().all(|at| {
        ordered_direct_write(disk, lba + at, 1, || write_sectors_direct_on_disk(disk, lba + at, 1, sector(at)))
    })
}

#[cfg(feature = "kunit")]
mod test {
    use super::*;
    use crate::{drivers::storage::{self, blockdev}, fs::blockcache, sync::spinlock::Spinlock};
    use core::sync::atomic::{AtomicBool, Ordering};

    const DISK: u8 = 28;
    const OTHER: u8 = 27;
    static BROKEN: AtomicBool = AtomicBool::new(false);
    /// Sectors that reached a disk, in this order
    static LOG: Spinlock<Vec<(u8, u32, u8)>> = Spinlock::new(Vec::new());

    fn read(_: u8, _: u32, _: u32, out: &mut [u8]) -> bool {
        out.fill(0);
        true
    }

    fn store(disk: u8, lba: u32, count: u32, data: &[u8]) -> bool {
        if disk == DISK && BROKEN.load(Ordering::Acquire) { return false; }
        LOG.lock().extend((0..count).map(|i| (disk, lba + i, data[i as usize * 512])));
        true
    }

    /// Entries of another disk take every place of the cache.
    fn fill() -> u32 {
        (0..).find(|&lba| !write_back_as(OTHER, lba, 1, &[7; 512], When::Late).is_empty()).unwrap_or(0)
    }

    fn of(disk: u8) -> Vec<(u32, u8)> {
        LOG.lock().iter().filter(|(d, ..)| *d == disk).map(|&(_, lba, byte)| (lba, byte)).collect()
    }

    pub(crate) fn run(ctx: &mut crate::kunit::TestContext) {
        if !blockcache::is_ready() { blockcache::init(); }
        for disk in [DISK, OTHER] {
            blockdev::mark_removable(disk);
            storage::register_device_io(disk, read, store);
        }
        LOG.lock().clear();
        let put = |lba, byte, when| storage::write_entries_on_disk(DISK, lba, 1, &[byte; 512], when);

        // What the system has to write would give places free meanwhile.
        blockcache::writeback_flush(0);
        // The place of this one is not given to anybody.
        ctx.expect_true(put(5, 1, When::WithLate), "a record has a place");
        let many = fill();
        ctx.expect_true(many > 1000, "the other disk fills the cache");
        ctx.expect_true(of(DISK).is_empty() && of(OTHER).is_empty(), "a full cache writes nothing by itself");

        BROKEN.store(true, Ordering::Release);
        ctx.expect_true(!put(6, 2, When::WithLate), "who writes a record learns that the disk fails");
        ctx.expect_true(!put(7, 3, When::First), "who writes data learns it too");
        ctx.expect_true(!put(8, 4, When::Late), "no entry without the record before it");
        BROKEN.store(false, Ordering::Release);
        ctx.expect_true(of(DISK).is_empty(), "nothing overtakes what failed");

        ctx.expect_true(put(8, 4, When::Late), "an entry");
        ctx.expect_true(of(DISK) == [(5, 1)], "the record is there before the entry");
        ctx.expect_true(blockcache::writeback_flush_checked(DISK).1, "a pass");
        ctx.expect_true(of(DISK) == [(5, 1), (8, 4)], "then the entry");

        // Not a single place for this disk
        fill();
        ctx.expect_true(put(9, 5, When::WithLate) && put(10, 6, When::Late), "both are written without a place");
        ctx.expect_true(blockcache::writeback_flush_checked(DISK).1
            && of(DISK) == [(5, 1), (8, 4), (9, 5), (10, 6)], "in this order");

        ctx.expect_true(of(OTHER).is_empty() && blockcache::writeback_flush_checked(OTHER).1, "the other disk had to wait");
        let mut others = of(OTHER);
        others.sort_unstable();
        others.dedup();
        ctx.expect_true(others.len() as u32 >= many && others.iter().all(|&(_, byte)| byte == 7), "and lost nothing");
        for disk in [DISK, OTHER] { storage::unregister_device_io(disk); }
        *LOG.lock() = Vec::new();
    }
}
#[cfg(feature = "kunit")]
pub(crate) use test::run as test;
