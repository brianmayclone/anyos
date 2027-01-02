//! Disks in memory with what lies between the file system and the medium: the
//! sector cache with its passes (see `blockcache::order`) and the cache of the
//! drive. After a loss of power the medium has everything up to the last flush
//! of the drive, and any of the sectors that were sent to it since then.
use crate::fs::blockcache::{self as cache, order::{self, When}, MAX_DISKS};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard};

pub type Sector = [u8; 512];

pub type Read = fn(u8, u32, u32, &mut [u8]) -> bool;
pub type Write = fn(u8, u32, u32, &[u8]) -> bool;

#[derive(Default)]
pub struct Disk {
    /// A test of the kernel is the drive and the medium.
    drive: Option<(u8, Read, Write)>,
    medium: Vec<u8>,
    /// Sent to the drive since its last flush, in this order
    sent: Vec<(u32, Sector)>,
    /// Waits in the sector cache. True for entries of folders
    dirty: BTreeMap<u32, (Sector, bool)>,
    /// Those of them that go together with entries
    with_late: BTreeSet<u32>,
    random: u64,
    /// Images after a loss of power, each with the number of finished steps
    pub cuts: Vec<(usize, Vec<u8>)>,
    /// One of so many writes is a loss of power, 0 for none
    pub cut_every: u64,
    pub step: usize,
    pub flushes: usize,
    pub written: usize,
    /// Sectors in a row are one of them
    pub requests: usize,
    /// The cache never sends anything because it is full.
    pub roomy: bool,
    /// Writes fail from now on
    pub broken: bool,
}

static DISKS: [Mutex<Option<Disk>>; MAX_DISKS] = [const { Mutex::new(None) }; MAX_DISKS];

impl Disk {
    fn below(&mut self, n: u64) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 20) % n
    }

    /// What the medium has if the power fails now
    pub fn after_power_failure(&mut self) -> Vec<u8> {
        let mut image = self.medium.clone();
        let share = self.below(5);
        for i in 0..self.sent.len() {
            if self.below(4) < share {
                let (lba, data) = self.sent[i];
                image[lba as usize * 512..][..512].copy_from_slice(&data);
            }
        }
        image
    }

    /// What the drive does not take stays in the cache.
    fn send(&mut self, lba: u32, data: Sector, late: bool) -> bool {
        if let Some((id, _, write)) = self.drive {
            let done = write(id, lba, 1, &data);
            if !done { self.dirty.insert(lba, (data, late)); }
            return done;
        }
        self.requests += usize::from(self.sent.last().is_none_or(|(last, _)| last + 1 != lba));
        self.sent.push((lba, data));
        self.written += 1;
        if self.cut_every != 0 && self.below(self.cut_every) == 0 {
            let image = self.after_power_failure();
            self.cuts.push((self.step, image));
        }
        true
    }

    fn drive_flush(&mut self) {
        #[cfg(feature = "kunit")]
        if let Some((id, ..)) = self.drive {
            crate::fs::exfat::links_test::flushed(id);
        }
        for (lba, data) in std::mem::take(&mut self.sent) {
            self.medium[lba as usize * 512..][..512].copy_from_slice(&data);
        }
        self.flushes += 1;
    }

    fn read(&self, lba: u32, out: &mut [u8]) -> bool {
        let start = lba as usize * 512;
        match (self.drive, self.medium.get(start..start + out.len())) {
            (Some((id, read, _)), _) => if !read(id, lba, (out.len() / 512) as u32, out) { return false },
            (None, Some(data)) => out.copy_from_slice(data),
            (None, None) => return false,
        }
        let last = lba + (out.len() / 512) as u32;
        for (at, data) in self.sent.iter().filter(|(at, _)| (lba..last).contains(at)) {
            out[(at - lba) as usize * 512..][..512].copy_from_slice(data);
        }
        for (at, (data, _)) in self.dirty.range(lba..last) {
            out[(at - lba) as usize * 512..][..512].copy_from_slice(data);
        }
        true
    }
}

pub fn disk(id: u8) -> MutexGuard<'static, Option<Disk>> {
    DISKS[id as usize].lock().unwrap_or_else(|e| e.into_inner())
}

/// Use a free disk with this content.
pub fn attach(medium: Vec<u8>, seed: u64) -> u8 {
    loop {
        for id in 0..MAX_DISKS as u8 {
            let mut slot = disk(id);
            if slot.is_none() {
                *slot = Some(Disk { medium, random: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1, ..Disk::default() });
                return id;
            }
        }
        std::thread::yield_now();
    }
}

/// A disk that a test of the kernel plays itself
pub fn register(id: u8, read: Read, write: Write) {
    *disk(id) = Some(Disk { drive: Some((id, read, write)), random: 1, ..Disk::default() });
}

/// Forget what the cache has, as after a restart.
pub fn invalidate(id: u8) {
    if let Some(disk) = disk(id).as_mut() { disk.dirty.clear(); }
}

pub fn detach(id: u8) -> Vec<u8> {
    disk(id).take().map_or(Vec::new(), |disk| disk.medium)
}

