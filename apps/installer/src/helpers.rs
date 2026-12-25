//! Installer media and destination checks.

use crate::target::{DiskEntry, MAX_DEVICES, RECORD_SIZE};
use anyos_std::{fs, sys, String, Vec};

pub fn devices() -> Vec<DiskEntry> {
    // A short buffer silently selects the legacy 32-byte ABI; reserve space
    // for the full range of u8 device IDs and reject inconsistent results.
    let mut buf = anyos_std::vec![0u8; RECORD_SIZE * MAX_DEVICES];
    let count = sys::disk_list(&mut buf) as usize;
    if count > MAX_DEVICES {
        return Vec::new();
    }
    buf[..count * RECORD_SIZE]
        .chunks_exact(RECORD_SIZE)
        .map(DiskEntry::from_record)
        .collect()
}

#[cfg(target_os = "none")]
pub fn raw(d: &DiskEntry) -> libvolume::Result<libvolume::guest::Raw> {
    libvolume::guest::Raw::from_disk(&libvolume::Device {
        id: d.device_id,
        disk: d.disk_id,
        index: d.partition_index,
        removable: false,
        start: d.start_lba,
        sectors: d.size_sectors,
        label: d.label.clone(),
        mount: None,
    })
}

pub fn detect_disks() -> Vec<DiskEntry> {
    candidates(false)
}

pub fn detect_upgrades() -> Vec<DiskEntry> {
    candidates(true)
}

fn candidates(upgrade: bool) -> Vec<DiskEntry> {
    let all = devices();
    let mut targets = Vec::new();
    let mut buf = [0; 4096];
    let n = fs::list_mounts(&mut buf) as usize;
    if n == 0 || n >= buf.len() - 1 {
        return targets;
    }
    let Ok(mounts) = core::str::from_utf8(&buf[..n]) else {
        return targets;
    };
    let mut busy = [false; MAX_DEVICES];
    for line in mounts.lines() {
        let mut fields = line.split('\t');
        let Some((kind, id)) = fields.nth(1).zip(fields.next()) else {
            continue;
        };
        if matches!(kind, "exfat" | "fat16" | "ntfs" | "corefs" | "iso9660") {
            if let Some(device) = all.iter().find(|d| Some(d.device_id) == id.parse().ok()) {
                busy[device.disk_id as usize] = true;
            }
        }
    }
    #[cfg(target_os = "none")]
    let efi = is_uefi_boot();
    for disk in &all {
        if disk.installer_media || busy[disk.disk_id as usize] {
            continue;
        }
        if upgrade {
            #[cfg(target_os = "none")]
            if disk.setup_target && disk.partition_index.is_some() && disk.eligible(&all) {
                if let Some(existing) = crate::upgrade::detect(disk, &all) {
                    let mut target = disk.clone();
                    target.existing = Some(existing);
                    targets.push(target);
                }
            }
            continue;
        }
        #[cfg(target_os = "none")]
        if !efi && disk.disk_id != 0 {
            // The BIOS loader still resolves its root on the first drive.
            continue;
        }
        #[cfg(target_os = "none")]
        if disk.partition_index.is_none() {
            use libvolume::table::installer::{destinations, inspect, inspect_reset, reset_fingerprint};
            let Ok(device) = raw(disk) else { continue };
            let Ok(fingerprint) = reset_fingerprint(&device) else { continue };
            if efi {
                let mut blank = false;
                let table = libvolume::table::Table::load(&device).ok();
                let empty = table.as_ref().is_some_and(|t| t.is_gpt() && t.parts.is_empty());
                if let Ok(regions) = destinations(&device) {
                    let shared = table.is_some_and(|t| starts_others(&device, &t, disk, &all));
                    for dest in regions {
                        // The whole drive follows below, once is enough.
                        if empty
                            || (dest.replace_partition.is_some()
                                && !shared
                                && crate::target::fills_drive(dest.sectors, disk.size_sectors))
                        {
                            continue;
                        }
                        let mut target = disk.clone();
                        target.efi = Some(dest);
                        target.blank_header = !dest.alongside;
                        blank |= target.blank_header;
                        targets.push(target);
                    }
                }
                if blank {
                    continue;
                }
                if let Ok(dest) = inspect_reset(&device) {
                    let mut target = disk.clone();
                    target.efi = Some(dest);
                    target.reset = Some(fingerprint);
                    target.blank_header = empty;
                    targets.push(target);
                }
                continue;
            }
            // Legacy boot needs a fresh MBR even on a formerly GPT disk.
            if all.iter().any(|d| d.disk_id == disk.disk_id && d.partition_index.is_some())
                || !inspect(&device).is_ok_and(|d| !d.alongside)
            {
                let mut target = disk.clone();
                target.reset = Some(fingerprint);
                targets.push(target);
                continue;
            }
        }
        #[cfg(target_os = "none")]
        if efi { continue; }
        if !disk.eligible(&all) {
            continue;
        }
        let mut header = [0u8; 512];
        if sys::disk_read(disk.device_id as u32, 0, 1, &mut header) != 1 {
            continue;
        }
        let mut target = disk.clone();
        target.blank_header = header.iter().all(|&b| b == 0);
        // A zero boot sector alone does not mean that a Linux filesystem,
        // GPT backup, or other partition metadata is absent.
        #[cfg(target_os = "none")]
        if target.blank_header {
            let Some(parent) = all
                .iter()
                .find(|p| p.disk_id == disk.disk_id && p.partition_index.is_none())
            else {
                continue;
            };
            let Ok(device) = raw(parent) else { continue };
            let Ok(table) = libvolume::table::Table::load(&device) else {
                continue;
            };
            if table.is_gpt() {
                continue;
            }
            if let Some(index) = disk.partition_index {
                let Ok(part) = table.part(index) else {
                    continue;
                };
                if part.protected
                    || part.active
                    || part.kind != 7
                    || part.start != disk.start_lba
                    || part.sectors != disk.size_sectors
                {
                    continue;
                }
            }
            let mut probe = [0u8; 4096];
            if [1, 9, 17, 25, disk.size_sectors - 8]
                .iter()
                .any(|&start| {
                    sys::disk_read(disk.device_id as u32, start, 8, &mut probe) != 8
                        || probe.iter().any(|&b| b != 0)
                })
            {
                continue;
            }
        }
        if target.blank_header {
            targets.push(target);
        }
    }
    targets.sort_by_key(|d| (d.disk_id, d.partition_index));
    // The entire drive comes before its parts.
    #[cfg(target_os = "none")]
    targets.sort_by_key(|d| (d.disk_id, d.efi.is_some_and(|e| e.alongside)));
    targets
}

