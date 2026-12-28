//! Block device abstraction layer.
//!
//! Each block device represents either a whole disk or a single partition.
//! Partition block devices translate relative LBAs to absolute disk LBAs
//! and enforce bounds checking.
//!
//! Device IDs are **stable**: once assigned, an ID never changes or gets
//! reused for a different device during the lifetime of the system.
//! Detach retires the public ID. A partition rescan can restore its own
//! ID only for the same disk, partition number and sector range.

use crate::fs::partition::PartitionType;
use crate::serial_verbose_println;
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

/// Physical connection reported by SYS_DISK_LIST. Zero is also the value
/// supplied by older kernels in the former reserved byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Transport {
    Other = 0,
    Ata = 1,
    Sata = 2,
    Usb = 3,
    Sd = 4,
    Iscsi = 5,
    NvmeTcp = 6,
    Nvme = 7,
    Scsi = 8,
}

/// Block device representing a whole disk or a partition on a disk.
#[derive(Debug, Clone)]
pub struct BlockDevice {
    pub transport: Transport,
    /// Global device ID (stable, never reassigned).
    pub id: u8,
    /// Disk index (0 = primary disk, 1 = secondary, ...).
    pub disk_id: u8,
    /// Partition index on this disk, or None for the whole disk.
    pub partition: Option<u8>,
    /// Partition type (from MBR type byte or GPT type GUID).
    pub part_type: PartitionType,
    /// Absolute start LBA on the physical disk.
    pub start_lba: u64,
    /// Total number of 512-byte sectors in this device/partition.
    pub size_sectors: u64,
    /// Disk model/label from ATA IDENTIFY or USB descriptor (trimmed, NUL-padded).
    pub label: [u8; 40],
}

impl BlockDevice {
    /// The controller interface uses 32-bit physical sector numbers. Never
    /// truncate a GPT offset or issue a partial transfer across a boundary.
    pub(crate) fn absolute_lba(&self, relative: u32, count: u32) -> Option<u32> {
        if self.size_sectors > 0 && relative as u64 + count as u64 > self.size_sectors {
            return None;
        }
        let first = u32::try_from(self.start_lba.checked_add(relative as u64)?).ok()?;
        first.checked_add(count.saturating_sub(1))?;
        Some(first)
    }

    /// Read sectors at a partition-relative LBA into `buf`.
    ///
    /// Returns `true` on success. Fails if the read would exceed bounds.
    /// Maximum number of retries on transient I/O errors before giving up.
    const MAX_IO_RETRIES: u32 = 3;

    pub fn read_sectors(&self, relative_lba: u32, count: u32, buf: &mut [u8]) -> bool {
        let Some(abs_lba) = self.absolute_lba(relative_lba, count) else {
            return false;
        };
        if buf.len() / 512 < count as usize {
            return false;
        }
        // Check for per-device I/O override (USB storage, etc.)
        {
            let overrides = super::IO_OVERRIDES.lock();
            if let Some(handler) = overrides.iter().find(|h| h.disk_id == self.disk_id) {
                let f = handler.read_fn;
                let did = self.disk_id;
                drop(overrides);
                // A new SD card may reuse the physical slot. Public device
                // IDs are retired on detach, so a saved clone must never
                // return bytes from a replacement card.
                #[cfg(target_arch = "x86_64")]
                if super::sdhci::owns(did) || super::read_only(did) {
                    if get_device(self.id).is_none() {
                        return false;
                    }
                    let ok = f(did, abs_lba, count, buf);
                    if !ok || get_device(self.id).is_none() {
                        buf[..count as usize * 512].fill(0);
                        return false;
                    }
                    return true;
                }
                return f(did, abs_lba, count, buf);
            }
        }
        if self.disk_id != 0 {
            return false;
        }
        for attempt in 0..Self::MAX_IO_RETRIES {
            if super::read_sectors(abs_lba, count, buf) {
                return true;
            }
            serial_verbose_println!(
                "[blockdev] read failed: dev={} lba={} count={} attempt={}/{}",
                self.id,
                abs_lba,
                count,
                attempt + 1,
                Self::MAX_IO_RETRIES
            );
        }
        crate::serial_println!(
            "[blockdev] ERROR: read permanently failed: dev={} lba={} count={}",
            self.id,
            abs_lba,
            count
        );
        false
    }

