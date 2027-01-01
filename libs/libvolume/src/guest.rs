//! anyOS adapter. Never treat a physical disk number as a block device ID.
use super::*;
use anyos_std::{fs, ipc, process, sys};
use table::{Edit, Layout, Table};

const CHANGED: &str = "The device changed. Refresh and try again.";
const LIVE: &str = "Unmount every volume on this disk before editing.";
const RESCAN: &str = "Saved. Disk rescan failed. Reboot before using this disk.";

/// Run a partition formatter and return its diagnostic to Disk Utility or Setup.
pub fn run_formatter(fs: &str, device_id: u32, label: &str) -> core::result::Result<(), String> {
    let path = match fs {
        "exfat" => "/System/sbin/mkfs.exfat",
        _ => return Err(String::from("Unknown filesystem.")),
    };
    let pipe = ipc::pipe_create(&format!("mkfs-{}", process::getpid()));
    if pipe == 0 || pipe == u32::MAX {
        return Err(String::from("Could not open formatter output."));
    }
    let args = format!("{path} --device {device_id} --label {label}");
    let tid = process::spawn_piped(path, &args, pipe);
    if tid == 0 || tid == u32::MAX {
        ipc::pipe_close(pipe);
        return Err(format!("Could not start mkfs.{fs}."));
    }

    let mut output = Vec::new();
    let mut buffer = [0u8; 512];
    let status = loop {
        let status = process::try_waitpid(tid);
        loop {
            let n = ipc::pipe_read(pipe, &mut buffer) as usize;
            if n == 0 || n > buffer.len() {
                break;
            }
            output.extend_from_slice(&buffer[..n]);
            if output.len() > 2048 {
                output.drain(..output.len() - 2048);
            }
        }
        if status != process::STILL_RUNNING && status != process::STOPPED {
            break status;
        }
        process::sleep(20);
    };
    ipc::pipe_close(pipe);
    if status == 0 {
        return Ok(());
    }
    let output = String::from_utf8_lossy(&output);
    Err(output.lines().rev().find(|line| line.starts_with("mkfs."))
        .map(String::from)
        .unwrap_or_else(|| format!("mkfs.{fs} exited with status {status}.")))
}

pub fn inventory() -> Result<Vec<Device>> {
    let mut records = vec![0; RECORD * MAX_DEVICES];
    let count = sys::disk_list(&mut records);
    let mut mounts = vec![0; 65536];
    let size = fs::list_mounts(&mut mounts) as usize;
    if size == 0 || size >= mounts.len() - 1 {
        return Err("Cannot verify mounts.");
    }
    let list = decode(
        &records,
        count,
        core::str::from_utf8(&mounts[..size]).map_err(|_| "Invalid mount list")?,
    )?;
    for (i, d) in list.iter().enumerate() {
        if list[..i]
            .iter()
            .any(|a| a.id == d.id || (a.disk == d.disk && a.index == d.index))
        {
            return Err(CHANGED);
        }
    }
    Ok(list)
}

/// Only the live installer may override the protection of foreign boot
/// partitions. Recheck the identity and all mounts again before applying.
pub fn setup_target(dev: &Device) -> bool {
    if process::getuid() != 0 || dev.sectors == 0 { return false; }
    let mut records = vec![0; RECORD * MAX_DEVICES];
    let count = sys::disk_list(&mut records) as usize;
    count <= MAX_DEVICES && records[..count * RECORD].chunks_exact(RECORD).any(|b| {
        b[0] == dev.id && b[1] == dev.disk && b[2] == dev.index.unwrap_or(255)
            && b[5] == 0 && b[6] == 1 && u64le(b, 8) == dev.start && u64le(b, 16) == dev.sectors
    })
}

pub fn setup_disk(dev: &Device) -> Result<Raw> {
    let list = inventory()?;
    if !setup_target(dev) || !list.contains(dev) || dev.index.is_some() {
        return Err(CHANGED);
    }
    if list.iter().any(|d| d.disk == dev.disk && d.mount.is_some()) {
        return Err(LIVE);
    }
    Raw::from_disk(dev)
}

pub struct Raw(Device);
impl Raw {
    pub fn from_disk(d: &Device) -> Result<Self> {
        if d.index.is_some() || d.start != 0 || d.sectors == 0 {
            return Err("Select a physical disk");
        }
        Ok(Self(d.clone()))
    }
    fn check(&self, lba: u64, n: usize) -> Result<()> {
        if n % 512 != 0
            || lba
                .checked_add((n / 512) as u64)
                .is_none_or(|end| end > self.sectors().min(1u64 << 32))
        {
            return Err(IO);
        }
        Ok(())
    }
}
impl Disk for Raw {
    fn sectors(&self) -> u64 {
        self.0.sectors
    }
    fn read(&self, mut lba: u64, data: &mut [u8]) -> Result<()> {
        self.check(lba, data.len())?;
        for bytes in data.chunks_mut(65536) {
            let count = (bytes.len() / 512) as u32;
            if sys::disk_read(self.0.id as u32, lba, count, bytes) != count {
                return Err(IO);
            }
            lba += count as u64;
        }
        Ok(())
    }
    fn write(&mut self, mut lba: u64, data: &[u8]) -> Result<()> {
        self.check(lba, data.len())?;
        for bytes in data.chunks(65536) {
            let count = (bytes.len() / 512) as u32;
            if sys::disk_write(self.0.id as u32, lba, count, bytes) != count {
                return Err(IO);
            }
            lba += count as u64;
        }
        Ok(())
    }
    fn sync(&self) -> Result<()> {
        fs::sync();
        Ok(())
    }
}

