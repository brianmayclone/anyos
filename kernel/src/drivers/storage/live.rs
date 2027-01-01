// SPDX-License-Identifier: MIT
//! The disk of the live system: a volume on the installer medium that can be
//! written. Reads come from the medium. A block that is written moves to the
//! store, which is memory, a free part of the stick, or a file on another disk.
//!
//! The medium has the volume only as far as it is in use, `Segment` tells where.
//! Everything between reads as zeros.
//!
//! What a store on a disk contains:
//!   - block 0: `Header`
//!   - the map: for every slot the number of its block plus one, or 0
//!   - the slots, one block each
//! Changes of the map go to the disk with a flush, after the content they refer
//! to. A slot that is given back is used again only after that. So the store on
//! the disk always is the volume as of a flush, plus what was overwritten in
//! place since, exactly like a real disk that loses its power.
use super::optical::Drive;
use super::{blockdev, Attachment, IO_OP_READ, IO_OP_WRITE};
use crate::fs::iso9660::Iso9660Fs;
use crate::fs::vfs::FsError;
use crate::memory::{address::PhysAddr, physical, physmap};
use crate::sync::mutex::Mutex;
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

pub(crate) mod place;
#[cfg(feature = "kunit")]
pub(crate) mod test;

/// Bytes of a block, and the sectors and ISO blocks in it
pub(crate) const BLOCK: usize = 4096;
const SECTORS: u32 = 8;
const DISC_BLOCKS: u32 = 2;
/// Describes the volume, in the root directory of the medium
const DESCRIPTION: &str = "/live.map";
const DESCRIPTION_MAGIC: &[u8; 8] = b"ANYLIVE1";
/// 64 GiB, for damaged descriptions
const MAX_BLOCKS: u32 = 16 << 20;

const STORE_MAGIC: &[u8; 8] = b"ANYSTOR1";
/// A store that `livedata` or this module has made and nobody has used yet
const NEW_STORE_MAGIC: &[u8; 8] = b"ANYSTOR0";
const MIN_STORE_BLOCKS: u32 = (64 << 20) / BLOCK as u32;
const MAX_STORE_BLOCKS: u32 = MAX_BLOCKS / 2;
/// Map entries in a sector
const ENTRIES: u32 = 128;

/// Programs get no more space when only this is left. The rest is for what is
/// already on its way, and for the tables of the file system.
const MARGIN: u32 = (48 << 20) / BLOCK as u32;
/// Memory that has to stay free for everything else
const FREE_MEMORY: usize = (96 << 20) / BLOCK;
const MAX_MEMORY: usize = (8usize << 30) / BLOCK;

/// Consecutive blocks of the volume that are on the medium
#[derive(Clone, Copy, Debug, PartialEq)]
struct Segment {
    start: u32,
    count: u32,
    /// Position on the medium in units of 2048 bytes
    disc: u32,
}

#[derive(Clone, Copy)]
enum Medium {
    Disc(Drive),
    Disk(Attachment),
    #[cfg(feature = "kunit")]
    Test(fn(u32, &mut [u8]) -> bool),
}

/// Where a piece of a read is
enum Piece {
    /// It has already been copied.
    Done,
    Medium,
    Disk(Attachment, u32),
}

/// The volume as it is on the medium
pub(crate) struct Volume {
    medium: Medium,
    segments: Vec<Segment>,
    blocks: u32,
    /// Clusters up to the last one in use
    clusters: u32,
    id: [u8; 16],
}

/// CRC-32 as in ZIP, for the few bytes of a header
fn checksum(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |sum, &byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum, _| sum >> 1 ^ (0xEDB8_8320 & (sum & 1).wrapping_neg()))
    })
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// Every access is one of this module and goes around the sector cache.
fn disk_read(disk: Attachment, lba: u32, buf: &mut [u8]) -> bool {
    super::read_sectors_raw_chunked(disk, lba, (buf.len() / 512) as u32, buf, IO_OP_READ)
}

fn disk_write(disk: Attachment, lba: u32, buf: &[u8]) -> bool {
    let count = (buf.len() / 512) as u32;
    let done = super::write_sectors_raw_chunked(disk, lba, count, buf, IO_OP_WRITE);
    super::note_disk_write(disk.disk, lba, count as u64);
    done
}

