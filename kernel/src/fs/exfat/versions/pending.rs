//! Records of chains that change from a file to the store. Each is on the
//! medium before the entry of the file changes, and goes there together with
//! others. After a loss of power it tells what the chain belongs to.
//!
//! A record lies within one sector, which a disk stores completely or not at
//! all. It is cleared when the medium has the entry of the version, or before
//! the clusters can be used for something else. The first place tells which
//! numbers of histories are not in use yet.
use super::{index::Version, *};
use crate::fs::blockcache::order as passes;

pub(super) const NAME: &str = "pending";
pub(super) const BYTES: usize = 128 * 1024;
const RECORD: usize = 128;
const MAGIC: [u8; 8] = *b"anyVERS1";
const COUNTER: [u8; 8] = *b"anyNEXT1";
/// Numbers of histories for one write
const RESERVED: u32 = 256;

/// What a record says
pub(super) struct Record {
    pub(super) id: Id,
    pub(super) version: Version,
    /// The File entry that the chain had
    pub(super) file: [u8; 32],
    /// The chain becomes no version and is to be released.
    pub(super) only_chain: bool,
}

pub(super) struct Records {
    /// First sector of each cluster of the file
    places: Vec<u32>,
    image: Vec<u8>,
    /// Where the search for a free record goes on
    next: usize,
}

fn checksum(record: &[u8]) -> u32 {
    record.iter().fold(0x811c_9dc5, |hash: u32, &byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

impl Records {
    pub(super) fn slots(&self) -> usize {
        self.image.len() / RECORD
    }

    fn at(&self, slot: usize) -> &[u8] {
        &self.image[slot * RECORD..][..RECORD]
    }

    fn free(&mut self) -> Option<usize> {
        let count = self.slots();
        let slot = (0..count).map(|i| (self.next + i) % count).find(|&slot| slot != 0 && self.at(slot)[0] == 0)?;
        self.next = (slot + 1) % count;
        Some(slot)
    }

    pub(super) fn get(&self, slot: usize) -> Option<Record> {
        let data = self.at(slot);
        let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        if data[..8] != MAGIC || word(124) != checksum(&data[..124]) {
            return None;
        }
        let file: [u8; 32] = data[40..72].try_into().unwrap();
        let (size, saved) = (u64::from(word(28)) | u64::from(word(32)) << 32, word(36));
        let version = Version { clusters: word(20), ..describe(&file, (word(16), word(24) & 1 != 0, size), saved) };
        Some(Record { id: (word(8), word(12)), version, file, only_chain: word(24) & 2 != 0 })
    }

    pub(super) fn live(&self) -> Vec<usize> {
        (1..self.slots()).filter(|&slot| self.at(slot)[0] != 0).collect()
    }

    /// The first history that is not reserved
    pub(super) fn histories(&self) -> Option<u32> {
        let data = self.at(0);
        let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        (data[..8] == COUNTER && word(124) == checksum(&data[..124])).then(|| word(8))
    }
}

/// A version with this File entry and chain. The clusters are not counted.
pub(super) fn describe(file: &[u8], (first, contiguous, size): (u32, bool, u64), saved: u32) -> Version {
    let field = |at: usize| u16::from_le_bytes([file[at], file[at + 1]]);
    Version {
        first, contiguous, size, clusters: 0, saved,
        modified: timestamps::read(file).mtime, uid: field(6), gid: field(8), mode: field(10),
    }
}

impl ExFatFs {
    pub(super) fn open_records(&self, first: u32) -> Result<Records, FsError> {
        let size = self.cluster_size() as usize;
        let chain = self.dir_cluster_chain(first)?;
        let mut image = vec![0; BYTES.next_multiple_of(size)];
        if chain.len() * size != image.len() {
            return Err(FsError::IoError);
        }
        let mut places = Vec::new();
        for (&cluster, data) in chain.iter().zip(image.chunks_mut(size)) {
            places.push(self.cluster_to_lba(cluster)?);
            self.read_cluster(cluster, data)?;
        }
        Ok(Records { places, image, next: 0 })
    }

    /// Returns the place of the record, or None if all are in use.
    pub(super) fn write_record(&mut self, record: &Record) -> Result<Option<usize>, FsError> {
        let Some(slot) = self.versions.records.as_mut().and_then(Records::free) else { return Ok(None) };
        let mut data = [0; RECORD];
        let Record { id, version, file, only_chain } = record;
        data[..8].copy_from_slice(&MAGIC);
        let size = version.size.to_le_bytes();
        let words = [id.0, id.1, version.first, version.clusters, u32::from(version.contiguous) | u32::from(*only_chain) << 1];
        for (at, word) in (8..).step_by(4).zip(words) {
            data[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        data[28..36].copy_from_slice(&size);
        data[36..40].copy_from_slice(&version.saved.to_le_bytes());
        data[40..72].copy_from_slice(file);
        let sum = checksum(&data[..124]);
        data[124..].copy_from_slice(&sum.to_le_bytes());
        if let Err(e) = self.store_record(slot, &data) {
            // It can be on the medium or not.
            self.versions.stale.push(slot);
            return Err(e);
        }
        Ok(Some(slot))
    }

    /// The write comes before the entry with this number, like a record.
    pub(super) fn next_history(&mut self) -> Result<u32, FsError> {
        let (next, end) = self.versions.histories;
        if next == end {
            let mut data = [0; RECORD];
            data[..8].copy_from_slice(&COUNTER);
            data[8..12].copy_from_slice(&end.wrapping_add(RESERVED).to_le_bytes());
            let sum = checksum(&data[..124]);
            data[124..].copy_from_slice(&sum.to_le_bytes());
            self.store_record(0, &data)?;
            self.versions.histories.1 = end.wrapping_add(RESERVED);
        }
        self.versions.histories.0 = next.wrapping_add(1);
        Ok(next)
    }

    pub(super) fn clear_stale(&mut self) {
        while let Some(&slot) = self.versions.stale.last() {
            if self.clear_record(slot).is_err() { break; }
            self.versions.stale.pop();
        }
    }

    pub(super) fn clear_record(&mut self, slot: usize) -> Result<(), FsError> {
        self.store_record(slot, &[0; RECORD])
    }

    fn store_record(&mut self, slot: usize, data: &[u8; RECORD]) -> Result<(), FsError> {
        let per_cluster = self.sectors_per_cluster() as usize;
        let records = self.versions.records.as_mut().ok_or(FsError::IoError)?;
        let at = slot * RECORD;
        let sector = slot * RECORD / 512;
        let lba = records.places[sector / per_cluster] + (sector % per_cluster) as u32;
        let mut copy = [0; 512];
        copy.copy_from_slice(&records.image[sector * 512..][..512]);
        copy[at % 512..][..RECORD].copy_from_slice(data);
        #[cfg(target_arch = "x86_64")]
        if !crate::drivers::storage::write_entries_on_disk(self.device_id as u8, lba, 1, &copy, passes::When::WithLate) {
            return Err(FsError::IoError);
        }
        #[cfg(target_arch = "aarch64")]
        self.write_sectors(lba, 1, &copy)?;
        // After an error the place stays in use.
        if let Some(records) = self.versions.records.as_mut() {
            records.image[at..][..RECORD].copy_from_slice(data);
        }
        Ok(())
    }
}
