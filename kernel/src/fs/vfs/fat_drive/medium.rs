// SPDX-License-Identifier: MIT
//! FAT data access and synchronization for one mounted storage registration.
use super::{BlockDevice, Drive, FsError, Medium};

#[derive(Clone, Copy)]
pub(crate) struct Disk {
    #[cfg(target_arch = "x86_64")]
    attachment: crate::drivers::storage::Attachment,
    pub(super) disk: u8,
    start: u32,
}

impl Disk {
    pub(super) fn current(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        return self.attachment.current();
        #[cfg(target_arch = "aarch64")]
        true
    }

    fn flush(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        return self.attachment.flush();
        #[cfg(target_arch = "aarch64")]
        crate::fs::blockcache::order::barrier(self.disk)
    }
}

impl Medium for Disk {
    fn read(&self, sector: u32, buf: &mut [u8]) -> bool {
        let count = (buf.len() / 512) as u32;
        // `mount` has checked that the whole volume has 32-bit sectors.
        self.current()
            && crate::drivers::storage::read_sectors_on_disk(
                self.disk,
                self.start + sector,
                count,
                buf,
            )
    }
    fn write(&self, sector: u32, buf: &[u8]) -> bool {
        self.current()
            && crate::drivers::storage::write_sectors_on_disk(
                self.disk,
                self.start + sector,
                (buf.len() / 512) as u32,
                buf,
            )
    }
}

/// Bind a resolved public device to its current storage registration.
pub(super) fn resolve(device: &BlockDevice) -> Result<Disk, FsError> {
    device
        .start_lba
        .checked_add(device.size_sectors)
        .filter(|end| *end <= u32::MAX as u64)
        .ok_or(FsError::NotSupported)?;
    let disk = Disk {
        disk: device.disk_id,
        start: device.start_lba as u32,
        #[cfg(target_arch = "x86_64")]
        attachment: crate::drivers::storage::Attachment::capture(device.disk_id),
    };
    // The path was resolved before capture. An unplug retires the public
    // device ID even if the same disk number is already in use again.
    let live = crate::drivers::storage::blockdev::get_device(device.id).ok_or(FsError::IoError)?;
    if (live.disk_id, live.start_lba, live.size_sectors)
        != (device.disk_id, device.start_lba, device.size_sectors)
    {
        return Err(FsError::IoError);
    }
    Ok(disk)
}

/// Everything written so far is on the medium.
pub(crate) fn settle(drive: &Drive) -> Result<(), FsError> {
    let disk = {
        let mut volume = drive.lock();
        let disk = *volume.medium();
        if !disk.current() {
            return Err(FsError::IoError);
        }
        volume.close()?;
        disk
    };
    // A device flush cannot recover sectors that failed to leave the cache.
    if !disk.current()
        || !crate::fs::blockcache::writeback_flush_checked(disk.disk).1
        || !disk.flush()
    {
        return Err(FsError::IoError);
    }
    Ok(())
}