impl Medium {
    /// Read sectors from a position in units of 2048 bytes plus `skip` sectors.
    fn read(self, disc: u32, skip: u32, buf: &mut [u8]) -> bool {
        match self {
            Medium::Disk(disk) => disk_read(disk, disc * 4 + skip, buf),
            Medium::Disc(drive) => {
                let first = disc + skip / 4;
                if skip % 4 == 0 && buf.len() % 2048 == 0 {
                    return buf.chunks_mut(256 * 2048).enumerate().all(|(i, part)| {
                        drive.read(first + i as u32 * 256, (part.len() / 2048) as u32, part)
                    });
                }
                let before = (skip % 4) as usize * 512;
                let mut blocks = vec![0; (before + buf.len()).next_multiple_of(2048)];
                let done = drive.read(first, (blocks.len() / 2048) as u32, &mut blocks);
                buf.copy_from_slice(&blocks[before..before + buf.len()]);
                done
            }
            #[cfg(feature = "kunit")]
            Medium::Test(read) => read(disc * 4 + skip, buf),
        }
    }
}

impl Volume {
    /// Keep the attachment used to read the live volume through persistence setup.
    pub(crate) fn source_disk(&self) -> Option<Attachment> {
        match self.medium {
            Medium::Disk(disk) => Some(disk),
            _ => None,
        }
    }

    /// Read the description. None if the medium is only an installer.
    pub(crate) fn find(iso: &Iso9660Fs, disk: Option<u8>) -> Option<Self> {
        let medium = match (iso.drive(), disk) {
            (Some(drive), _) => Medium::Disc(drive),
            (None, disk) => Medium::Disk(Attachment::capture(disk?)),
        };
        let data = iso.read_file_to_vec(DESCRIPTION).ok()?;
        Self::parse(medium, &data, iso.total_blocks)
    }

    /// Magic, checksum of what follows, id, blocks, clusters, number of
    /// segments, and for each segment its fields in the order of `Segment`.
    fn parse(medium: Medium, data: &[u8], disc_blocks: u32) -> Option<Self> {
        if data.len() < 40 || &data[..8] != DESCRIPTION_MAGIC {
            return None;
        }
        let (blocks, clusters, count) = (u32_at(data, 28), u32_at(data, 32), u32_at(data, 36) as usize);
        let end = 40 + count.min(64) * 12;
        if count == 0 || count > 64 || data.len() < end || checksum(&data[12..end]) != u32_at(data, 8) {
            return None;
        }
        let segments: Vec<Segment> = data[40..end]
            .chunks_exact(12)
            .map(|s| Segment { start: u32_at(s, 0), count: u32_at(s, 4), disc: u32_at(s, 8) })
            .collect();
        let mut last = 0;
        for s in &segments {
            let disc_end = u64::from(s.disc) + u64::from(s.count) * u64::from(DISC_BLOCKS);
            if s.start < last || s.count > MAX_BLOCKS || disc_end > u64::from(disc_blocks) {
                return None;
            }
            last = s.start.checked_add(s.count)?;
        }
        (last <= blocks && blocks <= MAX_BLOCKS && clusters < blocks).then(|| Self {
            medium,
            segments,
            blocks,
            clusters,
            id: data[12..28].try_into().unwrap_or_default(),
        })
    }

    /// Read sectors as they were when the medium was made.
    fn read(&self, mut sector: u32, mut buf: &mut [u8]) -> bool {
        while !buf.is_empty() {
            let block = sector / SECTORS;
            let next = self.segments.partition_point(|s| s.start + s.count <= block);
            let segment = self.segments.get(next).copied();
            let left = (buf.len() / 512) as u32;
            let inside = segment.is_some_and(|s| s.start <= block);
            let end = match segment {
                Some(s) if inside => s.start + s.count,
                Some(s) => s.start,
                None => self.blocks.max(block + 1),
            };
            let count = left.min(end * SECTORS - sector);
            let (part, rest) = buf.split_at_mut(count as usize * 512);
            match segment {
                Some(s) if inside => {
                    let skip = sector - s.start * SECTORS;
                    if !self.medium.read(s.disc + skip / 4, skip % 4, part) {
                        return false;
                    }
                }
                _ => part.fill(0),
            }
            buf = rest;
            sector += count;
        }
        true
    }
}

/// Consecutive blocks of a store on a disk
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Extent {
    pub lba: u32,
    pub blocks: u32,
}

