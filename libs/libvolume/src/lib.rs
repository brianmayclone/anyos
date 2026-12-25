//! Offline volume editing shared by fdisk and Disk Utility.
//! Sector addresses in a Plan always refer to the WHOLE disk. The guest
//! adapter maps its block-device ID independently of the physical disk ID.
#![no_std]
extern crate alloc;

use alloc::{format, string::String, vec, vec::Vec};
mod corefs;
mod exfat;
pub mod exfat_check;
#[cfg(any(target_os = "none", test))]
pub mod ntfs;
#[cfg(target_os = "none")]
pub mod guest;
pub mod table;

pub type Result<T> = core::result::Result<T, &'static str>;
pub const SECTOR: usize = 512;
pub const RECORD: usize = 64;
pub const MAX_DEVICES: usize = 256;
pub const CORRUPT: &str = "Inconsistent volume metadata. Run a filesystem check first.";
const MEMORY: &str = "This change exceeds the safe offline editing budget.";
const LIMIT: usize = 64 * 1024 * 1024;
const IO: &str = "The disk did not complete the entire transfer.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: u8,
    pub disk: u8,
    pub index: Option<u8>,
    pub removable: bool,
    pub start: u64,
    pub sectors: u64,
    pub label: String,
    pub mount: Option<String>,
}
impl Device {
    pub fn name(&self) -> String {
        let partition = self.index.map_or(0, |i| i as u16 + 1);
        let mut s = if self.disk < 26 {
            format!("sd{}", (b'a' + self.disk) as char)
        } else {
            format!("hd{}", self.disk)
        };
        if partition != 0 {
            if self.disk >= 26 {
                s.push('p');
            }
            s.push_str(&format!("{partition}"));
        }
        s
    }
}
pub fn decode(bytes: &[u8], count: u32, mounts: &str) -> Result<Vec<Device>> {
    if count > MAX_DEVICES as u32 || count as usize * RECORD > bytes.len() {
        return Err("Device inventory truncated");
    }
    let mut list = Vec::new();
    for b in bytes.chunks_exact(RECORD).take(count as usize) {
        let name = &b[24..];
        let index = (b[2] != 255).then_some(b[2]);
        list.push(Device {
            id: b[0],
            disk: b[1],
            index,
            removable: b[3] & 1 != 0,
            start: u64le(b, 8),
            sectors: u64le(b, 16),
            label: String::from_utf8_lossy(
                &name[..name.iter().position(|v| *v == 0).unwrap_or(name.len())],
            )
            .trim()
            .into(),
            mount: (b[5] != 0).then(|| String::from("/")),
        });
    }
    for line in mounts.lines() {
        let mut columns = line.split('\t');
        let path = columns.next().ok_or("Malformed mount list")?;
        let fs = columns.next().ok_or("Malformed mount list")?;
        if matches!(fs, "devfs" | "fuse" | "smb" | "overlay" | "iso9660") {
            continue;
        }
        let id = columns
            .next()
            .and_then(|v| v.parse::<u8>().ok())
            .ok_or("Invalid mount ID")?;
        if let Some(dev) = list.iter_mut().find(|d| d.id == id) {
            if dev.mount.is_none() || matches!(path, "/" | "/boot") {
                dev.mount = Some(path.into());
            }
        }
    }
    Ok(list)
}

pub trait Disk {
    fn sectors(&self) -> u64;
    fn read(&self, lba: u64, data: &mut [u8]) -> Result<()>;
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<()>;
    fn sync(&self) -> Result<()>;
}

