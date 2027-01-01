//! Starting the system from the installer medium without an installation.
use crate::drivers::storage::blockdev::{self, BlockDevice};
use crate::drivers::storage::live::{self, place, Live, StoreError, Volume};
use crate::fs::iso9660::Iso9660Fs;
use crate::fs::vfs;
use crate::serial_println;
use crate::sync::spinlock::Spinlock;
use alloc::sync::Arc;

/// Where the desktop finds out what happens to changes
const NOTE: &str = "/tmp/.live-changes";
static CHANGES: Spinlock<&str> = Spinlock::new("");

/// Mount the volume on the medium as root. False if there is none, then the
/// installer starts. `stick` is the medium if it is not an optical disc.
pub(super) fn mount(stick: Option<&BlockDevice>, save: bool) -> bool {
    let iso = match stick {
        Some(dev) => Iso9660Fs::new_on_disk(dev.id),
        None => Iso9660Fs::new(),
    };
    let Ok(iso) = iso else { return false };
    let Some(volume) = Volume::find(&iso, stick.map(|dev| dev.disk_id)) else {
        serial_println!("  This medium has no live system");
        return false;
    };
    let volume = Arc::new(volume);
    let (live, changes) = if save {
        match saved(&volume, stick, iso.total_blocks) {
            Ok(live) => (live, "saved"),
            Err(why) => (Live::in_memory(volume), why),
        }
    } else {
        (Live::in_memory(volume), "memory")
    };
    if let Some(dev) = stick {
        blockdev::protect_installer_disk(dev.id);
    }
    let dev = match live::start(live) {
        Ok(dev) => dev,
        Err(e) => {
            serial_println!("  Live system: no disk ({:?})", e);
            return false;
        }
    };
    *CHANGES.lock() = changes;
    vfs::set_root_partition_lba(0);
    vfs::set_root_blockdev_id(dev.id);
    vfs::mount("/", vfs::FsType::ExFat, u32::from(dev.disk_id));
    assert!(vfs::has_root_fs(), "The live system on this medium is damaged");
    serial_println!("  Live system started, changes: {}", changes);
    true
}

/// The system with the changes of earlier sessions, or why it has to do without
fn saved(volume: &Arc<Volume>, stick: Option<&BlockDevice>, iso_blocks: u32) -> Result<Live, &'static str> {
    // The ISO signature identifies a readable source, not a writable stick.
    // Keep optical, internal and uncertain boots in RAM. Never substitute
    // an unrelated disk or recapture a recycled disk number for writes.
    let dev = stick.ok_or("memory")?;
    let disk = volume.source_disk().ok_or("memory")?;
    let current = blockdev::get_device(dev.id).ok_or("memory")?;
    if dev.transport != blockdev::Transport::Usb || current.transport != blockdev::Transport::Usb
        || dev.partition.is_some() || current.partition.is_some()
        || dev.start_lba != 0 || current.start_lba != 0
        || dev.size_sectors == 0 || current.size_sectors != dev.size_sectors
        || current.disk_id != dev.disk_id || disk.current_disk() != Some(dev.disk_id)
        || !blockdev::is_removable(dev.disk_id)
        || crate::drivers::usb::storage::optical_drives().iter().any(|&(id, _)| id == dev.disk_id)
    {
        return Err("memory");
    }
    let extents = place::on_stick(dev)
        .or_else(|| place::prepare_stick(dev, disk, iso_blocks.checked_mul(4)?))
        .ok_or("nowhere")?;
    Live::saved(Arc::clone(volume), disk, extents).map_err(|e| {
        serial_println!("  Live system: saved data cannot be used ({:?})", e);
        match e {
            StoreError::Foreign => "foreign",
            StoreError::TooSmall => "small",
            StoreError::Damaged => "damaged",
            StoreError::Disk => "disk",
        }
    })
}

/// Leave a note for the desktop, in a place that is empty at every start.
pub(super) fn tell() {
    let changes = *CHANGES.lock();
    if changes.is_empty() {
        return;
    }
    let flags = crate::fs::file::FileFlags { create: true, ..crate::fs::file::FileFlags::READ_WRITE };
    let done = vfs::open(NOTE, flags).and_then(|fd| {
        let done = vfs::write(fd, changes.as_bytes());
        vfs::close(fd)?;
        done
    });
    let done = done.and_then(|_| vfs::set_mode(NOTE, crate::fs::permissions::posix::encode(0o644, false)));
    if let Err(e) = done {
        serial_println!("  Live system: {} cannot be written: {:?}", NOTE, e);
    }
}
