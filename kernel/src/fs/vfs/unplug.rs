//! Many people pull a stick out right after a file was copied. A program does
//! not wait for the medium when it closes a file, so the daemon begins with
//! the disks of closed files, once a second, and brings them to the medium.
use super::*;

static CLOSED: AtomicU32 = AtomicU32::new(0);

pub(super) fn closed(disk: u8) {
    if disk < 32 { CLOSED.fetch_or(1 << disk, Ordering::AcqRel); }
}

pub(super) fn put_away() {
    let disks = CLOSED.swap(0, Ordering::AcqRel);
    if disks == 0 { return; }
    let drivers: Vec<_> = {
        let vfs = vfs_lock();
        let Some(state) = vfs.as_ref() else { return };
        // The disk of the system stays, and has its turn with all others.
        let system = state.exfat_fs.as_ref().map(|driver| driver.disk);
        state.mounted_exfat.iter().map(|(_, driver)| driver)
            .filter(|driver| driver.disk < 32 && disks & 1 << driver.disk != 0 && Some(driver.disk) != system)
            .cloned().collect()
    };
    for driver in drivers {
        let _ = driver.lock_inner().flush_metadata();
        flush_blockcache_for_disks(&[driver.disk]);
        flush_hardware_for_disks(&[driver.disk]);
    }
}