/// A store on a disk
struct Saved {
    // A replacement disk in the same slot must never receive this store's writes.
    disk: Attachment,
    extents: Vec<Extent>,
    /// First block after the map
    data: u32,
    /// The map as in the module description
    owner: Vec<u32>,
    /// Sectors of the map that differ from the disk
    changed: BTreeSet<u32>,
    /// Given back, but still in the map on the disk
    leaving: Vec<u32>,
    failed: bool,
}

enum Store {
    /// The frame of each slot
    Memory(Vec<u64>),
    Saved(Saved),
}

/// Which slot has a block. Slots are stored plus one, 0 is the medium.
struct Map(Vec<Option<Box<[u32; 1024]>>>);

impl Map {
    fn new(blocks: u32) -> Self {
        Self((0..blocks.div_ceil(1024)).map(|_| None).collect())
    }

    fn get(&self, block: u32) -> Option<u32> {
        self.0.get(block as usize / 1024)?.as_ref()?[block as usize % 1024].checked_sub(1)
    }

    fn set(&mut self, block: u32, slot: Option<u32>) {
        if let Some(part) = self.0.get_mut(block as usize / 1024) {
            part.get_or_insert_with(|| Box::new([0; 1024]))[block as usize % 1024] = slot.map_or(0, |slot| slot + 1);
        }
    }
}

pub(crate) struct Live {
    volume: Arc<Volume>,
    map: Map,
    store: Store,
    slots: u32,
    /// Slots from here on have never been used
    fresh: u32,
    free: Vec<u32>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
/// Disk number of the live disk
static DISK: AtomicU8 = AtomicU8::new(u8::MAX);
/// Slots that are free, for questions that cannot wait for the disk
static ROOM: AtomicU32 = AtomicU32::new(0);
static IN_MEMORY: AtomicBool = AtomicBool::new(false);
/// For one message only
static WRITE_FAILED: AtomicBool = AtomicBool::new(false);
static CLUSTERS: AtomicU32 = AtomicU32::new(0);
/// The disk with the store, if it is on one
static HOST: AtomicU8 = AtomicU8::new(u8::MAX);
/// The drive with the medium. Without it nothing works any more.
static DRIVE: Spinlock<Option<Drive>> = Spinlock::new(None);

pub(crate) fn owns(disk: u8) -> bool {
    disk != u8::MAX && DISK.load(Ordering::Acquire) == disk
}

/// The system runs from the installer medium.
pub(crate) fn is_active() -> bool {
    DISK.load(Ordering::Acquire) != u8::MAX
}

/// The disk is needed until shutdown, for the changes to the live system.
pub(crate) fn is_host(disk: u8) -> bool {
    disk != u8::MAX && HOST.load(Ordering::Acquire) == disk
}

/// The disc in this drive is the running system.
pub(crate) fn needs(drive: Drive) -> bool {
    *DRIVE.lock() == Some(drive)
}

/// Free slots for programs. None if this is another disk.
fn room(disk: u8) -> Option<u32> {
    if !owns(disk) {
        return None;
    }
    let mut room = ROOM.load(Ordering::Relaxed).saturating_sub(MARGIN);
    if IN_MEMORY.load(Ordering::Relaxed) {
        room = room.min(physical::free_frames().saturating_sub(FREE_MEMORY).min(u32::MAX as usize) as u32);
    }
    Some(room)
}

/// Not even what programs do not write themselves fits any more.
pub(crate) fn is_exhausted(disk: u8) -> bool {
    owns(disk) && ROOM.load(Ordering::Relaxed) < MARGIN / 2
}

/// Whether the store of the disk can take this many bytes. True for others.
pub(crate) fn has_room(disk: u8, bytes: u64) -> bool {
    room(disk).is_none_or(|room| u64::from(room) * BLOCK as u64 >= bytes)
}

/// Total and free bytes of the volume. A program that looks at them has to see
/// the store and not the much larger numbers in the file system.
pub(crate) fn stats(disk: u8, total: u64, free: u64) -> (u64, u64) {
    match room(disk) {
        Some(room) => {
            let left = free.min(u64::from(room) * BLOCK as u64);
            (total - free + left, left)
        }
        None => (total, free),
    }
}

/// How many clusters the file system of the disk needs to have. Its tables for
/// the whole volume would take far more memory.
pub(crate) fn cluster_limit(disk: u8) -> Option<u32> {
    owns(disk).then(|| CLUSTERS.load(Ordering::Relaxed))
}

fn blank() -> Box<[u8]> {
    vec![0; BLOCK].into_boxed_slice()
}

impl Saved {
    /// Sector of a block of the store, and how many blocks follow it there
    fn locate(&self, block: u32) -> Option<(u32, u32)> {
        let mut start = 0;
        for extent in &self.extents {
            if block < start + extent.blocks {
                return Some((extent.lba + (block - start) * SECTORS, start + extent.blocks - block));
            }
            start += extent.blocks;
        }
        None
    }