/// Whether the drive has a start partition that is not from anyOS while another
/// drive has partitions, too: a system over there may start from here. Then the
/// partition alone stays on offer.
#[cfg(target_os = "none")]
fn starts_others(
    device: &impl libvolume::Disk,
    table: &libvolume::table::Table,
    disk: &DiskEntry,
    all: &[DiskEntry],
) -> bool {
    all.iter().any(|d| {
        d.disk_id != disk.disk_id && d.partition_index.is_some() && !d.installer_media
    }) && table.parts.iter().filter(|p| p.protected).any(|p| {
        let mut b = [0u8; 512];
        device.read(p.start, &mut b).is_err()
            || ((&b[54..57] == b"FAT" || &b[82..85] == b"FAT") && &b[3..11] != b"ANYOS   ")
    })
}

/// Check if the system was booted via UEFI (boot_mode == 1).
pub fn is_uefi_boot() -> bool {
    // The base hardware record contains the boot mode at offset 72.
    let mut buf = [0u8; 96];
    sys::sysinfo(4, &mut buf) == buf.len() as u32
        && u32::from_le_bytes([buf[72], buf[73], buf[74], buf[75]]) == 1
}

// ── Case-fix helpers for target filesystem ─────────────────────────────────

const CASE_MAP: &[(&str, &str)] = &[
    ("system", "System"),
    ("applications", "Applications"),
    ("users", "Users"),
    ("libraries", "Libraries"),
    ("info.conf", "Info.conf"),
    ("icon.ico", "Icon.ico"),
];

pub fn fix_case(name: &str) -> String {
    for &(lower, proper) in CASE_MAP {
        if name == lower {
            return String::from(proper);
        }
    }
    if name.ends_with(".app") {
        return capitalize_words(name);
    }
    if name.ends_with(".dlib") {
        return capitalize_first(name);
    }
    String::from(name)
}

fn capitalize_first(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    let mut first = true;
    for ch in s.chars() {
        if first && ch.is_ascii_lowercase() {
            r.push((ch as u8 - 32) as char);
        } else {
            r.push(ch);
        }
        first = false;
    }
    r
}

fn capitalize_words(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    let mut cap = true;
    for ch in s.chars() {
        if ch == ' ' || ch == '-' || ch == '_' {
            r.push(ch);
            cap = true;
        } else if cap && ch.is_ascii_lowercase() {
            r.push((ch as u8 - 32) as char);
            cap = false;
        } else {
            r.push(ch);
            cap = false;
        }
    }
    r
}
