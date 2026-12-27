//! FAT12, FAT16 and FAT32 volumes of USB sticks and memory cards.
//!
//! Nothing on such a volume is trusted: every number is checked before it is
//! used, a chain of clusters that runs in a circle ends with an error, and no
//! size from the disk decides how much memory is taken. `write` has everything
//! that changes a volume.

use super::datetime::dos_datetime_to_unix;
use super::lfn::{lfn_checksum, lfn_extract_chars};
use crate::fs::vfs::FsError;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

mod write;

const SECTOR: usize = 512;
/// A multiple of three, so that no entry of FAT12 lies across two windows
const WINDOW: u32 = 48;
/// The format allows 65536 entries in a folder.
const FOLDER_LIMIT: usize = 65536 * 32;
/// Folders kept in memory, and the largest one that is
const KEPT_FOLDERS: usize = 8;
const KEPT_ENTRIES: usize = 4096;
const TRANSFER: usize = 256 * SECTOR;

const DIRECTORY: u8 = 0x10;
const LABEL: u8 = 0x08;
const LONG_NAME: u8 = 0x0f;

/// The sectors of the volume, counted from its first one
pub(crate) trait Medium {
    fn read(&self, sector: u32, buf: &mut [u8]) -> bool;
    fn write(&self, sector: u32, buf: &[u8]) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Fat12,
    Fat16,
    Fat32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Node {
    /// First cluster, 0 for an empty file and for the main folder
    pub cluster: u32,
    pub size: u32,
    pub directory: bool,
    /// Unix seconds
    pub modified: u32,
    /// Read-only, hidden, system and archive bits
    pub attributes: u8,
}

pub(crate) struct Entry {
    pub name: String,
    /// The name with eight and three characters
    short: String,
    pub node: Node,
    /// Where it stands in its folder, and how many entries with parts of the
    /// long name stand before it
    at: u32,
    pieces: u8,
}

pub(crate) struct Volume<M> {
    medium: M,
    pub kind: Kind,
    sectors_per_cluster: u32,
    clusters: u32,
    first_data: u32,
    fat: u32,
    fat_sectors: u32,
    copies: u32,
    /// Sector with the noted number of free clusters, 0 if there is none
    info: u32,
    /// Fixed main folder of FAT12 and FAT16: first sector and length
    main_area: (u32, u32),
    main_cluster: u32,
    free: Option<u32>,
    window: Vec<u8>,
    window_at: Option<u32>,
    window_changed: core::ops::Range<usize>,
    /// Nothing may be written, from the beginning or after a failure
    fixed: bool,
    /// The volume is marked as being in use.
    changed: bool,
    /// The free clusters were counted, not only read from a note.
    counted: bool,
    /// It came with that mark.
    damaged: bool,
    /// Where the search for a free cluster goes on
    search: u32,
    /// First cluster of a file, number of a cluster in it, and that cluster
    places: [(u32, u32, u32); 8],
    next_place: usize,
    folders: Vec<(u32, Arc<Vec<Entry>>)>,
}

fn u16_at(buf: &[u8], at: usize) -> u32 {
    u16::from_le_bytes([buf[at], buf[at + 1]]) as u32
}

fn u32_at(buf: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]])
}