pub fn read(id: u8, lba: u32, count: u32, out: &mut [u8]) -> bool {
    disk(id).as_ref().is_some_and(|disk| disk.read(lba, &mut out[..count as usize * 512]))
}

pub fn write(id: u8, lba: u32, count: u32, data: &[u8], when: When) -> bool {
    let late = cache::is_late(id, when);
    let mut slot = disk(id);
    let Some(disk) = slot.as_mut().filter(|disk| !disk.broken) else { return false };
    for (i, data) in data[..count as usize * 512].chunks_exact(512).enumerate() {
        let late = late || disk.dirty.get(&(lba + i as u32)).is_some_and(|(_, late)| *late);
        disk.dirty.insert(lba + i as u32, (data.try_into().unwrap(), late));
        if when == When::WithLate { disk.with_late.insert(lba + i as u32); } else { disk.with_late.remove(&(lba + i as u32)); }
    }
    // A full cache sends data early, but never entries.
    if !disk.roomy && disk.below(8) == 0 {
        let early = disk.dirty.iter().filter(|(_, (_, late))| !late).map(|(&lba, _)| lba).nth(0);
        if let Some((lba, (data, _))) = early.and_then(|lba| disk.dirty.remove_entry(&lba)) {
            disk.send(lba, data, false);
        }
    }
    true
}

/// Direct writes pass the cache.
pub fn write_direct(id: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    let mut slot = disk(id);
    let Some(disk) = slot.as_mut().filter(|disk| !disk.broken) else { return false };
    data[..count as usize * 512].chunks_exact(512).enumerate().all(|(i, data)| {
        disk.dirty.remove(&(lba + i as u32));
        disk.send(lba + i as u32, data.try_into().unwrap(), false)
    })
}

/// What closing a file writes at once: everything but entries and what goes with them
pub fn early(id: u8) {
    let mut slot = disk(id);
    let disk = slot.as_mut().unwrap();
    let all = std::mem::take(&mut disk.dirty);
    for (lba, (data, late)) in all {
        if late || disk.with_late.contains(&lba) { disk.dirty.insert(lba, (data, late)); } else { disk.send(lba, data, false); }
    }
}

/// A pass of the writeback. False if the disk fails.
pub fn pass(id: u8) -> bool {
    let number = cache::begin(id);
    let mut slot = disk(id);
    let Some(disk) = slot.as_mut().filter(|disk| !disk.broken) else { return false };
    let (late, first): (Vec<_>, Vec<_>) = std::mem::take(&mut disk.dirty).into_iter().partition(|(_, (_, late))| *late);
    let mut done = true;
    for (lba, (data, _)) in first { done &= disk.send(lba, data, false); }
    if !done {
        // Entries must not overtake what they refer to.
        disk.dirty.extend(late);
        return false;
    }
    let flushed = (!late.is_empty()).then(|| {
        let written = order::before_flush(id);
        disk.drive_flush();
        written
    });
    for (lba, (data, _)) in late { done &= disk.send(lba, data, true); }
    drop(slot);
    if let Some(written) = flushed { order::after_flush(id, written); }
    if done { cache::written(id, number); }
    done
}

pub fn flush(id: u8) -> bool {
    let written = order::before_flush(id);
    let mut slot = disk(id);
    let Some(disk) = slot.as_mut().filter(|disk| !disk.broken) else { return false };
    disk.drive_flush();
    drop(slot);
    order::after_flush(id, written);
    true
}

/// An empty volume with clusters of 4 KiB
pub fn format(clusters: u32) -> Vec<u8> {
    let fat = (clusters + 2).div_ceil(128);
    let heap = (24 + fat).next_multiple_of(8);
    let sectors = heap + clusters * 8;
    let mut image = vec![0u8; sectors as usize * 512];
    image[..11].copy_from_slice(b"\xeb\x76\x90EXFAT   ");
    image[72..80].copy_from_slice(&u64::from(sectors).to_le_bytes());
    let bitmap = clusters.div_ceil(8);
    let used = bitmap.div_ceil(4096);
    let root = 2 + used;
    for (at, value) in [(80, 24u32), (84, fat), (88, heap), (92, clusters), (96, root), (100, 7)] {
        image[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    image[108..111].copy_from_slice(&[9, 3, 1]);
    let mut link = |cluster: u32, next: u32| image[24 * 512 + cluster as usize * 4..][..4].copy_from_slice(&next.to_le_bytes());
    link(0, 0xffff_fff8);
    link(1, u32::MAX);
    for i in 0..used { link(2 + i, if i + 1 < used { 3 + i } else { u32::MAX }); }
    link(root, u32::MAX);
    for i in 0..=used { image[heap as usize * 512 + i as usize / 8] |= 1 << (i % 8); }
    let root = (heap + used * 8) as usize * 512;
    image[root] = 0x81;
    image[root + 20..root + 24].copy_from_slice(&2u32.to_le_bytes());
    image[root + 24..root + 32].copy_from_slice(&u64::from(bitmap).to_le_bytes());
    image
}
