//! Decoding and selection policy for SYS_DISK_LIST's 64-byte records.
//! Keep the reviewed device identity together through to the worker.

extern crate alloc;
use alloc::{format, string::String};

/// What may lie beside a partition that counts as the whole drive: start and
/// recovery partitions, but no second system.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
const SMALL_REST: u64 = MIN_SECTORS;
const MIN_SECTORS: u64 = 2 * 1024 * 1024 * 1024 / 512;
pub const RECORD_SIZE: usize = 64;
pub const MAX_DEVICES: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiskEntry {
    pub device_id: u8,
    pub disk_id: u8,
    pub partition_index: Option<u8>,
    pub start_lba: u64,
    pub size_sectors: u64,
    pub label: String,
    pub existing: Option<Installed>,
    pub setup_target: bool,
    #[cfg(target_os = "none")]
    pub efi: Option<libvolume::table::installer::Destination>,
    pub blank_header: bool,
    pub installer_media: bool,
    pub reset: Option<u32>,
    /// Bus of the drive as reported by the kernel: 3 is USB, 4 a card reader.
    pub transport: u8,
    pub removable: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Installed {
    pub version: Option<String>,
    pub esp: Option<u8>,
    pub table: u32,
    pub identity: [u8;32],
}

fn disk_label() -> &'static str {
    #[cfg(target_os = "none")]
    {
        anyos_std::i18n::t("Disk")
    }
    #[cfg(not(target_os = "none"))]
    {
        "Disk"
    }
}

impl DiskEntry {
    pub fn from_record(record: &[u8]) -> Self {
        let raw = &record[24..64];
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        Self {
            device_id: record[0],
            disk_id: record[1],
            partition_index: (record[2] != 0xff).then_some(record[2]),
            start_lba: u64::from_le_bytes(record[8..16].try_into().unwrap()),
            size_sectors: u64::from_le_bytes(record[16..24].try_into().unwrap()),
            label: String::from_utf8_lossy(&raw[..end])
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .collect(),
            existing: None,
            setup_target: record[6] == 1,
            #[cfg(target_os = "none")]
            efi: None,
            blank_header: false,
            installer_media: record[5] != 0,
            reset: None,
            transport: record[4],
            removable: record[3] != 0,
        }
    }

    /// The same drawing the desktop uses for this kind of drive.
    pub fn drawing(&self) -> &'static str {
        match self.transport {
            4 => "/System/media/icons/drives/card.ico",
            3 => "/System/media/icons/drives/external.ico",
            _ if self.removable => "/System/media/icons/drives/external.ico",
            _ => "/System/media/icons/drives/internal.ico",
        }
    }

    pub fn name(&self) -> String {
        #[cfg(target_os = "none")]
        if let Some(dest) = self.efi.filter(|e| e.alongside) {
            return match dest.replace_partition {
                Some(part) => format!(
                    "{} {}  ·  {} {}",
                    disk_label(),
                    self.disk_id,
                    anyos_std::i18n::t("Partition"),
                    part as u16 + 1,
                ),
                None => format!(
                    "{} {}  ·  {} @ {} MiB",
                    disk_label(),
                    self.disk_id,
                    anyos_std::i18n::t("Free space"),
                    dest.start / 2048,
                ),
            };
        }
        match self.partition_index {
            Some(part) => format!(
                "{} {}  ·  Partition {}",
                disk_label(),
                self.disk_id,
                part as u16 + 1
            ),
            None => format!("{} {}", disk_label(), self.disk_id),
        }
    }

    /// The partition this entry erases, if it does not take the whole drive.
    #[cfg(target_os = "none")]
    pub fn replaced_partition(&self) -> Option<u8> {
        self.efi.and_then(|e| e.replace_partition).or(self.partition_index)
    }

    #[cfg(target_os = "none")]
    pub fn replaces_gpt_partition(&self) -> bool {
        self.efi.is_some_and(|e| e.replace_partition.is_some())
    }

    #[cfg(target_os = "none")]
    pub fn uses_unallocated_space(&self) -> bool {
        self.efi.is_some_and(|e| e.alongside && e.replace_partition.is_none())
    }

    pub fn size(&self) -> String {
        let size = self.size_sectors;
        #[cfg(target_os = "none")]
        let size = self.efi.filter(|e| e.alongside).map_or(size, |e| e.sectors);
        if size >= 2 * 1024 * 1024 {
            let tenths = size * 10 / (2 * 1024 * 1024);
            match tenths % 10 {
                0 => format!("{} GB", tenths / 10),
                #[cfg(target_os = "none")]
                _ => format!("{} GB", anyos_std::i18n::decimal(tenths)),
                #[cfg(not(target_os = "none"))]
                rest => format!("{}.{} GB", tenths / 10, rest),
            }
        } else {
            format!("{} MB", size / 2048)
        }
    }

    pub fn eligible(&self, devices: &[Self]) -> bool {
        // The BIOS installer and raw disk interface both address 32-bit sectors.
        !self.installer_media && self.size_sectors >= MIN_SECTORS
            && self.start_lba.saturating_add(self.size_sectors) <= u32::MAX as u64
            && (self.partition_index.is_some()
                || !devices
                    .iter()
                    .any(|e| e.disk_id == self.disk_id && e.partition_index.is_some()))
    }
}

