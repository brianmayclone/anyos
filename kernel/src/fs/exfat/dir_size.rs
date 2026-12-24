//! The size of a directory. Its entry must name whole clusters, and only the
//! last cluster can have an end marker.
use super::dir_part::DirPart;
use super::*;

/// The entry set of a directory in its parent.
struct Stream {
    parent: u32,
    part: DirPart,
    at: usize,
}

impl ExFatFs {
    // exFAT has no ".." entry. Use the parent learned during traversal,
    // rechecking the stream by cluster rather than trusting a cached offset.
    fn directory_stream(&self, dir: u32) -> Result<Stream, FsError> {
        let parent = *self.dir_parents.borrow().get(&dir).ok_or(FsError::NotFound)?;
        for cluster in self.dir_cluster_chain(parent)? {
            let part = self.read_dir_part(cluster)?;
            let data = &part.data;
            for at in (0..data.len().saturating_sub(63)).step_by(32) {
                let set = &data[at..];
                if set[0] != ENTRY_FILE || set[4] & ATTR_DIRECTORY as u8 == 0
                    || set[32] != ENTRY_STREAM || set[52..56] != dir.to_le_bytes()
                {
                    continue;
                }
                let count = 1 + set[1] as usize;
                if count < 3 || count * 32 > set.len()
                    || set[2..4] != Self::entry_set_checksum(set, count).to_le_bytes()
                {
                    return Err(FsError::IoError);
                }
                // A multi-cluster contiguous stream cannot be extended by
                // following FAT links. Never truncate its existing extent.
                if set[33] & FLAG_CONTIGUOUS != 0
                    && u64::from_le_bytes(set[56..64].try_into().unwrap()) > self.cluster_size() as u64
                {
                    return Err(FsError::IoError);
                }
                return Ok(Stream { parent, part, at });
            }
        }
        Err(FsError::NotFound)
    }

    fn store_dir_size(&mut self, dir: u32, mut stream: Stream, clusters: usize) -> Result<(), FsError> {
        let set = &mut stream.part.data[stream.at..];
        let size = (clusters as u64 * self.cluster_size() as u64).to_le_bytes();
        set[33] = (set[33] & !FLAG_CONTIGUOUS) | 1;
        set[40..48].copy_from_slice(&size);
        set[56..64].copy_from_slice(&size);
        let checksum = Self::entry_set_checksum(set, 1 + set[1] as usize);
        set[2..4].copy_from_slice(&checksum.to_le_bytes());
        self.write_dir_part(&stream.part)?;
        self.dir_cache_clear_dir(stream.parent);
        self.unsized_dirs.get_mut().remove(&dir);
        self.metadata_dirty = true;
        Ok(())
    }

    /// An end marker terminates the entire directory, even across FAT links.
    /// Leave unused slots reusable as inactive entries.
    fn remove_end_markers(&mut self, cluster: u32) -> Result<(), FsError> {
        let mut data = vec![0u8; self.cluster_size() as usize];
        self.read_cluster(cluster, &mut data)?;
        let mut changed = false;
        for slot in data.chunks_exact_mut(32).filter(|slot| slot[0] == 0) {
            slot[0] = 1;
            changed = true;
        }
        if changed { self.write_cluster(cluster, &data)?; }
        Ok(())
    }

    /// Store the real size if an older version has stored none.
    pub(super) fn repair_dir_size(&mut self, dir: u32) {
        if !self.unsized_dirs.get_mut().remove(&dir) {
            return;
        }
        let result = self.dir_cluster_chain(dir).and_then(|chain| {
            let stream = self.directory_stream(dir)?;
            for &cluster in &chain[..chain.len() - 1] {
                self.remove_end_markers(cluster)?;
            }
            self.store_dir_size(dir, stream, chain.len())
        });
        if let Err(e) = result {
            // The directory is still usable as before.
            crate::serial_println!("exFAT: directory {} keeps size 0: {:?}", dir, e);
        }
    }

    pub(super) fn extend_directory(&mut self, dir: u32, tail: u32, entry: &[u8]) -> Result<u32, FsError> {
        let cs = self.cluster_size() as usize;
        let chain = self.dir_cluster_chain(dir)?;
        if entry.len() > cs || chain.last() != Some(&tail) {
            return Err(FsError::IoError);
        }
        let stream = if dir == self.root_cluster { None } else { Some(self.directory_stream(dir)?) };
        self.remove_end_markers(tail)?;
        let mut buf = vec![0u8; cs];
        buf[..entry.len()].copy_from_slice(entry);
        let new = self.alloc_cluster()?;
        let result = (|| {
            self.write_cluster(new, &buf)?;
            if stream.as_ref().is_some_and(|stream| stream.parent == self.link_store) {
                self.link_barrier()?;
            }
            self.write_fat_entry(tail, new)?;
            match stream {
                Some(stream) => self.store_dir_size(dir, stream, chain.len() + 1),
                None => Ok(()),
            }
        })();
        if let Err(err) = result {
            self.write_fat_entry(tail, EXFAT_EOC)?;
            self.free_chain(new, false, cs as u64)?;
            return Err(err);
        }
        self.metadata_dirty = true;
        self.set_dir_insert_hint(dir, new);
        Ok(new)
    }
}