    /// Write sectors at a partition-relative LBA from `buf`.
    ///
    /// Returns `true` on success. Fails if the write would exceed bounds.
    pub fn write_sectors(&self, relative_lba: u32, count: u32, buf: &[u8]) -> bool {
        if is_installer_disk(self.disk_id) {
            return false;
        }
        let Some(abs_lba) = self.absolute_lba(relative_lba, count) else {
            return false;
        };
        if buf.len() / 512 < count as usize {
            return false;
        }
        // Check for per-device I/O override (USB storage, etc.)
        {
            let overrides = super::IO_OVERRIDES.lock();
            if let Some(handler) = overrides.iter().find(|h| h.disk_id == self.disk_id) {
                let f = handler.write_fn;
                let did = self.disk_id;
                drop(overrides);
                #[cfg(target_arch = "x86_64")]
                return super::ordered_direct_write(did, abs_lba, count, || {
                    f(did, abs_lba, count, buf)
                });
                #[cfg(not(target_arch = "x86_64"))]
                return f(did, abs_lba, count, buf);
            }
        }
        if self.disk_id != 0 {
            return false;
        }
        for attempt in 0..Self::MAX_IO_RETRIES {
            if super::write_sectors(abs_lba, count, buf) {
                return true;
            }
            serial_verbose_println!(
                "[blockdev] write failed: dev={} lba={} count={} attempt={}/{}",
                self.id,
                abs_lba,
                count,
                attempt + 1,
                Self::MAX_IO_RETRIES
            );
        }
        crate::serial_println!(
            "[blockdev] ERROR: write permanently failed: dev={} lba={} count={}",
            self.id,
            abs_lba,
            count
        );
        false
    }

    /// Read a single 512-byte sector at a partition-relative LBA.
    pub fn read_sector(&self, relative_lba: u32, buf: &mut [u8; 512]) -> bool {
        self.read_sectors(relative_lba, 1, buf)
    }

    /// Human-readable device name in Linux convention (e.g. "sda", "sda1").
    pub fn name(&self) -> alloc::string::String {
        if (26..32).contains(&self.disk_id){return alloc::format!("sda{}{}",(b'a'+self.disk_id-26)as char,self.partition.map(|p|alloc::format!("{}",p+1)).unwrap_or_default());}
        let letter = if self.disk_id < 26 {
            (b'a' + self.disk_id) as char
        } else {
            '?'
        };
        if let Some(p) = self.partition {
            alloc::format!("sd{}{}", letter, p + 1)
        } else {
            alloc::format!("sd{}", letter)
        }
    }
}

// A raw caller can retain a byte-sized ID across detach. Do not let a
// different device inherit it, even when its physical disk ID differs.
enum Slot {
    Live(BlockDevice),
    Rescan { disk: u8, part: u8, start: u64, size: u64 },
    Retired,
}

impl Slot {
    fn live(&self) -> Option<&BlockDevice> {
        match self {
            Self::Live(dev) => Some(dev),
            _ => None,
        }
    }

    fn matches_rescan(&self, dev: &BlockDevice) -> bool {
        matches!(*self, Self::Rescan { disk, part, start, size }
            if (disk, Some(part), start, size)
            == (dev.disk_id, dev.partition, dev.start_lba, dev.size_sectors))
    }
}

static DEVICES: Spinlock<Vec<Slot>> = Spinlock::new(Vec::new());

pub fn register_device(dev: BlockDevice) {
    if try_register_device(dev).is_none() {
        crate::serial_println!("[blockdev] public device IDs exhausted");
    }
}

pub(super) fn try_register_device(mut dev: BlockDevice) -> Option<u8> {
    let whole_disk_sectors = if dev.partition.is_none() { dev.size_sectors } else { 0 };
    let disk_id = dev.disk_id;
    let mut devs = DEVICES.lock();
    let index = devs.iter().position(|slot| slot.matches_rescan(&dev)).unwrap_or(devs.len());
    let id = u8::try_from(index).ok()?;
    dev.id = id;
    serial_verbose_println!(
        "[blockdev] registered: id={} disk={} part={:?} start={} size={}",
        id, disk_id, dev.partition, dev.start_lba, dev.size_sectors
    );
    if index == devs.len() {
        devs.push(Slot::Live(dev));
    } else {
        devs[index] = Slot::Live(dev);
    }
    drop(devs);
    if whole_disk_sectors > 0 {
        super::set_disk_sector_count(disk_id, whole_disk_sectors);
    }
    Some(id)
}