impl<M: Medium> Volume<M> {
    /// `sectors` is the size of the partition.
    pub(crate) fn open(medium: M, sectors: u64) -> Result<Self, FsError> {
        let mut boot = [0u8; SECTOR];
        if !medium.read(0, &mut boot) {
            return Err(FsError::IoError);
        }
        let unknown = || FsError::NotSupported;
        let per_cluster = boot[13] as u32;
        let reserved = u16_at(&boot, 14);
        let copies = boot[16] as u32;
        let main_entries = u16_at(&boot, 17);
        if boot[510..] != [0x55, 0xaa]
            || u16_at(&boot, 11) != SECTOR as u32
            || !per_cluster.is_power_of_two()
            || reserved == 0
            || !(1..=2).contains(&copies)
        {
            return Err(unknown());
        }
        let or = |short: u32, long: u32| if short != 0 { short } else { long };
        let total = or(u16_at(&boot, 19), u32_at(&boot, 32));
        let fat_sectors = or(u16_at(&boot, 22), u32_at(&boot, 36));
        let main_sectors = (main_entries * 32).div_ceil(SECTOR as u32);
        let main_start = copies
            .checked_mul(fat_sectors)
            .and_then(|n| n.checked_add(reserved))
            .ok_or_else(unknown)?;
        let first_data = main_start.checked_add(main_sectors).ok_or_else(unknown)?;
        if total as u64 > sectors || first_data >= total {
            return Err(unknown());
        }
        let clusters = (total - first_data) / per_cluster;
        let (kind, bits) = match clusters {
            0 => return Err(unknown()),
            1..=4084 => (Kind::Fat12, 12u64),
            4085..=65524 => (Kind::Fat16, 16),
            65525..=0x0fff_fff4 => (Kind::Fat32, 32),
            _ => return Err(unknown()),
        };
        let needed = ((clusters as u64 + 2) * bits).div_ceil(8);
        let main_cluster = if kind == Kind::Fat32 { u32_at(&boot, 44) } else { 0 };
        let main_fits = if kind == Kind::Fat32 {
            main_entries == 0 && (2..clusters + 2).contains(&main_cluster)
        } else {
            main_entries != 0
        };
        if fat_sectors as u64 * (SECTOR as u64) < needed || !main_fits {
            return Err(unknown());
        }
        let mut volume = Self {
            medium,
            kind,
            sectors_per_cluster: per_cluster,
            clusters,
            first_data,
            fat: reserved,
            fat_sectors,
            copies,
            info: 0,
            main_area: (main_start, main_sectors),
            main_cluster,
            free: None,
            window: Vec::new(),
            window_at: None,
            window_changed: 0..0,
            // Somebody uses only one of the tables, or a later format.
            fixed: kind == Kind::Fat32 && (boot[40] & 0x80 != 0 || u16_at(&boot, 42) != 0),
            changed: false,
            counted: false,
            damaged: false,
            search: 2,
            places: [(0, 0, 0); 8],
            next_place: 0,
            folders: Vec::new(),
        };
        volume.free = if kind == Kind::Fat32 {
            volume.info = Some(u16_at(&boot, 48)).filter(|sector| (1..reserved).contains(sector)).unwrap_or(0);
            volume.noted_free(volume.info)
        } else {
            Some(volume.count_free()?)
        };
        Ok(volume)
    }

    /// FAT32 notes the number of free clusters. It is only shown to people.
    fn noted_free(&self, sector: u32) -> Option<u32> {
        let mut info = [0u8; SECTOR];
        if sector == 0 || sector >= self.fat || !self.medium.read(sector, &mut info) {
            return None;
        }
        let valid = u32_at(&info, 0) == 0x4161_5252 && u32_at(&info, 484) == 0x6141_7272;
        Some(u32_at(&info, 488)).filter(|free| valid && *free <= self.clusters)
    }

    fn count_free(&mut self) -> Result<u32, FsError> {
        let mut free = 0;
        for cluster in 2..self.clusters + 2 {
            free += (self.entry(cluster)? == 0) as u32;
        }
        Ok(free)
    }

    pub(crate) fn medium(&self) -> &M {
        &self.medium
    }

    fn size(&self) -> u64 {
        self.clusters as u64 * self.cluster_bytes() as u64
    }

    /// Size of the volume and its free space in bytes. Counting takes about a
    /// second on a large stick that does not note the number.
    pub(crate) fn space(&mut self) -> (u64, u64) {
        if self.free.is_none() {
            self.free = Some(self.count_free().unwrap_or(0));
        }
        (self.size(), self.free.unwrap_or(0) as u64 * self.cluster_bytes() as u64)
    }

    fn cluster_bytes(&self) -> usize {
        self.sectors_per_cluster as usize * SECTOR
    }

    fn entry(&mut self, cluster: u32) -> Result<u32, FsError> {
        if !(2..self.clusters + 2).contains(&cluster) {
            return Err(FsError::IoError);
        }
        self.table_entry(cluster)
    }