pub fn u16le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes(b[i..i + 2].try_into().unwrap())
}
pub fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
pub fn u64le(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn put16(b: &mut [u8], i: usize, n: u16) {
    b[i..i + 2].copy_from_slice(&n.to_le_bytes());
}
fn put32(b: &mut [u8], i: usize, n: u32) {
    b[i..i + 4].copy_from_slice(&n.to_le_bytes());
}
fn put64(b: &mut [u8], i: usize, n: u64) {
    b[i..i + 8].copy_from_slice(&n.to_le_bytes());
}
fn read(d: &impl Disk, lba: u64, sectors: u64) -> Result<Vec<u8>> {
    if sectors > LIMIT as u64 / 512 || lba.checked_add(sectors).is_none_or(|end| end > d.sectors())
    {
        return Err(CORRUPT);
    }
    let mut bytes = vec![0; sectors as usize * SECTOR];
    d.read(lba, &mut bytes)?;
    Ok(bytes)
}
struct Write {
    lba: u64,
    before: Vec<u8>,
    after: Vec<u8>,
}
#[derive(Default)]
pub struct Plan {
    writes: Vec<Write>,
    checks: Vec<(u64, usize, u32)>,
    pub moved_bytes: u64,
    pub bytes: usize,
}
impl Plan {
    fn stage(&mut self, d: &impl Disk, lba: u64, after: Vec<u8>) -> Result<()> {
        if after.is_empty() || after.len() % SECTOR != 0 || after.len() > LIMIT - self.bytes {
            return Err(MEMORY);
        }
        let before = read(d, lba, (after.len() / SECTOR) as u64)?;
        if after != before {
            self.bytes += after.len();
            self.writes.push(Write { lba, before, after });
        }
        Ok(())
    }
    /// Recheck all write targets before modifying the first sector. Commit
    /// filesystem metadata before the table. On I/O failure restore even
    /// the partially written range and verify the restored data.
    pub fn apply<D: Disk>(self, d: &mut D) -> Result<()> {
        let mut ranges: Vec<_> = self
            .writes
            .iter()
            .map(|w| (w.lba, w.lba + (w.after.len() / 512) as u64))
            .collect();
        ranges.sort_unstable();
        if ranges.windows(2).any(|p| p[0].1 > p[1].0) {
            return Err("Overlapping planned writes");
        }
        let mut verify = vec![0; self.writes.iter().map(|w| w.after.len())
            .chain(self.checks.iter().map(|(_, count, _)| count * SECTOR))
            .max().unwrap_or(0)];
        for (lba, count, digest) in &self.checks {
            let buf = &mut verify[..count * SECTOR];
            d.read(*lba, buf)?;
            if table::crc(buf) != *digest {
                return Err("Disk changed. Refresh and retry.");
            }
        }
        for w in &self.writes {
            let buf = &mut verify[..w.before.len()];
            d.read(w.lba, buf)?;
            if buf != w.before {
                return Err("Disk changed. Refresh and retry.");
            }
        }
        let write = |d: &mut D, lba: u64, data: &[u8], buf: &mut [u8]| -> Result<()> {
            d.write(lba, data)?;
            d.read(lba, &mut buf[..data.len()])?;
            if buf[..data.len()] != *data {
                return Err(IO);
            }
            Ok(())
        };
        for (i, w) in self.writes.iter().enumerate() {
            if write(d, w.lba, &w.after, &mut verify).is_err()
                || (i + 1 == self.writes.len() && d.sync().is_err())
            {
                let mut failed = false;
                for x in self.writes[..=i].iter().rev() {
                    failed |= write(d, x.lba, &x.before, &mut verify).is_err();
                }
                if d.sync().is_err() || failed {
                    return Err(
                        "I/O failure during recovery. Keep offline and restore your backup.",
                    );
                }
                return Err("Write failed. Original sectors restored.");
            }
        }
        Ok(())
    }
}

/// A signature alone does not establish that an extent is a data partition.
/// For GPT the table decoder marks every non-basic GUID and every attributed
/// entry protected. MBR types must match the filesystem being resized.
pub fn resize_candidate(p: table::Part, gpt: bool, fs: &str) -> bool {
    !p.active
        && !p.protected
        && match fs {
            "exFAT" => {
                if gpt {
                    p.kind == 0xbd
                } else {
                    p.kind == 0x07
                }
            }
            "CoreFS" => {
                if gpt {
                    p.kind == 0xbd
                } else {
                    p.kind == 0xcf
                }
            }
            "NTFS" => if gpt { p.kind == 0xbd } else { p.kind == 0x07 },
            _ => false,
        }
}

const NOT_DATA: &str = "Resize requires a matching, unprotected exFAT or CoreFS data partition.";

fn data_is_exfat(d: &impl Disk, p: table::Part, gpt: bool) -> Result<bool> {
    if p.sectors < 9 {
        return Err(NOT_DATA);
    }
    let boot = read(d, p.start, 1)?;
    let exfat = &boot[3..11] == b"EXFAT   ";
    let corefs = &read(d, p.start + 8, 1)?[..8] == b"COREFSDF";
    if exfat == corefs
        || &boot[3..11] == b"NTFS    "
        || !resize_candidate(p, gpt, if exfat { "exFAT" } else { "CoreFS" })
    {
        return Err(NOT_DATA);
    }
    Ok(exfat)
}

/// Resolve a partition-relative request to one transaction. Table::edit is
/// internal so callers cannot accidentally resize the partition alone.
pub fn prepare(d: &impl Disk, change: table::Edit) -> Result<Plan> {
    let table = table::Table::load(d)?;
    let mut plan = Plan::default();
    if let table::Edit::Resize(i, n) = change {
        let p = table.part(i)?;
        if p.protected || p.active {
            return Err("System partition is read-only.");
        }
        if n > table.space(p) {
            return Err("Not enough adjacent unallocated space.");
        }
        if p.sectors < 24 || n < 24 {
            return Err("Partition is too small.");
        }
        let exfat = data_is_exfat(d, p, table.is_gpt())?;
        if exfat {
            exfat::resize(d, p, n, &mut plan)?;
        } else {
            corefs::resize(d, p, n, &mut plan)?;
        }
    }
    table.edit(d, change, &mut plan)?;
    Ok(plan)
}

#[cfg(test)]
extern crate std;
#[cfg(test)]
mod exfat_check_tests;
#[cfg(test)]
mod tests;

impl Device {
    pub fn identity(&self) -> String {
        format!(
            "{}-{}-{}-{}-{}",
            self.id,
            self.disk,
            self.index.unwrap_or(255),
            self.start,
            self.sectors
        )
    }
}

/// Plain numbers are sectors. K, M and G are binary units.
pub fn size(s: &str) -> Result<u64> {
    let (n, factor) = match s.as_bytes().last() {
        Some(b'k' | b'K') => (&s[..s.len() - 1], 2),
        Some(b'm' | b'M') => (&s[..s.len() - 1], 2048),
        Some(b'g' | b'G') => (&s[..s.len() - 1], 2048 * 1024),
        _ => (s, 1),
    };
    n.parse::<u64>()
        .ok()
        .and_then(|v| v.checked_mul(factor))
        .filter(|n| *n != 0)
        .ok_or("Enter a positive size in sectors, K, M or G.")
}

/// Legacy corefs-resize changes the logical size only. The caller-supplied
/// old size must match the actual superblock. Both sizes must fit inside
/// the partition, even when a larger sibling gap is available.
pub fn prepare_corefs(d: &impl Disk, i: u8, old_bytes: u64, new_bytes: u64) -> Result<Plan> {
    let table = table::Table::load(d)?;
    let mut p = table.part(i)?;
    if data_is_exfat(d, p, table.is_gpt())? {
        return Err(NOT_DATA);
    }
    if new_bytes.max(old_bytes) > p.sectors * 512 || new_bytes % 4096 != 0 || old_bytes % 4096 != 0
    {
        return Err("Invalid capacity. Use fdisk resize to change partition bounds.");
    }
    p.sectors = old_bytes / 512;
    let mut plan = Plan::default();
    corefs::resize(d, p, new_bytes / 512, &mut plan)?;
    Ok(plan)
}
