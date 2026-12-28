//! Changing an entry set in place. anyOS keeps every set within one cluster,
//! other systems let it continue in the next one.
//!
//! A set across two sectors can be stored half when the power fails. Then the
//! first entry decides whether there is a name, so removing one starts there.
//! The others follow when the medium has that change. A new set that lacks its
//! second half does not match its own hash and checksum, see `links`.
use super::*;
use crate::fs::blockcache::order as passes;
use core::ops::Range;

/// One cluster of a directory, with the next one if a set continues there.
pub(super) struct DirPart {
    pub(super) data: Vec<u8>,
    clusters: [u32; 2],
}

/// Entries of a removed set that still count as used.
pub(super) struct Rest {
    cluster: u32,
    at: Range<usize>,
    /// The pass that takes the change of the first entry.
    pass: u64,
}

/// Whether the last entry set continues behind the end of `data`.
fn is_cut(data: &[u8]) -> bool {
    let mut at = 0;
    while at < data.len() {
        at += if data[at] == ENTRY_FILE { (1 + data[at + 1] as usize) * 32 } else { 32 };
    }
    at > data.len()
}

impl DirPart {
    pub(super) fn cluster(&self) -> u32 {
        self.clusters[0]
    }

    /// Remove the entry set in this range. Only its first sector changes now,
    /// which a disk stores completely or not at all. A set without its first
    /// entry is no name. The caller hands the rest to `forget_later`.
    #[must_use]
    pub(super) fn remove(&mut self, set: Range<usize>) -> Vec<Rest> {
        let size = self.data.len() / if self.clusters[1] == 0 { 1 } else { 2 };
        let mut rest: Vec<Rest> = Vec::new();
        for at in set.clone().step_by(32) {
            if at / 512 == set.start / 512 {
                self.data[at] &= 0x7f;
                continue;
            }
            let (cluster, at) = (self.clusters[at / size], at % size);
            match rest.last_mut() {
                Some(last) if last.cluster == cluster => last.at.end = at + 32,
                _ => rest.push(Rest { cluster, at: at..at + 32, pass: 0 }),
            }
        }
        rest
    }
}

impl ExFatFs {
    pub(super) fn read_dir_part(&self, cluster: u32) -> Result<DirPart, FsError> {
        let size = self.cluster_size() as usize;
        let mut data = vec![0u8; size];
        self.read_cluster(cluster, &mut data)?;
        let mut clusters = [cluster, 0];
        if is_cut(&data) {
            if let Some(next) = self.next_cluster(cluster) {
                data.resize(2 * size, 0);
                self.read_cluster(next, &mut data[size..])?;
                clusters[1] = next;
            }
        }
        Ok(DirPart { data, clusters })
    }

    pub(super) fn write_dir_part(&mut self, part: &DirPart) -> Result<(), FsError> {
        let size = self.cluster_size() as usize;
        for (data, &cluster) in part.data.chunks(size).zip(&part.clusters) {
            self.write_entries(cluster, data)?;
        }
        Ok(())
    }

    /// Call after the folder was written without the first part of a set.
    pub(super) fn forget_later(&mut self, rest: Vec<Rest>) {
        let pass = passes::next(self.device_id as u8);
        self.rests.extend(rest.into_iter().map(|rest| Rest { pass, ..rest }));
    }

    /// Give the entries of removed sets back whose first entry is gone on the
    /// medium. After a loss of power or an error they stay in use, which only
    /// costs their bytes in the folder. None may wait longer than its folder.
    pub(super) fn clear_rests(&mut self) {
        let disk = self.device_id as u8;
        while self.rests.front().is_some_and(|rest| passes::durable(disk, rest.pass)) {
            let Some(rest) = self.rests.pop_front() else { break };
            let mut data = vec![0u8; self.cluster_size() as usize];
            let done = self.read_cluster(rest.cluster, &mut data).and_then(|()| {
                data[rest.at].iter_mut().step_by(32).for_each(|kind| *kind &= 0x7f);
                self.write_entries(rest.cluster, &data)
            });
            if let Err(e) = done {
                crate::serial_println!("exFAT: entries of a removed name stay in use: {:?}", e);
            }
        }
    }
}
