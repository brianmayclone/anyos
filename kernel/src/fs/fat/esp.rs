//! Update access to the FAT16 ESP produced by mkimage. Firmware and the
//! active kernel are never opened for writing. The updater builds a separate
//! file, verifies it, then publishes it by changing one directory sector.
//! This avoids delete-then-create and leaves the block-cache guard intact.

use super::{dir::FoundEntry, FatFs, FatType};
#[cfg(target_arch = "x86_64")]
use crate::drivers::storage;
use crate::fs::file::{DirEntry, FileFlags, FileType};
use crate::fs::vfs::{FsError, StatFs};
use alloc::{format, vec, vec::Vec};

pub(crate) struct Esp {
    fs: FatFs,
    sectors: u32,
    system: u32,
    efi_boot: u32,
    // Offline, the kernel changes in one step like the boot loader.
    update_device: Option<u8>,
    writable: bool,
    next_free: u32,
}

const ACTIVE: &str = "kernel.bin";
const BACKUP: &str = "kernel.bak";
const STAGING: &str = "kernel.new";

const LOADER: &str = "BOOTX64.EFI";
const LOADER_BACKUP: &str = "bootx64.bak";
const LOADER_STAGING: &str = "bootx64.new";

const KERNELS: [&str; 3] = [ACTIVE, BACKUP, STAGING];
const LOADERS: [&str; 3] = [LOADER, LOADER_BACKUP, LOADER_STAGING];

/// Whether a path, relative to the volume, belongs to anyOS.
fn ours(path: &str) -> bool {
    let is = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    match path.trim_matches('/').rsplit_once('/') {
        None => ["", "EFI", "System"].iter().any(|name| is(path.trim_matches('/'), name)),
        Some((dir, name)) => {
            (is(dir, "EFI") && is(name, "BOOT"))
                || (is(dir, "EFI/BOOT") && LOADERS.iter().any(|n| is(n, name)))
                || (is(dir, "System") && KERNELS.iter().any(|n| is(n, name)))
        }
    }
}

/// Checks what belongs to anyOS before anything follows it in the FAT.
struct Own<'a> {
    fs: &'a FatFs,
    seen: Vec<bool>,
}

impl Own<'_> {
    /// Take the next cluster of a chain. No cluster belongs to two files.
    fn take(&mut self, c: u32) -> Result<u32, FsError> {
        if c < 2 || self.seen.get(c as usize) != Some(&false) {
            return Err(FsError::IoError);
        }
        self.seen[c as usize] = true;
        self.fs.read_fat_entry(c)
    }

    /// The entry with this name. Two of them, also with a short name or in
    /// other letters, would leave open which one the firmware starts.
    fn entry(&self, raw: &[u8], name: &str) -> Result<Option<FoundEntry>, FsError> {
        let found = self.fs.find_entry_in_buf(raw, name);
        if let Some(entry) = &found {
            let mut rest = raw.to_vec();
            rest[entry.offset] = 0xe5;
            if self.fs.find_entry_in_buf(&rest, name).is_some() {
                return Err(FsError::NotSupported);
            }
        }
        Ok(found)
    }

    fn directory(&mut self, raw: &[u8], name: &str) -> Result<(usize, u32), FsError> {
        let entry = self.entry(raw, name)?.ok_or(FsError::NotFound)?;
        if !entry.is_dir {
            return Err(FsError::NotADirectory);
        }
        let mut c = self.take(entry.cluster)?;
        while !self.fs.is_eoc(c) {
            c = self.take(c)?;
        }
        Ok((entry.offset, entry.cluster))
    }

    /// Where the entries of these files are. `backup`: the second one can
    /// start the computer, too.
    fn files(&mut self, raw: &[u8], names: [&str; 3], backup: bool) -> Result<Vec<usize>, FsError> {
        let unit = self.fs.sectors_per_cluster * 512;
        let mut at = Vec::new();
        let mut bootable = false;
        for (index, name) in names.into_iter().enumerate() {
            let Some(entry) = self.entry(raw, name)? else { continue };
            // An update changes one sector of the directory.
            if entry.is_dir || entry.offset >= 512 {
                return Err(FsError::NotSupported);
            }
            let mut c = entry.cluster;
            for _ in 0..entry.size.div_ceil(unit) {
                c = self.take(c)?;
            }
            if if entry.size == 0 { c != 0 } else { !self.fs.is_eoc(c) } {
                return Err(FsError::IoError);
            }
            bootable |= entry.size > 0 && (index == 0 || (backup && index == 1));
            at.push(entry.offset);
        }
        if bootable { Ok(at) } else { Err(FsError::NotFound) }
    }

    /// No other entry of this directory starts in a cluster of ours.
    fn apart_from(&self, raw: &[u8], own: &[usize]) -> Result<(), FsError> {
        for (i, slot) in raw.chunks_exact(32).enumerate().take_while(|(_, slot)| slot[0] != 0) {
            let skip = matches!(slot[0], 0xe5 | b'.') || slot[11] & 8 != 0 || own.contains(&(i * 32));
            let first = u16::from_le_bytes([slot[26], slot[27]]);
            if !skip && self.seen.get(first as usize) == Some(&true) {
                return Err(FsError::IoError);
            }
        }
        Ok(())
    }

    fn no_chain_from_outside(&self) -> Result<(), FsError> {
        for c in (2..self.seen.len()).filter(|&c| !self.seen[c]) {
            if self.seen.get(self.fs.read_fat_entry(c as u32)? as usize) == Some(&true) {
                return Err(FsError::IoError);
            }
        }
        Ok(())
    }
}