/// Get a block device by its ID. Returns a clone.
pub fn get_device(id: u8) -> Option<BlockDevice> {
    let devs = DEVICES.lock();
    devs.get(id as usize).and_then(Slot::live).cloned()
}

/// Find a block device for a specific disk and optional partition.
pub fn find_device(disk_id: u8, partition: Option<u8>) -> Option<BlockDevice> {
    let devs = DEVICES.lock();
    devs.iter()
        .filter_map(Slot::live)
        .find(|d| d.disk_id == disk_id && d.partition == partition)
        .cloned()
}

/// List all registered block devices (skips empty slots).
pub fn list_devices() -> Vec<BlockDevice> {
    DEVICES
        .lock()
        .iter()
        .filter_map(Slot::live)
        .cloned()
        .collect()
}

/// Count of registered (non-empty) devices.
pub fn device_count() -> usize {
    DEVICES.lock().iter().filter(|s| s.live().is_some()).count()
}

/// Preserve IDs only for unchanged partitions on a rescan of this disk.
pub fn remove_partition_devices(disk_id: u8) {
    let mut devs = DEVICES.lock();
    for slot in devs.iter_mut() {
        let Slot::Live(dev) = slot else { continue };
        if dev.disk_id == disk_id {
            if let Some(part) = dev.partition {
                *slot = Slot::Rescan {
                    disk: disk_id, part, start: dev.start_lba, size: dev.size_sectors,
                };
            }
        }
    }
}

/// Scan a disk for partitions and register each as a block device.
///
/// Call this after registering the whole-disk device. Reads sector 0 of the
/// disk via `super::read_sectors()` and parses MBR/GPT.
pub fn scan_and_register_partitions(disk_id: u8) {
    use crate::fs::partition;

    let whole_disk = match find_device(disk_id, None) {
        Some(d) => d,
        None => {
            serial_verbose_println!("[blockdev] scan_and_register: disk {} not found", disk_id);
            return;
        }
    };

    let table = partition::scan_disk(|lba, buf| {
        let mut sector_buf = [0u8; 512];
        if lba > u32::MAX as u64 || !whole_disk.read_sectors(lba as u32, 1, &mut sector_buf) {
            return false;
        }
        buf[..512].copy_from_slice(&sector_buf);
        true
    });

    serial_verbose_println!(
        "[blockdev] disk {} partition scheme: {:?}, {} partitions found",
        disk_id,
        table.scheme,
        table.partitions.len()
    );

    // Inherit label from the whole-disk device
    let parent_label = whole_disk.label;

    for part in &table.partitions {
        if part.part_type == partition::PartitionType::Empty
            || part.size_sectors == 0
            || part
                .start_lba
                .checked_add(part.size_sectors)
                .is_none_or(|end| {
                    end > u32::MAX as u64 + 1
                        || (whole_disk.size_sectors != 0 && end > whole_disk.size_sectors)
                })
        {
            continue;
        }
        register_device(BlockDevice {
            transport: whole_disk.transport,
            id: 0, // assigned by register_device
            disk_id,
            partition: Some(part.index),
            part_type: part.part_type,
            start_lba: part.start_lba,
            size_sectors: part.size_sectors,
            label: parent_label,
        });
    }
}

// A detached disk ID stays reserved for removable I/O. Outstanding
// requests must fail after unplug instead of reaching the boot disk.
use core::sync::atomic::{AtomicU32, Ordering};
// A mount, partition change, raw write or eject may block on disk I/O.
// Serialize competing operations per disk without holding a spinlock.
static CHANGING: AtomicU32 = AtomicU32::new(0);
// The live installer reads exclusively from this disk until shutdown.
static INSTALLER_DEVICE: AtomicU32 = AtomicU32::new(u32::MAX);