    fn blocks(extents: &[Extent]) -> u32 {
        extents.iter().fold(0u32, |sum, e| sum.saturating_add(e.blocks)).min(MAX_STORE_BLOCKS)
    }

    fn write_header(&self, volume: &Volume, slots: u32) -> bool {
        let mut header = [0; 512];
        header[..8].copy_from_slice(STORE_MAGIC);
        header[12..28].copy_from_slice(&volume.id);
        header[28..32].copy_from_slice(&volume.blocks.to_le_bytes());
        header[32..36].copy_from_slice(&slots.to_le_bytes());
        let sum = checksum(&header[12..36]);
        header[8..12].copy_from_slice(&sum.to_le_bytes());
        disk_write(self.disk, self.extents[0].lba, &header)
    }

    /// Bring the map to the disk, after everything it refers to.
    fn flush(&mut self, free: &mut Vec<u32>) -> bool {
        if !self.disk.flush() {
            return false;
        }
        if self.changed.is_empty() {
            return true;
        }
        let mut done = Vec::new();
        for &sector in &self.changed {
            let mut data = [0; 512];
            let from = (sector * ENTRIES) as usize;
            for (bytes, owner) in data.chunks_exact_mut(4).zip(self.owner.iter().skip(from)) {
                bytes.copy_from_slice(&owner.to_le_bytes());
            }
            let place = self.locate(1 + sector / SECTORS);
            if !place.is_some_and(|(lba, _)| disk_write(self.disk, lba + sector % SECTORS, &data)) {
                return false;
            }
            done.push(sector);
        }
        if !self.disk.flush() {
            return false;
        }
        for sector in done {
            self.changed.remove(&sector);
        }
        free.append(&mut self.leaving);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StoreError {
    /// It belongs to another version of anyOS.
    Foreign,
    TooSmall,
    /// Neither a store nor an empty one
    Damaged,
    Disk,
}

impl Live {
    /// Changes are kept in memory and gone after shutdown.
    pub(crate) fn in_memory(volume: Arc<Volume>) -> Self {
        let slots = (physical::free_frames() / 2).min(MAX_MEMORY) as u32;
        let map = Map::new(volume.blocks);
        // Now, because lists of this size cannot grow in the middle of a write.
        let (frames, free) = (Vec::with_capacity(slots as usize), Vec::with_capacity(slots as usize));
        Self { volume, map, store: Store::Memory(frames), slots, fresh: 0, free }
    }

    /// Changes go to this place on a disk, and those of an earlier session are
    /// there.
    pub(crate) fn saved(volume: Arc<Volume>, disk: Attachment, extents: Vec<Extent>) -> Result<Self, StoreError> {
        let blocks = Saved::blocks(&extents);
        if blocks < MIN_STORE_BLOCKS || extents[0].blocks == 0 {
            return Err(StoreError::TooSmall);
        }
        // Header, map and slots share the blocks.
        let mut slots = blocks - 1;
        while 1 + slots.div_ceil(ENTRIES * SECTORS) + slots > blocks {
            slots -= 1;
        }
        let map_blocks = slots.div_ceil(ENTRIES * SECTORS);
        let mut saved = Saved {
            disk,
            extents,
            data: 1 + map_blocks,
            owner: vec![0; slots as usize],
            changed: BTreeSet::new(),
            leaving: Vec::new(),
            failed: false,
        };
        let mut header = [0; 512];
        if !disk_read(disk, saved.extents[0].lba, &mut header) {
            return Err(StoreError::Disk);
        }
        let old = &header[..8] == STORE_MAGIC
            && checksum(&header[12..36]) == u32_at(&header, 8);
        if !old && &header[..8] != NEW_STORE_MAGIC {
            return Err(StoreError::Damaged);
        }
        if old && header[12..28] != volume.id {
            return Err(StoreError::Foreign);
        }
        if old && (u32_at(&header, 28) != volume.blocks || u32_at(&header, 32) != slots) {
            return Err(StoreError::Damaged);
        }
        let mut at = 0;
        while at < map_blocks {
            let Some((lba, there)) = saved.locate(1 + at) else { return Err(StoreError::Damaged) };
            let count = there.min(map_blocks - at).min(256);
            let mut part = vec![0; count as usize * BLOCK];
            let done = if old { disk_read(disk, lba, &mut part) } else { disk_write(disk, lba, &part) };
            if !done {
                return Err(StoreError::Disk);
            }
            let from = (at * ENTRIES * SECTORS) as usize;
            for (owner, bytes) in saved.owner.iter_mut().skip(from).zip(part.chunks_exact(4)) {
                *owner = u32_at(bytes, 0);
            }
            at += count;
        }
        // The header comes last, so that an interrupted start is repeated.
        if !old && !(disk.flush() && saved.write_header(&volume, slots) && disk.flush()) {
            return Err(StoreError::Disk);
        }
        let mut map = Map::new(volume.blocks);
        let mut fresh = 0;
        for slot in 0..slots {
            let owner = saved.owner[slot as usize];
            if owner == 0 {
                continue;
            }
            // A second slot for a block is left from the moment of a power
            // failure, a block outside of the volume from a damage.
            if owner > volume.blocks || map.get(owner - 1).is_some() {
                saved.owner[slot as usize] = 0;
                saved.changed.insert(slot / ENTRIES);
                continue;
            }
            map.set(owner - 1, Some(slot));
            fresh = slot + 1;
        }
        let free = (0..fresh).rev().filter(|&slot| saved.owner[slot as usize] == 0).collect();
        Ok(Self { volume, map, store: Store::Saved(saved), slots, fresh, free })
    }

    fn room(&self) -> u32 {
        self.slots - self.fresh + self.free.len() as u32
    }

    /// Take a slot, one after the other as long as possible.
    fn take(&mut self) -> Option<u32> {
        if self.fresh < self.slots {
            if let Store::Memory(frames) = &mut self.store {
                // The free list comes first here, to take as little as possible.
                if let Some(slot) = self.free.pop() {
                    return Some(slot);
                }
                if physical::free_frames() < FREE_MEMORY / 4 || frames.try_reserve(1).is_err() {
                    return None;
                }
                // Not from the little memory that devices can reach.
                frames.push(physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?.as_u64());
            }
            self.fresh += 1;
            return Some(self.fresh - 1);
        }
        self.free.pop()
    }

    fn assign(&mut self, block: u32, slot: u32) {
        self.map.set(block, Some(slot));
        if let Store::Saved(saved) = &mut self.store {
            saved.owner[slot as usize] = block + 1;
            saved.changed.insert(slot / ENTRIES);
        }
    }

    /// The content of a slot in memory
    fn frame(&self, slot: u32) -> Option<*mut u8> {
        match &self.store {
            Store::Memory(frames) => physmap::phys_to_virt(PhysAddr::new(*frames.get(slot as usize)?)),
            Store::Saved(_) => None,
        }
    }

    /// Sector of a slot on the disk, and how many slots follow it there
    fn place(&self, slot: u32) -> Option<(Attachment, u32, u32)> {
        match &self.store {
            Store::Memory(_) => None,
            Store::Saved(saved) => saved.locate(saved.data + slot).map(|(lba, there)| (saved.disk, lba, there)),
        }
    }

    /// Copy what is in memory, or tell where the next sectors are and how many
    /// can be read at once.
    fn piece(&self, sector: u32, buf: &mut [u8]) -> Option<(u32, Piece)> {
        let (block, skip) = (sector / SECTORS, sector % SECTORS);
        let left = (buf.len() / 512) as u32;
        let slot = self.map.get(block);
        let mut count = (SECTORS - skip).min(left);
        if let Some(from) = slot.and_then(|slot| self.frame(slot)) {
            let part = &mut buf[..count as usize * 512];
            // SAFETY: the frame belongs to this slot, and `skip` and `count`
            // stay inside of its 4096 bytes.
            unsafe { core::ptr::copy_nonoverlapping(from.add(skip as usize * 512), part.as_mut_ptr(), part.len()) };
            return Some((count, Piece::Done));
        }
        let place = match slot {
            Some(slot) => Some(self.place(slot)?),
            None => None,
        };
        // As many blocks at once as lie behind each other
        while count < left {
            let next = block + (skip + count) / SECTORS;
            let ahead = next - block;
            let follows = match (slot, place) {
                (Some(slot), Some((.., there))) => ahead < there && self.map.get(next) == Some(slot + ahead),
                _ => self.map.get(next).is_none(),
            };
            if !follows {
                break;
            }
            count += SECTORS.min(left - count);
        }
        Some((count, place.map_or(Piece::Medium, |(disk, lba, _)| Piece::Disk(disk, lba + skip))))
    }

    /// Write one block or a part of it to its slot.
    fn write_slot(&self, slot: u32, skip: u32, data: &[u8]) -> bool {
        if let Some(to) = self.frame(slot) {
            // SAFETY: as in `read`; the callers pass at most one block.
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), to.add(skip as usize * 512), data.len()) };
            return true;
        }
        self.place(slot).is_some_and(|(disk, lba, _)| disk_write(disk, lba + skip, data))
    }