impl Esp {
    fn update_name<'a>(&self, path: &'a str) -> Result<(u32, &'a str), FsError> {
        if !crate::task::scheduler::current_thread_is_root() {
            return Err(FsError::PermissionDenied);
        }
        if let Some(name @ (ACTIVE | BACKUP | STAGING)) = path.strip_prefix("/System/") {
            return Ok((self.system, name));
        }
        if let Some(name @ (LOADER | LOADER_BACKUP | LOADER_STAGING)) = path.strip_prefix("/EFI/BOOT/") {
            return Ok((self.efi_boot, name));
        }
        Err(FsError::PermissionDenied)
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn for_upgrade(mut self, id: u8) -> Result<Self, FsError> {
        // Do not repair a damaged installation or work on divergent FATs.
        if !self.writable
            || !matches!(
                self.fs.lookup("/System/kernel.bin"),
                Ok((_, FileType::Regular, 1..))
            )
        {
            return Err(FsError::NotSupported);
        }
        self.update_device = Some(id);
        Ok(self)
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn probe(disk: u8, start: u32, sectors: u32) -> Result<Self, FsError> {
        let mut b = [0u8; 512];
        if !storage::read_sectors_on_disk(disk, start, 1, &mut b) {
            return Err(FsError::IoError);
        }
        // Exact mkimage geometry, including the hidden-sector offset, volume
        // label and OEM. The boot volume of another system is never mounted.
        let word = |i| u16::from_le_bytes([b[i], b[i + 1]]) as u32;
        let long = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let fat = word(22);
        let spc = b[13] as u32;
        let data = 1 + 2 * fat + 32;
        if &b[3..11] != b"ANYOS   "
            || &b[43..62] != b"ANYOS      FAT16   "
            || b[510..] != [0x55, 0xaa]
            || word(11) != 512
            || word(14) != 1
            || b[16] != 2
            || word(17) != 512
            || long(28) != start
            || word(19) != 0
            || long(32) != sectors
            || !spc.is_power_of_two()
            || spc > 128
            || sectors <= data
            || fat > 256
            || start.checked_add(sectors).is_none()
        {
            return Err(FsError::NotSupported);
        }
        let clusters = (sectors - data) / spc;
        if !(4085..65525).contains(&clusters) || clusters + 2 > fat * 256 {
            return Err(FsError::NotSupported);
        }
        let fs = FatFs::new(u32::from(disk), start)?;
        if fs.fat_type != FatType::Fat16 || fs.total_clusters != clusters {
            return Err(FsError::NotSupported);
        }
        // Clusters of the files and directories that belong to anyOS
        let mut own = Own { fs: &fs, seen: vec![false; clusters as usize + 2] };
        let root = fs.read_dir_raw(0)?;
        let (efi_at, efi) = own.directory(&root, "EFI")?;
        let efi_raw = fs.read_dir_raw(efi)?;
        let (boot_at, efi_boot) = own.directory(&efi_raw, "BOOT")?;
        let (system_at, system) = own.directory(&root, "System")?;
        let (boot_raw, system_raw) = (fs.read_dir_raw(efi_boot)?, fs.read_dir_raw(system)?);
        let loaders = own.files(&boot_raw, LOADERS, false)?;
        let kernels = own.files(&system_raw, KERNELS, true)?;
        // Windows and the firmware put their own files next to ours. They stay
        // as they are, and nobody sees them here. But none next to ours may
        // share clusters with a file that an update replaces. Deeper folders
        // of others are not read: a damaged entry in there, or one that points
        // to a free cluster, stays unnoticed.
        own.apart_from(&root, &[efi_at, system_at])?;
        own.apart_from(&efi_raw, &[boot_at])?;
        own.apart_from(&boot_raw, &loaders)?;
        own.apart_from(&system_raw, &kernels)?;
        own.no_chain_from_outside()?;
        let mut mirror = vec![0u8; fat as usize * 512];
        fs.read_sectors(1 + fat, fat, &mut mirror)?;
        let writable = mirror == fs.fat_cache;
        if !writable {
            crate::serial_println!("  ESP: FAT copies disagree, mounting read-only");
        }
        Ok(Self {
            fs,
            sectors,
            system,
            efi_boot,
            update_device: None,
            writable,
            next_free: 2,
        })
    }

    pub(crate) fn disk(&self) -> u8 {
        self.fs.device_id as u8
    }

    /// To read one of our files or directories. Everything else on the volume
    /// stays out of sight.
    pub(crate) fn reader(&self, path: &str) -> Result<&FatFs, FsError> {
        if ours(path) { Ok(&self.fs) } else { Err(FsError::NotFound) }
    }

    pub(crate) fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let fs = self.reader(path)?;
        let (inode, kind, _) = fs.lookup(path)?;
        if kind != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        let mut entries = fs.read_dir(inode)?;
        let path = path.trim_end_matches('/');
        entries.retain(|e| matches!(e.name.as_str(), "." | "..") || ours(&format!("{path}/{}", e.name)));
        Ok(entries)
    }

    pub(crate) fn stats(&self) -> StatFs {
        let unit = self.fs.sectors_per_cluster as u64 * 512;
        let free = (2..self.fs.total_clusters + 2)
            .filter(|&c| matches!(self.fs.read_fat_entry(c), Ok(0)))
            .count();
        StatFs {
            total_bytes: self.fs.total_clusters as u64 * unit,
            free_bytes: free as u64 * unit,
            used_bytes: (self.fs.total_clusters as u64 - free as u64) * unit,
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn permits(&self, lba: u32, count: u32) -> bool {
        let start = self.fs.partition_start_lba;
        self.writable
            && self.update_device.is_none_or(|id| {
                storage::blockdev::get_device(id).is_some_and(|dev| {
                    dev.disk_id as u32 == self.fs.device_id
                        && dev.start_lba == u64::from(start)
                        && dev.size_sectors == u64::from(self.sectors)
                })
            })
            && lba > start
            && count > 0
            && count <= self.sectors
            && lba - start <= self.sectors - count
    }

    // Only this module owns a validated ESP. Stop all further writes on an
    // I/O error because the cached FAT might differ from persistent media.
    #[cfg(target_arch = "x86_64")]
    fn put(&mut self, rel: u32, buf: &[u8]) -> Result<(), FsError> {
        let lba = self
            .fs
            .partition_start_lba
            .checked_add(rel)
            .ok_or(FsError::IoError)?;
        if !storage::write_esp_sectors(self, lba, buf) {
            self.writable = false;
            return Err(FsError::IoError);
        }
        Ok(())
    }

    #[cfg(not(target_arch = "x86_64"))]
    fn put(&mut self, _rel: u32, _buf: &[u8]) -> Result<(), FsError> {
        Err(FsError::NotSupported)
    }

    pub(crate) fn flush(&mut self) -> Result<(), FsError> {
        #[cfg(target_arch = "x86_64")]
        if storage::flush_disk_checked(self.fs.device_id as u8) {
            return Ok(());
        }
        self.writable = false;
        Err(FsError::IoError)
    }

    fn directory(&self, dir: u32) -> Result<[u8; 512], FsError> {
        if !self.writable {
            return Err(FsError::PermissionDenied);
        }
        let mut buf = [0; 512];
        self.fs
            .read_sectors(self.fs.cluster_to_lba(dir), 1, &mut buf)?;
        Ok(buf)
    }

    fn publish(&mut self, dir: u32, buf: &[u8; 512]) -> Result<(), FsError> {
        self.put(self.fs.cluster_to_lba(dir), buf)?;
        self.flush()
    }

    /// The caller has either finished writing the data or already removed
    /// these clusters from the directory. Batch both mirrored FAT writes.
    fn change_chain(&mut self, chain: &[u32], free: bool) -> Result<(), FsError> {
        if chain.is_empty() {
            return Ok(());
        }
        let mut first = u32::MAX;
        let mut last = 0;
        for (i, &c) in chain.iter().enumerate() {
            let val = if free {
                self.next_free = self.next_free.min(c);
                0
            } else {
                chain.get(i + 1).copied().unwrap_or(0xffff)
            };
            let off = c as usize * 2;
            self.fs.fat_cache[off..off + 2].copy_from_slice(&(val as u16).to_le_bytes());
            first = first.min(c / 256);
            last = last.max(c / 256);
        }
        let data = self.fs.fat_cache[first as usize * 512..(last as usize + 1) * 512].to_vec();
        self.put(1 + first, &data)?;
        self.put(1 + self.fs.fat_size + first, &data)?;
        self.flush()
    }

    fn release(&mut self, mut c: u32) -> Result<(), FsError> {
        let mut chain = Vec::new();
        while c >= 2 && !self.fs.is_eoc(c) {
            if chain.len() >= self.fs.total_clusters as usize || c >= self.fs.total_clusters + 2 {
                return Err(FsError::IoError);
            }
            chain.push(c);
            c = self.fs.read_fat_entry(c)?;
        }
        self.change_chain(&chain, true)
    }

    fn set_name(buf: &mut [u8], name: &str) {
        let (base, ext) = name.split_once('.').unwrap();
        buf[..8].fill(b' ');
        buf[..base.len()].copy_from_slice(base.as_bytes());
        buf[..8].make_ascii_uppercase();
        buf[8..11].copy_from_slice(ext.as_bytes());
        buf[8..11].make_ascii_uppercase();
        buf[11] = 0x20;
        buf[12] = if name == LOADER { 0 } else { 0x18 };
    }

    pub(crate) fn open(
        &mut self,
        path: &str,
        flags: FileFlags,
    ) -> Result<(u32, FileType, u32), FsError> {
        if !flags.write && !flags.create && !flags.truncate && !flags.append {
            return self.reader(path)?.lookup(path);
        }
        let (directory, name) = self.update_name(path)?;
        if !matches!(name, STAGING | LOADER_STAGING) || !flags.write {
            return Err(FsError::PermissionDenied);
        }
        let mut buf = self.directory(directory)?;
        let rec = self.fs.find_entry_in_buf(&buf, name);
        let (at, old) = if let Some(r) = rec {
            if !flags.truncate {
                return Ok((r.cluster, FileType::Regular, r.size));
            }
            (r.offset, r.cluster)
        } else if flags.create {
            let at = buf
                .chunks_exact(32)
                .position(|slot| matches!(slot[0], 0 | 0xe5))
                .ok_or(FsError::NoSpace)?
                * 32;
            // The first unused slot ends the directory, whatever is behind it.
            if buf[at] == 0 {
                match buf.get_mut(at + 32) {
                    Some(next) => *next = 0,
                    None if self.fs.read_dir_raw(directory)?.get(512).is_some_and(|&b| b != 0) => {
                        return Err(FsError::NoSpace);
                    }
                    None => {}
                }
            }
            buf[at..at + 32].fill(0);
            Self::set_name(&mut buf[at..], name);
            (at, 0)
        } else {
            return Err(FsError::NotFound);
        };
        buf[at + 26..at + 32].fill(0);
        self.publish(directory, &buf)?;
        self.release(old)?;
        Ok((0, FileType::Regular, 0))
    }

    pub(crate) fn delete(&mut self, path: &str) -> Result<(), FsError> {
        let (directory, name) = self.update_name(path)?;
        if matches!(name, ACTIVE | LOADER) {
            return Err(FsError::PermissionDenied);
        }
        let mut buf = self.directory(directory)?;
        if matches!(name, BACKUP | LOADER_BACKUP)
            && self
                .fs
                .find_entry_in_buf(&buf, if name == BACKUP { ACTIVE } else { LOADER })
                .is_none()
        {
            return Err(FsError::PermissionDenied);
        }
        let r = self
            .fs
            .find_entry_in_buf(&buf, name)
            .ok_or(FsError::NotFound)?;
        for off in (r.lfn_start.unwrap_or(r.offset)..=r.offset).step_by(32) {
            buf[off] = 0xe5;
        }
        self.publish(directory, &buf)?;
        self.release(r.cluster)
    }

    pub(crate) fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let (directory, old) = self.update_name(from)?;
        let (target, new) = self.update_name(to)?;
        if directory != target {
            return Err(FsError::PermissionDenied);
        }
        // The firmware starts nothing but the loader, so its name is never
        // without a file. The running system keeps two renames for the kernel.
        let swap = self.update_device.is_some() || directory == self.efi_boot;
        let allowed = if swap {
            matches!(
                (old, new),
                (BACKUP | STAGING, ACTIVE) | (LOADER_BACKUP | LOADER_STAGING, LOADER)
            )
        } else {
            matches!(
                (old, new),
                (ACTIVE, BACKUP) | (BACKUP, ACTIVE) | (STAGING, ACTIVE)
            )
        };
        if !allowed {
            return Err(FsError::PermissionDenied);
        }
        let mut buf = self.directory(directory)?;
        let src = self
            .fs
            .find_entry_in_buf(&buf, old)
            .ok_or(FsError::NotFound)?;
        if src.size == 0 {
            return Err(FsError::InvalidPath);
        }
        if swap {
            // Publish both names in the same sector. Rolling back swaps the
            // backup with the current file, never removing the boot path.
            let backup = if new == ACTIVE { BACKUP } else { LOADER_BACKUP };
            if old != backup && self.fs.find_entry_in_buf(&buf, backup).is_some() {
                return Err(FsError::AlreadyExists);
            }
            let active = self
                .fs
                .find_entry_in_buf(&buf, new)
                .ok_or(FsError::NotFound)?;
            if active.offset == src.offset || active.is_dir || active.size == 0 {
                return Err(FsError::IoError);
            }
            for off in (active.lfn_start.unwrap_or(active.offset)..active.offset).step_by(32) {
                buf[off] = 0xe5;
            }
            Self::set_name(&mut buf[active.offset..], backup);
        } else if self.fs.find_entry_in_buf(&buf, new).is_some() {
            return Err(FsError::AlreadyExists);
        }
        // The original mkimage entry uses VFAT plus an alias. Both that
        // entry and its replacement fit the same 512-byte directory sector.
        for off in (src.lfn_start.unwrap_or(src.offset)..src.offset).step_by(32) {
            buf[off] = 0xe5;
        }
        Self::set_name(&mut buf[src.offset..], new);
        self.publish(directory, &buf)
    }

    /// Sequential writes only. Revalidate path, allocation and current
    /// file length under the volume lock before modifying the chain.
    pub(crate) fn append(
        &mut self,
        path: &str,
        inode: u32,
        pos: u64,
        data: &[u8],
    ) -> Result<u32, FsError> {
        let (directory, name) = self.update_name(path)?;
        if !matches!(name, STAGING | LOADER_STAGING) {
            return Err(FsError::PermissionDenied);
        }
        let mut dir = self.directory(directory)?;
        let rec = self
            .fs
            .find_entry_in_buf(&dir, name)
            .ok_or(FsError::NotFound)?;
        if rec.cluster != inode || pos != rec.size as u64 {
            return Err(FsError::BadFd);
        }
        if data.is_empty() {
            return Ok(inode);
        }
        let size = u32::try_from(pos + data.len() as u64).map_err(|_| FsError::NoSpace)?;
        let unit = self.fs.sectors_per_cluster * 512;
        let extra = size.div_ceil(unit) - rec.size.div_ceil(unit);
        let mut chain = Vec::new();
        let mut tail = inode;
        if tail != 0 {
            for _ in 1..rec.size.div_ceil(unit) {
                tail = self.fs.next_cluster(tail).ok_or(FsError::IoError)?;
            }
            chain.push(tail);
        }
        let mut c = self.next_free;
        for _ in 0..extra {
            while c < self.fs.total_clusters + 2 && self.fs.read_fat_entry(c)? != 0 {
                c += 1;
            }
            if c >= self.fs.total_clusters + 2 {
                return Err(FsError::NoSpace);
            }
            chain.push(c);
            c += 1;
        }
        let mut i = usize::from(inode != 0 && rec.size % unit == 0);
        let mut skip = (rec.size % unit) as usize;
        let mut rest = data;
        while !rest.is_empty() {
            let start = chain[i];
            let mut end = i + 1;
            while end < chain.len() && chain[end] == chain[end - 1] + 1 && end - i < 128 {
                end += 1;
            }
            let n = (end - i) * unit as usize;
            let used = rest.len().min(n - skip);
            let lba = self.fs.cluster_to_lba(start);
            if skip == 0 && n == used {
                self.put(lba, &rest[..used])?;
            } else {
                let mut scratch = vec![0; n];
                if skip > 0 {
                    self.fs.read_cluster(start, &mut scratch)?;
                }
                scratch[skip..skip + used].copy_from_slice(&rest[..used]);
                self.put(lba, &scratch)?;
            }
            rest = &rest[used..];
            i = end;
            skip = 0;
        }
        if extra > 0 {
            self.change_chain(&chain, false)?;
            self.next_free = c;
        } else {
            self.flush()?;
        }
        let first = if inode == 0 { chain[0] } else { inode };
        let off = rec.offset + 26;
        dir[off..off + 2].copy_from_slice(&(first as u16).to_le_bytes());
        dir[off + 2..off + 6].copy_from_slice(&size.to_le_bytes());
        self.publish(directory, &dir)?;
        Ok(first)
    }
}