pub(crate) fn protect_installer_disk(device_id: u8) {
    INSTALLER_DEVICE.store(device_id as u32, Ordering::Release);
}

/// The running system needs this disk as it is.
pub(crate) fn is_installer_disk(disk: u8) -> bool {
    #[cfg(target_arch = "x86_64")]
    if super::live::is_host(disk) {
        return true;
    }
    let id = INSTALLER_DEVICE.load(Ordering::Acquire);
    id != u32::MAX && find_device(disk, None).is_some_and(|dev| dev.id as u32 == id)
}

pub(crate) struct DiskChange(u32);

impl Drop for DiskChange {
    fn drop(&mut self) {
        CHANGING.fetch_and(!self.0, Ordering::Release);
    }
}

pub(crate) fn try_change(disk: u8) -> Option<DiskChange> {
    if is_installer_disk(disk) {
        return None;
    }
    let mask = 1u32.checked_shl(disk as u32)?;
    if CHANGING.fetch_or(mask, Ordering::Acquire) & mask != 0 {
        return None;
    }
    Some(DiskChange(mask))
}

pub(crate) fn try_modify_unmounted(disk: u8) -> Option<DiskChange> {
    let guard = try_change(disk)?;
    let mounted = crate::fs::vfs::list_mounts().iter().any(|(path, fs, id)| {
        if !matches!(*fs, "exfat" | "fat16" | "ntfs") {
            return false;
        }
        if path == "/" {
            return crate::fs::vfs::root_blockdev_id().and_then(get_device)
                .map_or(disk == 0, |root| root.disk_id == disk);
        }
        get_device(*id as u8).is_some_and(|d| d.disk_id == disk)
    });
    if mounted {
        None
    } else {
        Some(guard)
    }
}

static REMOVABLE: AtomicU32 = AtomicU32::new(0);

pub fn mark_removable(disk: u8) {
    if (1..32).contains(&disk) {
        REMOVABLE.fetch_or(1 << disk, Ordering::Release);
    }
}

pub fn is_removable(disk: u8) -> bool {
    disk < 32 && REMOVABLE.load(Ordering::Acquire) & (1 << disk) != 0
}

pub fn mount_secondary_disks() {
    for dev in list_devices() {
        if dev.partition.is_none() && dev.disk_id != 0 {
            auto_mount_removable(dev.disk_id);
        }
    }
}

/// Mount recognized data partitions without touching the root LBA. A raw
/// exFAT or FAT volume without a partition table is also a valid removable disk.
pub fn auto_mount_removable(disk_id: u8) {
    use crate::fs::vfs;
    use crate::ipc::event_bus as bus;
    if disk_id == 0 || !super::has_io_override(disk_id)
        || vfs::root_blockdev_id().and_then(get_device).is_some_and(|root| root.disk_id == disk_id)
    {
        return;
    }
    let mounts = vfs::list_mounts();
    if mounts.is_empty()
        || mounts
            .iter()
            .any(|(path, fs, _)| path == "/" && *fs == "iso9660")
    {
        return;
    }
    let devs = list_devices();
    let partitioned = devs
        .iter()
        .any(|d| d.disk_id == disk_id && d.partition.is_some());
    for d in devs
        .iter()
        .filter(|d| d.disk_id == disk_id && d.partition.is_some() == partitioned)
    {
        if !matches!(
            d.part_type,
            PartitionType::Empty | PartitionType::GptBasicData | PartitionType::NtfsExfat
                | PartitionType::Fat12 | PartitionType::Fat16 | PartitionType::Fat16Lba
                | PartitionType::Fat32 | PartitionType::Fat32Lba
        ) || mounts
            .iter()
            .any(|(_, fs, id)| matches!(*fs, "exfat" | "fat16") && *id == d.id as u32)
        {
            continue;
        }
        let path = match d.partition {
            Some(part) => alloc::format!("/Volumes/disk{}p{}", disk_id, part as u16 + 1),
            None => alloc::format!("/Volumes/disk{}", disk_id),
        };
        let mut vbr = [0; 512];
        if !d.read_sector(0, &mut vbr) {
            continue;
        }
        let exfat = &vbr[3..11] == b"EXFAT   ";
        let length = u64::from_le_bytes(vbr[72..80].try_into().unwrap());
        if exfat && (length == 0 || length > d.size_sectors) {
            continue;
        }
        // 0 also accepts FAT and refuses everything else.
        if vfs::mount_found(&path, &alloc::format!("{}", d.id), if exfat { 7 } else { 0 }).is_ok() {
            crate::serial_println!("  [auto-mount] {} -> {} ({})", d.name(), path, d.id);
            bus::system_emit(bus::EventData::new(
                bus::EVT_VOLUME_MOUNTED,
                disk_id as u32,
                d.partition.unwrap_or(0xff) as u32,
                d.id as u32,
                0,
            ));
        }
    }
}

