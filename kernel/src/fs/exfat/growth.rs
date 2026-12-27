//! Folders that got more clusters. Whoever follows the chain on the medium
//! must find entries there and not what the clusters had before. The running
//! system uses them at once. The medium gets the link and the new size only
//! when it has the content, so nobody waits for a flush of the drive.
//!
//! Until then a loss of power takes the new entries in these clusters. An
//! fsync and a rename therefore finish the growth, see `link_barrier`.
use super::*;
use crate::fs::blockcache::order::{self as passes, When};

pub(super) struct Growth {
    /// Zero for a folder that was deleted in the meantime.
    dir: u32,
    tail: u32,
    /// The pass that takes the content of the clusters after `tail`.
    pass: u64,
}

impl ExFatFs {
    /// The clusters after `tail` have their first content.
    pub(super) fn note_growth(&mut self, dir: u32, tail: u32) {
        let pass = passes::next(self.device_id as u8);
        self.growing.push_back(Growth { dir, tail, pass });
        self.metadata_dirty = true;
    }

    /// Whether the medium does not know all clusters of a folder yet.
    pub(crate) fn has_growth(&self) -> bool {
        !self.growing.is_empty()
    }

    pub(super) fn is_growing(&self, dir: u32) -> bool {
        self.growing.iter().any(|growth| growth.dir == dir)
    }

    pub(super) fn forget_growth(&mut self, dir: u32) {
        // The medium can have the folder for a while, so its link stays away.
        self.growing.iter_mut().filter(|growth| growth.dir == dir).for_each(|growth| growth.dir = 0);
    }

    /// What the medium gets for these bytes of the FAT.
    pub(super) fn without_growth(&self, start: usize, part: &mut [u8]) {
        for growth in &self.growing {
            if let Some(at) = (growth.tail as usize * 4).checked_sub(start) {
                if let Some(link) = part.get_mut(at..at + 4) {
                    link.copy_from_slice(&EXFAT_EOC.to_le_bytes());
                }
            }
        }
    }

    /// Bring links and sizes on their way whose clusters are on the medium.
    pub(super) fn finish_growth(&mut self) {
        let disk = self.device_id as u8;
        while self.growing.front().is_some_and(|growth| passes::durable(disk, growth.pass)) {
            let Some(growth) = self.growing.pop_front() else { return };
            if growth.dir == 0 {
                continue;
            }
            let result = self.next_cluster(growth.tail).ok_or(FsError::IoError)
                .and_then(|next| self.write_fat_entry(growth.tail, next))
                .and_then(|()| self.store_known_size(growth.dir));
            if let Err(e) = result {
                crate::serial_println!("exFAT: folder at cluster {} keeps its old size: {:?}", growth.dir, e);
            }
            self.metadata_dirty = true;
        }
    }

    /// The size up to the next cluster that the medium does not have.
    fn store_known_size(&mut self, dir: u32) -> Result<(), FsError> {
        if dir == self.root_cluster {
            return Ok(());
        }
        let chain = self.dir_cluster_chain(dir)?;
        let known = chain.iter().position(|&cluster| self.growing.iter().any(|growth| growth.tail == cluster));
        self.update_dir_size(dir, known.map_or(chain.len(), |at| at + 1))
    }

    /// The folder `dir` gets the chain from `new` on, which has its content.
    /// True if link and size can go to the disk at once.
    pub(super) fn settled(&mut self, dir: u32, new: u32) -> bool {
        // The pass that brings the entry of a new folder has not begun, so it
        // takes these clusters as well, and before the entry.
        let next = passes::next(self.device_id as u8);
        let Some(&pass) = self.new_dirs.get(&dir).filter(|&&pass| pass >= next) else { return false };
        let mut cluster = Some(new);
        while let Some(at) = cluster {
            self.new_dirs.insert(at, pass);
            cluster = self.next_cluster(at);
        }
        true
    }

    /// When entries in this cluster go to the disk.
    pub(super) fn entries_when(&self, cluster: u32) -> When {
        self.new_dirs.get(&cluster).map_or(When::Late, |&pass| When::LateFrom(pass))
    }
}
