// SPDX-License-Identifier: MIT
//! FAT fixture for removable.rs. The medium and settle code are from the kernel.
use super::*;

#[path = "../../kernel/src/fs/vfs/fat_drive/medium.rs"]
mod medium;

#[derive(Clone, Copy)]
pub(crate) struct BlockDevice {
    id: u8,
    disk_id: u8,
    start_lba: u64,
    size_sectors: u64,
}
const PART: BlockDevice = BlockDevice {
    id: 21,
    disk_id: 12,
    start_lba: 64,
    size_sectors: 8192,
};

pub(crate) fn get_device(id: u8) -> Option<BlockDevice> {
    (id == PART.id).then_some(PART)
}

trait Medium {
    fn read(&self, sector: u32, buf: &mut [u8]) -> bool;
    fn write(&self, sector: u32, buf: &[u8]) -> bool;
}

#[derive(Debug, PartialEq)]
pub(crate) enum FsError {
    IoError,
    NotSupported,
}

thread_local! {
    static TRANSFERS: Cell<u32> = const { Cell::new(0) };
    static WRITES: Cell<u32> = const { Cell::new(0) };
    static CLOSES: Cell<u32> = const { Cell::new(0) };
    static LOCKED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct Drive(medium::Disk);
struct Guard(medium::Disk);

impl Drive {
    fn lock(&self) -> Guard {
        assert!(!LOCKED.replace(true));
        Guard(self.0)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        LOCKED.set(false);
    }
}
impl Guard {
    fn medium(&self) -> &medium::Disk {
        &self.0
    }
    fn close(&mut self) -> Result<(), FsError> {
        CLOSES.set(CLOSES.get() + 1);
        replace("close");
        if SWITCH.get() == "close error" {
            return Err(FsError::IoError);
        }
        Ok(())
    }
}

pub(crate) fn read_sectors_on_disk(disk: u8, sector: u32, count: u32, buf: &mut [u8]) -> bool {
    assert_eq!((disk, sector, count, buf.len()), (12, 67, 1, 512));
    TRANSFERS.set(TRANSFERS.get() + 1);
    true
}

pub(crate) fn write_sectors_on_disk(disk: u8, sector: u32, count: u32, buf: &[u8]) -> bool {
    assert_eq!((disk, sector, count, buf.len()), (12, 71, 2, 1024));
    TRANSFERS.set(TRANSFERS.get() + 1);
    true
}

pub(crate) fn writeback_flush_checked(disk: u8) -> (u32, bool) {
    assert!(!LOCKED.get());
    assert_eq!(disk, PART.disk_id);
    WRITES.set(WRITES.get() + 1);
    replace("writeback");
    (0, SWITCH.get() != "writeback error")
}

#[test]
fn mount_rechecks_public_id_and_range() {
    let _guard = SERIAL.lock().unwrap();
    for stale in [
        BlockDevice { id: 20, ..PART },
        BlockDevice {
            disk_id: 13,
            ..PART
        },
        BlockDevice {
            start_lba: 0,
            ..PART
        },
        BlockDevice {
            size_sectors: 4096,
            ..PART
        },
    ] {
        assert!(matches!(medium::resolve(&stale), Err(FsError::IoError)));
    }
}

#[test]
fn stale_medium_cannot_submit_new_transfers() {
    let _guard = SERIAL.lock().unwrap();
    let disk = medium::resolve(&PART).unwrap();
    assert!(disk.read(3, &mut [0; 512]));
    assert!(disk.write(7, &[0; 1024]));
    assert_eq!(TRANSFERS.get(), 2);
    SWITCH.set("unplug");
    replace("unplug");
    assert!(!disk.read(3, &mut [0; 512]));
    assert!(!disk.write(7, &[0; 1024]));
    assert_eq!(TRANSFERS.get(), 2);
}

#[test]
fn settle_stops_at_the_first_failed_boundary() {
    let _guard = SERIAL.lock().unwrap();
    DEVICE.set(Device {
        reply: Some(true),
        ..DEVICE.get()
    });
    for (phase, closes, writes) in [
        ("before close", 0, 0),
        ("close", 1, 0),
        ("close error", 1, 0),
        ("writeback", 1, 1),
        ("writeback error", 1, 1),
    ] {
        SENT.set(0);
        CONFIRMATIONS.set(0);
        CLOSES.set(0);
        WRITES.set(0);
        let old = Drive(medium::resolve(&PART).unwrap());
        SWITCH.set(phase);
        replace("before close");
        assert_eq!(medium::settle(&old), Err(FsError::IoError), "{phase}");
        assert_eq!(
            (CLOSES.get(), WRITES.get(), SENT.get(), CONFIRMATIONS.get()),
            (closes, writes, 0, 0),
            "{phase}"
        );
        SWITCH.set("");
        assert_eq!(
            medium::settle(&Drive(medium::resolve(&PART).unwrap())),
            Ok(())
        );
        assert_eq!((SENT.get(), CONFIRMATIONS.get()), (1, 1));
    }
}