    /// Byte of an entry in the whole table
    fn table_offset(&self, cluster: u32) -> usize {
        match self.kind {
            Kind::Fat12 => cluster as usize * 3 / 2,
            Kind::Fat16 => cluster as usize * 2,
            Kind::Fat32 => cluster as usize * 4,
        }
    }

    /// Byte of an entry in the part of the table that `table_entry` has loaded
    fn window_offset(&self, cluster: u32) -> usize {
        self.table_offset(cluster) % (WINDOW as usize * SECTOR)
    }

    fn table_entry(&mut self, cluster: u32) -> Result<u32, FsError> {
        let at = self.table_offset(cluster);
        let first = (at / SECTOR) as u32 / WINDOW * WINDOW;
        if self.window_at != Some(first) {
            self.store_window()?;
            let count = WINDOW.min(self.fat_sectors - first);
            self.window_at = None;
            self.window.resize(count as usize * SECTOR, 0);
            if !self.medium.read(self.fat + first, &mut self.window) {
                return Err(FsError::IoError);
            }
            self.window_at = Some(first);
        }
        let at = self.window_offset(cluster);
        let last = at + if self.kind == Kind::Fat32 { 4 } else { 2 };
        if last > self.window.len() {
            return Err(FsError::IoError);
        }
        Ok(match self.kind {
            Kind::Fat12 if cluster & 1 != 0 => u16_at(&self.window, at) >> 4,
            Kind::Fat12 => u16_at(&self.window, at) & 0xfff,
            Kind::Fat16 => u16_at(&self.window, at),
            Kind::Fat32 => u32_at(&self.window, at) & 0x0fff_ffff,
        })
    }

    /// The next cluster of a chain, `None` at its end
    fn next(&mut self, cluster: u32) -> Result<Option<u32>, FsError> {
        let value = self.entry(cluster)?;
        let end = match self.kind {
            Kind::Fat12 => 0xff8,
            Kind::Fat16 => 0xfff8,
            Kind::Fat32 => 0x0fff_fff8,
        };
        if value >= end {
            return Ok(None);
        }
        if !(2..self.clusters + 2).contains(&value) {
            return Err(FsError::IoError);
        }
        Ok(Some(value))
    }

    fn sector_of(&self, cluster: u32) -> Result<u32, FsError> {
        if !(2..self.clusters + 2).contains(&cluster) {
            return Err(FsError::IoError);
        }
        Ok(self.first_data + (cluster - 2) * self.sectors_per_cluster)
    }

    /// Cluster number `index` of the file that begins at `first`. Programs
    /// read a file from front to back, so begin where the last call stopped.
    fn cluster_at(&mut self, first: u32, index: u32) -> Result<u32, FsError> {
        if index >= self.clusters {
            return Err(FsError::IoError);
        }
        let known = (0..self.places.len())
            .filter(|&i| self.places[i].0 == first && first != 0 && self.places[i].1 <= index)
            .max_by_key(|&i| self.places[i].1);
        let (mut at, mut cluster) = known.map_or((0, first), |i| (self.places[i].1, self.places[i].2));
        while at < index {
            cluster = self.next(cluster)?.ok_or(FsError::IoError)?;
            at += 1;
        }
        let slot = known.unwrap_or_else(|| {
            self.next_place = (self.next_place + 1) % self.places.len();
            self.next_place
        });
        self.places[slot] = (first, index, cluster);
        Ok(cluster)
    }

    /// Read a part of a file. Returns fewer bytes only at its end.
    pub(crate) fn read(&mut self, first: u32, size: u32, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let left = (size as u64).saturating_sub(offset);
        let length = left.min(buf.len() as u64) as usize;
        let cluster_bytes = self.cluster_bytes();
        let mut done = 0;
        while done < length {
            let position = offset as usize + done;
            let index = (position / cluster_bytes) as u32;
            let inside = position % cluster_bytes;
            let mut last = self.cluster_at(first, index)?;
            let sector = self.sector_of(last)? + (inside / SECTOR) as u32;
            let skip = inside % SECTOR;
            let rest = length - done;
            if skip != 0 || rest < SECTOR {
                let mut one = [0u8; SECTOR];
                if !self.medium.read(sector, &mut one) {
                    return Err(FsError::IoError);
                }
                let count = rest.min(SECTOR - skip);
                buf[done..done + count].copy_from_slice(&one[skip..skip + count]);
                done += count;
                continue;
            }
            // Clusters that follow each other come in one transfer.
            let wanted = rest.min(TRANSFER) / SECTOR * SECTOR;
            let mut run = cluster_bytes - inside;
            while run < wanted {
                match self.next(last)? {
                    Some(next) if next == last + 1 => last = next,
                    _ => break,
                }
                run += cluster_bytes;
            }
            let count = run.min(wanted);
            if !self.medium.read(sector, &mut buf[done..done + count]) {
                return Err(FsError::IoError);
            }
            done += count;
        }
        Ok(length)
    }