/// Whether a partition of this size is the drive as far as people care, so that
/// offering both would only show the same place twice.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
pub fn fills_drive(partition: u64, drive: u64) -> bool {
    partition <= drive && drive - partition < SMALL_REST
}

/// Only a choice that loses nothing is made in advance: the one installation to
/// upgrade, or the one empty drive.
pub fn default_target(devices: &[DiskEntry], upgrade: bool) -> Option<usize> {
    match devices {
        [_] if upgrade => Some(0),
        [one] if one.partition_index.is_none() && one.blank_header && one.existing.is_none() => {
            Some(0)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn disk() -> DiskEntry {
        let mut r = [0; 64];
        r[2] = 0xff;
        r[16..24].copy_from_slice(&8388608u64.to_le_bytes());
        r[24..33].copy_from_slice(b"QEMU DISK");
        DiskEntry::from_record(&r)
    }

    #[test]
    fn layout_matches_kernel() {
        let d = disk();
        assert_eq!(d.size(), "4 GB");
        assert_eq!(d.label, "QEMU DISK");
        assert!(d.eligible(&[]));
    }

    #[test]
    fn a_partition_beside_small_ones_is_the_whole_drive() {
        const GB: u64 = 2 * 1024 * 1024;
        // anyOS with its start partition, Windows with recovery partitions.
        assert!(fills_drive(256 * GB - 40 * 2048, 256 * GB));
        assert!(fills_drive(255 * GB, 256 * GB));
        // A second system of 50 GB on a drive of 2 TB must stay visible.
        assert!(!fills_drive(1998 * GB, 2048 * GB));
        assert!(!fills_drive(2 * GB, 4 * GB));
        assert!(!fills_drive(5 * GB, 4 * GB));
    }

    #[test]
    fn drives_use_the_desktop_drawings() {
        let mut d = disk();
        assert!(d.drawing().ends_with("internal.ico"));
        d.removable = true;
        assert!(d.drawing().ends_with("external.ico"));
        d.transport = 4;
        assert!(d.drawing().ends_with("card.ico"));
        d.transport = 3;
        assert!(d.drawing().ends_with("external.ico"));
    }

    #[test]
    fn default_requires_one_blank_disk() {
        let mut d = disk();
        assert_eq!(default_target(&[d.clone()], false), None);
        d.blank_header = true;
        assert_eq!(default_target(&[d.clone()], false), Some(0));
        assert_eq!(default_target(&[d.clone(), d.clone()], false), None);
        assert_eq!(default_target(&[d.clone(), d.clone()], true), None);
        assert_eq!(default_target(&[d.clone()], true), Some(0));
        d.partition_index = Some(0);
        assert_eq!(default_target(&[d.clone()], false), None);
        assert!(!disk().eligible(&[d.clone()]));
        assert!(d.eligible(&[disk()]));
    }

    #[test]
    fn reject_unsupported_extents() {
        let mut d = disk();
        d.size_sectors = MIN_SECTORS - 1;
        assert!(!d.eligible(&[]));
        d.size_sectors = 1u64 << 32;
        assert!(!d.eligible(&[]));
        d.size_sectors = MIN_SECTORS;
        assert!(d.eligible(&[]));
    }
}