    pub(crate) fn write(&mut self, mut sector: u32, mut buf: &[u8]) -> bool {
        while !buf.is_empty() {
            let (block, skip) = (sector / SECTORS, sector % SECTORS);
            if block >= self.volume.blocks {
                return false;
            }
            let part = buf.len().min((SECTORS - skip) as usize * 512);
            if part < BLOCK {
                let (data, rest) = buf.split_at(part);
                let done = match self.map.get(block) {
                    Some(slot) => self.write_slot(slot, skip, data),
                    None => {
                        let mut whole = blank();
                        whole[skip as usize * 512..][..part].copy_from_slice(data);
                        let (before, after) = (skip as usize * 512, skip as usize * 512 + part);
                        let first = block * SECTORS;
                        self.volume.read(first, &mut whole[..before])
                            && self.volume.read(first + (after / 512) as u32, &mut whole[after..])
                            && self.write_new(block, &whole)
                    }
                };
                if !done {
                    return false;
                }
                buf = rest;
                sector += (part / 512) as u32;
                continue;
            }
            // Whole blocks, together as far as their slots are
            let blocks = (buf.len() / BLOCK) as u32;
            let Some(slot) = self.map.get(block) else {
                let mut count = 1;
                while count < blocks && self.map.get(block + count).is_none() {
                    count += 1;
                }
                let (data, rest) = buf.split_at(count as usize * BLOCK);
                if !self.write_new(block, data) {
                    return false;
                }
                buf = rest;
                sector += count * SECTORS;
                continue;
            };
            let there = self.place(slot).map_or(1, |(.., there)| there).min(blocks);
            let mut count = 1;
            while count < there && self.map.get(block + count) == Some(slot + count) {
                count += 1;
            }
            let (data, rest) = buf.split_at(count as usize * BLOCK);
            if !self.write_slot(slot, 0, data) {
                return false;
            }
            buf = rest;
            sector += count * SECTORS;
        }
        true
    }