    fn folder_bytes(&mut self, cluster: u32) -> Result<Vec<u8>, FsError> {
        let mut bytes = Vec::new();
        if cluster == 0 && self.kind != Kind::Fat32 {
            let (first, count) = self.main_area;
            bytes.resize(count as usize * SECTOR, 0);
            return if self.medium.read(first, &mut bytes) { Ok(bytes) } else { Err(FsError::IoError) };
        }
        let mut next = Some(if cluster == 0 { self.main_cluster } else { cluster });
        while let Some(cluster) = next {
            let at = bytes.len();
            if at >= FOLDER_LIMIT {
                return Err(FsError::IoError);
            }
            let sector = self.sector_of(cluster)?;
            bytes.resize(at + self.cluster_bytes(), 0);
            if !self.medium.read(sector, &mut bytes[at..]) {
                return Err(FsError::IoError);
            }
            // An entry that begins with 0 is the end of the folder.
            if bytes[at..].chunks_exact(32).any(|entry| entry[0] == 0) {
                break;
            }
            next = self.next(cluster)?;
        }
        Ok(bytes)
    }

    /// The entries of the folder that begins at this cluster
    pub(crate) fn folder(&mut self, cluster: u32) -> Result<Arc<Vec<Entry>>, FsError> {
        if let Some((_, entries)) = self.folders.iter().find(|(at, _)| *at == cluster) {
            return Ok(entries.clone());
        }
        let entries = Arc::new(parse(&self.folder_bytes(cluster)?, self.kind));
        if entries.len() <= KEPT_ENTRIES {
            if self.folders.len() == KEPT_FOLDERS {
                self.folders.remove(0);
            }
            self.folders.push((cluster, entries.clone()));
        }
        Ok(entries)
    }

    /// Look a path up. As in Windows, capital letters make no difference.
    pub(crate) fn find(&mut self, path: &str) -> Result<Node, FsError> {
        let mut node = Node { cluster: 0, size: 0, directory: true, modified: 0, attributes: DIRECTORY };
        for part in path.split('/').filter(|part| !matches!(*part, "" | ".")) {
            if !node.directory {
                return Err(FsError::NotADirectory);
            }
            let entries = self.folder(node.cluster)?;
            let entry = entries.iter().find(|e| same(&e.name, part));
            let entry = entry.or_else(|| entries.iter().find(|e| same(&e.short, part)));
            node = entry.ok_or(FsError::NotFound)?.node;
        }
        Ok(node)
    }