/// Detach only the volumes owned by this disk. A user eject may fail
/// when a file is open. An actual disconnect must always remove the device.
pub fn detach(disk: u8, gone: bool) -> bool {
    use crate::ipc::event_bus as bus;
    if !is_removable(disk) || find_device(disk, None).is_none() {
        return false;
    }
    // A surprise disconnect cannot wait for outstanding raw I/O. USB
    // has already removed this device from the transfer registry.
    let _guard = if gone {
        None
    } else {
        let Some(guard) = try_change(disk) else {
            return false;
        };
        Some(guard)
    };
    let ids: Vec<u32> = list_devices()
        .iter()
        .filter(|d| d.disk_id == disk)
        .map(|d| d.id as u32)
        .collect();
    let Some(unmounted) = crate::fs::vfs::detach_disk(disk, &ids, gone) else {
        return false;
    };
    #[cfg(target_arch = "x86_64")]
    if !gone {
        super::ahci::hotplug::ejected(disk);
    }
    super::unregister_device_io(disk);
    super::set_disk_sector_count(disk, 0);
    {
        let mut devices = DEVICES.lock();
        for entry in devices.iter_mut() {
            if entry.live().is_some_and(|d| d.disk_id == disk)
                || matches!(*entry, Slot::Rescan { disk: owner, .. } if owner == disk)
            {
                *entry = Slot::Retired;
            }
        }
    }
    for id in unmounted {
        bus::system_emit(bus::EventData::new(
            bus::EVT_VOLUME_UNMOUNTED,
            disk as u32,
            id,
            0,
            0,
        ));
    }
    bus::system_emit(bus::EventData::new(
        bus::EVT_VOLUME_EJECTED,
        disk as u32,
        0,
        0,
        0,
    ));
    true
}

/// Parse a device path like "/dev/sda1" into (disk_id, partition_index).
///
/// Accepts both the Linux convention (`/dev/sda`, `/dev/sda1`) and the legacy
/// notation (`/dev/hd0`, `/dev/hd0p1`) for backwards compatibility.
/// Returns `(disk_id, Some(part_idx))` for partitions or `(disk_id, None)` for
/// whole disks. `partition_index` is 0-based (sda1 → index 0).
pub fn parse_device_path(path: &str) -> Option<(u8, Option<u8>)> {
    let name = path.strip_prefix("/dev/").unwrap_or(path);

    if let Some(rest) = name.strip_prefix("sd") {
        let letters=rest.bytes().take_while(|b|b.is_ascii_lowercase()).count();
        if letters==0||letters>2{return None;}
        let mut number=0u16;for byte in rest[..letters].bytes(){number=number.checked_mul(26)?.checked_add((byte-b'a'+1)as u16)?;}
        let disk_id=u8::try_from(number.checked_sub(1)?).ok()?;
        if rest.len()==letters{return Some((disk_id,None));}
        let part:u8=rest[letters..].parse().ok()?;Some((disk_id,Some(part.checked_sub(1)?)))
    } else if let Some(rest) = name.strip_prefix("hd") {
        // Legacy form: hd<digit>[p<part>]
        if let Some(p_pos) = rest.find('p') {
            let disk_id: u8 = rest[..p_pos].parse().ok()?;
            let part_num: u8 = rest[p_pos + 1..].parse().ok()?;
            if part_num == 0 {
                return None;
            }
            Some((disk_id, Some(part_num - 1)))
        } else {
            let disk_id: u8 = rest.parse().ok()?;
            Some((disk_id, None))
        }
    } else {
        None
    }
}
