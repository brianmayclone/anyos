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

pub fn detect_disks() -> Vec<DiskEntry> {
    let all = devices();
    let mut targets = Vec::new();
    let mut buf = [0; 4096];
    let n = fs::list_mounts(&mut buf) as usize;
    if n >= buf.len() - 1 {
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
        if matches!(kind, "exfat" | "fat16" | "ntfs" | "corefs") {
            if let Some(device) = all.iter().find(|d| Some(d.device_id) == id.parse().ok()) {
                busy[device.disk_id as usize] = true;
            }
        }
    }
    for disk in &all {
        if busy[disk.disk_id as usize] || !disk.eligible(&all) {
            continue;
        }
        let mut header = [0u8; 512];
        if sys::disk_read(disk.device_id as u32, 0, 1, &mut header) != 1 {
            continue;
        }
        let mut target = disk.clone();
        target.blank_header = header.iter().all(|&b| b == 0);
        target.upgrade_candidate = target.partition_index.is_some()
            && header[3..11] == *b"EXFAT   "
            && header[100..104] == 0x414E594Fu32.to_le_bytes();
        targets.push(target);
    }
    targets.sort_by_key(|d| (d.disk_id, d.partition_index));
    targets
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