/// The partitions of a disk, for every account. `None` if they cannot be edited.
pub fn layout(disk: &Device) -> Option<Layout> {
    if process::getuid() == 0 {
        return Raw::from_disk(disk).and_then(|raw| Table::load(&raw)).ok().map(|t| t.layout());
    }
    let mut head = [0; 512];
    if disk.index.is_some() || sys::disk_read(disk.id as u32, 0, 1, &mut head) != 1 || head[510..] != [0x55, 0xaa] {
        return None;
    }
    let gpt = head[446..510].chunks_exact(16).any(|e| e[4] == 0xee);
    let mut rows = vec![0; 32 * 128];
    let count = sys::disk_partitions(disk.disk as u32, &mut rows) as usize;
    // Without partitions only a GPT is surely a table and not a volume.
    if count > 128 || count == 0 && !gpt {
        return None;
    }
    Layout::listed(&rows[..count * 32], disk.sectors, gpt)
}

pub fn probe(dev: &Device) -> &'static str {
    let mut boot = [0; 512];
    if dev.sectors < 9 || sys::disk_read(dev.id as u32, 0, 1, &mut boot) != 1 {
        return "Unknown";
    }
    if &boot[3..11] == b"EXFAT   " {
        "exFAT"
    } else if &boot[3..11] == b"NTFS    " {
        "NTFS"
    } else if &boot[54..57] == b"FAT" || &boot[82..85] == b"FAT" {
        "FAT"
    } else {
        "Unknown"
    }
}

/// Link an operation to the inventory selected by the user. Re-read all
/// sibling extents before committing so a stale partition number cannot
/// silently refer to a different extent.
pub fn offline(dev: &Device) -> Result<Raw> {
    if process::getuid() != 0 {
        return Err("Administrator access is required.");
    }
    let list = inventory()?;
    if !list.contains(dev) {
        return Err(CHANGED);
    }
    let disk = list
        .iter()
        .find(|e| e.disk == dev.disk && e.index.is_none())
        .ok_or(CHANGED)?;
    if list
        .iter()
        .any(|e| e.disk == disk.disk && e.mount.is_some())
    {
        return Err(LIVE);
    }
    let raw = Raw::from_disk(disk)?;
    let table = Table::load(&raw)?;
    let mut n = 0;
    for part in list.iter().filter(|e| e.disk == dev.disk) {
        if let Some(i) = part.index {
            let p = table.part(i)?;
            if p.start != part.start || p.sectors != part.sectors {
                return Err(CHANGED);
            }
            n += 1;
        }
    }
    if n != table.parts.len() {
        return Err(CHANGED);
    }
    Ok(raw)
}

pub fn commit(dev: &Device, plan: Plan) -> Result<()> {
    let disk = offline(dev)?;
    apply_checked(dev, disk, plan)
}

pub fn apply_setup(dev: &Device, plan: Plan) -> Result<()> {
    let disk = setup_disk(dev)?;
    apply_checked(dev, disk, plan)
}

fn apply_checked(dev: &Device, mut disk: Raw, plan: Plan) -> Result<()> {
    plan.apply(&mut disk)?;
    let table = Table::load(&disk).map_err(|_| RESCAN)?;
    if sys::partition_rescan(dev.disk as u32) as usize != table.parts.len() {
        return Err(RESCAN);
    }
    let list = inventory().map_err(|_| RESCAN)?;
    for p in table.parts {
        if !list.iter().any(|d| {
            d.disk == dev.disk
                && d.index == Some(p.index)
                && d.start == p.start
                && d.sectors == p.sectors
        }) {
            return Err(RESCAN);
        }
    }
    Ok(())
}

pub fn format_target(id: u32, kind: u8) -> Result<Device> {
    let dev = inventory()?
        .into_iter()
        .find(|e| e.id as u32 == id)
        .ok_or("Device not found.")?;
    let disk = offline(&dev)?;
    let table = Table::load(&disk)?;
    match dev.index {
        Some(i)
            if table.part(i)?.protected
                || (table.part(i)?.active && table.part(i)?.kind != kind) =>
        {
            return Err("Protected system partition.")
        }
        None if !table.parts.is_empty() => {
            return Err("Choose a partition instead of its parent disk.")
        }
        _ => {}
    }
    Ok(dev)
}

/// Call only after formatting succeeds. GPT keeps its data GUID. A
/// correctly typed MBR partition (including the install target) needs no
/// rescan, and keeps its ID, boot flag and CHS bytes.
pub fn finish_format(dev: &Device, kind: u8) -> Result<()> {
    fs::sync();
    if probe(dev) != "exFAT" {
        return Err("Could not verify the new filesystem.");
    }
    if let Some(i) = dev.index {
        let disk = offline(dev)?;
        let t = Table::load(&disk)?;
        if !t.is_gpt() && t.part(i)?.kind != kind {
            commit(dev, prepare(&disk, Edit::Kind(i, kind))?)?;
        }
    }
    Ok(())
}