    /// Whole blocks that have no slot yet. They get one when their content is
    /// there, so that a failure leaves the content of the medium.
    fn write_new(&mut self, mut block: u32, mut data: &[u8]) -> bool {
        let mut slot = self.take();
        while let Some(first) = slot {
            let there = self.place(first).map_or(1, |(.., there)| there);
            let mut count = 1;
            slot = None;
            while count < there && (count as usize * BLOCK) < data.len() {
                match self.take() {
                    Some(next) if next == first + count => count += 1,
                    other => {
                        slot = other;
                        break;
                    }
                }
            }
            let (now, rest) = data.split_at(count as usize * BLOCK);
            if !self.write_slot(first, 0, now) {
                self.free.extend((first..first + count).chain(slot));
                return false;
            }
            for i in 0..count {
                self.assign(block + i, first + i);
            }
            block += count;
            data = rest;
            if data.is_empty() {
                self.free.extend(slot);
                return true;
            }
            slot = slot.or_else(|| self.take());
        }
        false
    }

    /// The file system does not need these blocks any more.
    pub(crate) fn discard(&mut self, block: u32) {
        let Some(slot) = self.map.get(block) else { return };
        self.map.set(block, None);
        match &mut self.store {
            Store::Memory(_) => self.free.push(slot),
            Store::Saved(saved) => {
                saved.owner[slot as usize] = 0;
                saved.changed.insert(slot / ENTRIES);
                saved.leaving.push(slot);
            }
        }
    }

