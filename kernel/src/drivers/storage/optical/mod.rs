// SPDX-License-Identifier: MIT
//! Discs in CD, DVD and Blu-ray drives, however the drive is connected:
//! notices when one is put in or taken out, mounts it and opens the tray.
use super::{ahci, atapi};
use crate::drivers::usb::storage as usb;
use crate::fs::{iso9660::Iso9660Fs, vfs};
use crate::ipc::event_bus as bus;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

pub(crate) mod sense;
use sense::Sense;

pub(crate) const MOUNT: &str = "/mnt/cdrom0";
/// In place of a disk number: the optical drive
pub(crate) const DISC: u32 = 255;
/// A drive that never answers is left alone after this many attempts.
const PATIENCE: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drive {
    /// Disk number, and which of the drives that have had this number
    Usb(u8, u64),
    Sata,
    Ide,
}

/// The answer to a command without data. None if there was no answer.
pub(crate) type Answer = Option<Result<(), [u8; 18]>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Empty,
    Wait,
    Silent,
}

/// Drives that have reported a new disc, also in answer to a read.
static CHANGED: AtomicU64 = AtomicU64::new(0);

/// All drives, also those without a disc.
pub(crate) fn drives() -> Vec<Drive> {
    let mut all: Vec<Drive> = usb::optical_drives().into_iter().map(|(disk, index)| Drive::Usb(disk, index)).collect();
    if ahci::optical::present() {
        all.push(Drive::Sata);
    }
    if atapi::is_present() {
        all.push(Drive::Ide);
    }
    all
}

impl Drive {
    fn bit(self) -> u64 {
        match self {
            Drive::Sata => 1,
            Drive::Ide => 2,
            Drive::Usb(disk, _) => 4 << (disk & 31),
        }
    }

    /// Judge a refusal and remember if it announces a new disc.
    pub(crate) fn heard(self, sense: &[u8; 18]) -> Sense {
        let sense = sense::judge(sense);
        if sense == Sense::Changed {
            CHANGED.fetch_or(self.bit(), Ordering::AcqRel);
        }
        sense
    }

    fn command(self, command: [u8; 6]) -> Answer {
        match self {
            Drive::Usb(disk, index) => usb::disc_command(disk, index, &command),
            Drive::Sata => ahci::optical::command(&command),
            Drive::Ide => atapi::command(&command),
        }
    }

    /// Read blocks of 2048 bytes.
    pub(crate) fn read(self, lba: u32, count: u32, buf: &mut [u8]) -> bool {
        match self {
            Drive::Usb(disk, index) => usb::disc_read(disk, index, lba, count, buf),
            Drive::Sata => ahci::optical::read(lba, count, buf),
            Drive::Ide => atapi::read_sectors(lba, count, buf),
        }
    }

    fn state(self) -> State {
        for _ in 0..4 {
            match self.command([0; 6]) {
                None => return State::Silent,
                Some(Ok(())) => return State::Ready,
                Some(Err(sense)) => match self.heard(&sense) {
                    Sense::Again | Sense::Changed => {}
                    Sense::Empty => return State::Empty,
                    Sense::Wait | Sense::Fail => return State::Wait,
                },
            }
        }
        State::Wait
    }

    fn open(self) -> bool {
        // Firmware may have locked the tray. Not every drive knows the lock.
        let _ = self.command([0x1E, 0, 0, 0, 0, 0]);
        // Return at once instead of after the tray has moved.
        let done = matches!(self.command([0x1B, 1, 0, 0, 2, 0]), Some(Ok(())));
        if !done {
            crate::serial_println!("  Optical drive: the tray did not open");
        }
        done
    }
}

fn announce(event: u32) {
    bus::system_emit(bus::EventData::new(event, DISC, 0, 0, 0));
}

fn gone(drive: Drive) {
    if vfs::release_disc(drive) {
        crate::serial_println!("  Optical drive: disc removed");
        announce(bus::EVT_VOLUME_UNMOUNTED);
    }
}

fn mount(drive: Drive) {
    if let Drive::Usb(disk, index) = drive {
        usb::disc_size(disk, index);
    }
    // The first read is slow. Do it before the file systems are locked, and
    // leave discs without files alone.
    if Iso9660Fs::on_disc(drive).is_ok() && vfs::mount_found(MOUNT, "", 1).is_ok() {
        crate::serial_println!("  Optical drive: disc mounted at {}", MOUNT);
        announce(bus::EVT_VOLUME_MOUNTED);
    }
}

/// Take the disc out of the system and open the tray. Fails while one of its
/// files is open.
pub(crate) fn eject() -> bool {
    let Some(drive) = vfs::disc() else {
        // A disc without files, or an empty drive
        return drives().first().is_some_and(|drive| drive.open());
    };
    for path in vfs::disc_mounts() {
        if vfs::umount_fs(&path).is_err() {
            return false;
        }
        announce(bus::EVT_VOLUME_UNMOUNTED);
    }
    drive.open();
    true
}

struct Known {
    drive: Drive,
    /// This disc was mounted, or could not be. Not again before it changes.
    offered: bool,
    silent: u8,
}

/// Looks at every drive every two seconds, sooner after something has moved.
pub(crate) extern "C" fn worker() {
    let mut known: Vec<Known> = Vec::new();
    loop {
        let mut moved = false;
        let drives = drives();
        known.retain(|k| drives.contains(&k.drive));
        for &drive in &drives {
            if !known.iter().any(|k| k.drive == drive) {
                known.push(Known { drive, offered: false, silent: 0 });
            }
        }
        if let Some(drive) = vfs::disc().filter(|drive| !drives.contains(drive)) {
            gone(drive);
        }
        for k in known.iter_mut().filter(|k| k.silent < PATIENCE) {
            let state = k.drive.state();
            k.silent = if state == State::Silent { k.silent + 1 } else { 0 };
            let changed = CHANGED.fetch_and(!k.drive.bit(), Ordering::AcqRel) & k.drive.bit() != 0;
            if changed || state == State::Empty {
                moved |= k.offered || changed;
                k.offered = false;
                gone(k.drive);
            }
            if state != State::Ready || k.offered {
                continue;
            }
            match vfs::disc() {
                // One disc at a time. This one follows when the other is out.
                Some(other) if other != k.drive => continue,
                Some(_) => {}
                None => mount(k.drive),
            }
            k.offered = true;
        }
        let ticks = crate::arch::x86::pit::TICK_HZ * if moved { 1 } else { 4 } / 2;
        crate::task::scheduler::sleep_until(crate::arch::x86::pit::get_ticks().wrapping_add(ticks));
    }
}