    /// The whole content of a file
    pub(crate) fn content(&mut self, node: &Node) -> Result<Vec<u8>, FsError> {
        // The size comes from the disk. It cannot be larger than the volume.
        if node.size as u64 > self.size() {
            return Err(FsError::IoError);
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(node.size as usize).map_err(|_| FsError::NoSpace)?;
        bytes.resize(node.size as usize, 0);
        self.read(node.cluster, node.size, 0, &mut bytes)?;
        Ok(bytes)
    }
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    a == b || a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}

/// Characters 0x80 to 0xff of the short names, code page 850
const CODE_PAGE: [&str; 8] = [
    "ÇüéâäàåçêëèïîìÄÅ",
    "ÉæÆôöòûùÿÖÜø£Ø×ƒ",
    "áíóúñÑªº¿®¬½¼¡«»",
    "░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐",
    "└┴┬├─┼ãÃ╚╔╩╦╠═╬¤",
    "ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀",
    "ÓßÔÒõÕµþÞÚÛÙýÝ¯´",
    "\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}",
];

fn letter(byte: u8, lower: bool) -> char {
    let c = match byte {
        0..=0x7f => byte as char,
        _ => CODE_PAGE[(byte as usize - 0x80) / 16].chars().nth(byte as usize % 16).unwrap_or('_'),
    };
    if lower { c.to_lowercase().next().unwrap_or(c) } else { c }
}

fn short_name(entry: &[u8]) -> String {
    let part = |bytes: &[u8], lower: bool| -> String {
        let end = bytes.iter().rposition(|b| *b != b' ').map_or(0, |i| i + 1);
        bytes[..end].iter().map(|b| letter(*b, lower)).collect()
    };
    let mut raw = [0u8; 11];
    raw.copy_from_slice(&entry[..11]);
    // 0xe5 at the front means a deleted file, so 5 stands for that letter.
    if raw[0] == 5 {
        raw[0] = 0xe5;
    }
    let mut name = part(&raw[..8], entry[12] & 8 != 0);
    let extension = part(&raw[8..], entry[12] & 16 != 0);
    if !extension.is_empty() {
        name.push('.');
        name.push_str(&extension);
    }
    name
}

/// A long name comes in pieces of 13 characters, the last piece first.
#[derive(Default)]
struct LongName {
    units: Vec<u16>,
    next: u8,
    checksum: u8,
    pieces: u8,
}

impl LongName {
    fn add(&mut self, entry: &[u8]) {
        let number = entry[0] & 0x3f;
        if entry[0] & 0x40 != 0 && (1..=20).contains(&number) {
            self.units = vec![0; number as usize * 13];
            self.next = number;
            self.pieces = number;
            self.checksum = entry[13];
        }
        if number == 0 || number != self.next || entry[13] != self.checksum {
            *self = Self::default();
            return;
        }
        let at = (number as usize - 1) * 13;
        self.units[at..at + 13].copy_from_slice(&lfn_extract_chars(entry));
        self.next -= 1;
    }

    /// The name, if it is complete and belongs to this entry
    fn take(&mut self, entry: &[u8]) -> Option<(String, u8)> {
        let long = core::mem::take(self);
        if long.units.is_empty() || long.next != 0 || long.checksum != lfn_checksum(&entry[..11]) {
            return None;
        }
        let end = long.units.iter().position(|u| *u == 0).unwrap_or(long.units.len());
        let name = char::decode_utf16(long.units[..end].iter().copied()).map(|c| c.unwrap_or('\u{fffd}')).collect();
        Some((name, long.pieces))
    }
}

/// A name that a path can contain
fn usable(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(|c: char| c == '/' || c < ' ')
}

fn parse(bytes: &[u8], kind: Kind) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut long = LongName::default();
    for (index, entry) in bytes.chunks_exact(32).enumerate() {
        let attributes = entry[11];
        match entry[0] {
            0 => break,
            0xe5 => {
                long = LongName::default();
                continue;
            }
            _ if attributes & 0x3f == LONG_NAME => {
                long.add(entry);
                continue;
            }
            _ => {}
        }
        let (name, pieces) = long.take(entry).unzip();
        let short = short_name(entry);
        if attributes & LABEL != 0 || !usable(&short) {
            continue;
        }
        // Only FAT32 has the upper half, others may keep something else there.
        let high = if kind == Kind::Fat32 { u16_at(entry, 20) } else { 0 };
        let directory = attributes & DIRECTORY != 0;
        let cluster = high << 16 | u16_at(entry, 26);
        // 0 is the main folder. Inside of itself it would never end.
        if directory && cluster == 0 {
            continue;
        }
        entries.push(Entry {
            name: name.filter(|name| usable(name)).unwrap_or_else(|| short.clone()),
            short,
            at: index as u32 * 32,
            pieces: pieces.unwrap_or(0),
            node: Node {
                cluster,
                size: if directory { 0 } else { u32_at(entry, 28) },
                directory,
                modified: dos_datetime_to_unix(u16_at(entry, 24) as u16, u16_at(entry, 22) as u16),
                attributes,
            },
        });
    }
    entries
}