    pub(crate) fn flush(&mut self) -> bool {
        match &mut self.store {
            Store::Memory(_) => true,
            Store::Saved(saved) => {
                let done = saved.flush(&mut self.free);
                if !done && !core::mem::replace(&mut saved.failed, true) {
                    crate::serial_println!("  Live system: the disk with the saved data does not answer");
                }
                done
            }
        }
    }
}

fn read(_: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    match buf.get_mut(..count as usize * 512) {
        Some(buf) => read_from(&LIVE, lba, buf),
        None => false,
    }
}

/// The lock is not held while a disk works, so a slow disc does not delay
/// what is in memory. The file system never writes what it is reading.
fn read_from(live: &Mutex<Option<Live>>, mut sector: u32, mut buf: &mut [u8]) -> bool {
    while !buf.is_empty() {
        let (count, piece, volume) = {
            let live = live.lock();
            let Some(live) = live.as_ref() else { return false };
            let Some((count, piece)) = live.piece(sector, buf) else { return false };
            (count, piece, Arc::clone(&live.volume))
        };
        let (part, rest) = buf.split_at_mut(count as usize * 512);
        let done = match piece {
            Piece::Done => true,
            Piece::Medium => volume.read(sector, part),
            Piece::Disk(disk, lba) => disk_read(disk, lba, part),
        };
        if !done {
            return false;
        }
        buf = rest;
        sector += count;
    }
    true
}

fn write(_: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    let len = count as usize * 512;
    let mut live = LIVE.lock();
    let Some(live) = live.as_mut().filter(|_| buf.len() >= len) else { return false };
    let done = live.write(lba, &buf[..len]);
    ROOM.store(live.room(), Ordering::Relaxed);
    if !done && !WRITE_FAILED.swap(true, Ordering::Relaxed) {
        crate::serial_println!(
            "  Live system: cannot store {} sectors at {}, {} of {} blocks used, {} pages of memory free",
            count, lba, live.slots - live.room(), live.slots, physical::free_frames()
        );
    }
    done
}

pub(super) fn flush(_: u8) -> bool {
    let mut live = LIVE.lock();
    let Some(live) = live.as_mut() else { return false };
    let done = live.flush();
    ROOM.store(live.room(), Ordering::Relaxed);
    done
}

/// Sectors that belong to no file any more, neither here nor on the medium.
pub(crate) fn discard(disk: u8, lba: u32, count: u32) {
    if !owns(disk) {
        return;
    }
    if let Some(live) = LIVE.lock().as_mut() {
        for block in lba.div_ceil(SECTORS)..(lba + count) / SECTORS {
            live.discard(block);
        }
        ROOM.store(live.room(), Ordering::Relaxed);
    }
}

/// Make the disk known, to mount the live system from it.
pub(crate) fn start(live: Live) -> Result<blockdev::BlockDevice, FsError> {
    // As in `ahci::hotplug::next_disk_id`, from the other end.
    let disk = (1..12u8)
        .rev()
        .find(|&n| n != 10 && !super::has_io_override(n) && blockdev::find_device(n, None).is_none())
        .ok_or(FsError::Busy)?;
    if let Store::Saved(saved) = &live.store {
        HOST.store(saved.disk.disk, Ordering::Release);
    }
    if let Medium::Disc(drive) = live.volume.medium {
        *DRIVE.lock() = Some(drive);
    }
    IN_MEMORY.store(matches!(live.store, Store::Memory(_)), Ordering::Relaxed);
    ROOM.store(live.room(), Ordering::Relaxed);
    CLUSTERS.store(live.volume.clusters.saturating_add(live.slots).saturating_add(1024), Ordering::Relaxed);
    let size_sectors = u64::from(live.volume.blocks * SECTORS);
    crate::serial_println!(
        "  Live system: {} MiB for changes, {} blocks from earlier",
        live.slots / 256,
        live.fresh - live.free.len() as u32
    );
    *LIVE.lock() = Some(live);
    DISK.store(disk, Ordering::Release);
    super::register_device_io(disk, read, write);
    let mut label = [0; 40];
    label[..17].copy_from_slice(b"anyOS live system");
    let id = blockdev::try_register_device(blockdev::BlockDevice {
        transport: blockdev::Transport::Other,
        id: 0,
        disk_id: disk,
        partition: None,
        part_type: crate::fs::partition::PartitionType::Empty,
        start_lba: 0,
        size_sectors,
        label,
    });
    id.and_then(blockdev::get_device).ok_or(FsError::Busy)
}
