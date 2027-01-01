//! ValidDataLength: a file can be longer than what was written to it. The
//! rest reads as zeros, whatever its clusters contain (#2283).
use super::*;

/// Growing by less than this writes the zeros at once.
const SMALL: u64 = 1 << 20;
/// Zeros written in one step while other programs wait for the volume.
const STEP: u64 = 4 << 20;
const SECTOR: u64 = 512;

/// State of a file whose end was not written. It stays until the directory
/// entry on the disk says that everything is valid.
#[derive(Clone, Copy)]
pub(super) struct Valid {
    len: u64,
    /// The directory entry does not know `len` yet.
    changed: bool,
    /// Offset and number of a cluster at or before `len`.
    near: (u64, u32),
}

impl ExFatReadPlan {
    /// Only the first `valid` bytes of `buf` come from the disk.
    pub(super) fn execute_partly_valid(&self, offset: u64, buf: &mut [u8], valid: usize) -> Result<usize, FsError> {
        let (stored, zeros) = buf.split_at_mut(valid);
        let n = self.execute_range(offset, stored)?;
        if n < stored.len() {
            return Ok(n);
        }
        zeros.fill(0);
        Ok(buf.len())
    }
}

impl ExFatFs {
    /// Called for every entry that was looked up. What memory knows is newer.
    pub(super) fn note_valid(&self, found: &FoundEntry) {
        if found.valid_length < found.data_length
            && !found.unwritten
            && found.attributes & (ATTR_DIRECTORY | ATTR_SYMLINK) == 0
        {
            self.valid.borrow_mut().entry(found.first_cluster).or_insert(Valid {
                len: found.valid_length,
                changed: false,
                near: (0, found.first_cluster),
            });
        }
    }

    /// Content behind this offset reads as zeros.
    pub(super) fn valid_limit(&self, first: u32) -> u64 {
        self.valid.borrow().get(&first).map_or(u64::MAX, |v| v.len)
    }

    /// Only the first `valid` bytes of `buf` come from the disk.
    pub(super) fn read_partly_valid(&self, inode: u32, offset: u64, buf: &mut [u8], valid: usize) -> Result<usize, FsError> {
        let (stored, zeros) = buf.split_at_mut(valid);
        let n = self.read_file(inode, offset, stored)?;
        if n < stored.len() {
            return Ok(n);
        }
        zeros.fill(0);
        Ok(buf.len())
    }

    /// Whether writing to this file can change its valid length.
    pub(crate) fn is_partly_valid(&self, inode: u32) -> bool {
        self.valid.borrow().contains_key(&decode_inode(inode).0)
    }

    pub(super) fn valid_changed(&self, inode: u32) -> bool {
        self.valid.borrow().get(&decode_inode(inode).0).is_some_and(|v| v.changed)
    }

    pub(super) fn forget_valid(&mut self, first: u32) {
        self.valid.get_mut().remove(&first);
    }

    fn set_valid(&mut self, first: u32, len: u64, near: (u64, u32)) {
        self.valid.get_mut().insert(first, Valid { len, changed: true, near });
    }

    /// `end` bytes of a file with `size` bytes were written.
    pub(super) fn written_up_to(&mut self, first: u32, end: u64, size: u64) {
        if let Some(valid) = self.valid.get_mut().get_mut(&first) {
            if end > valid.len {
                valid.len = if end >= size { u64::MAX } else { end };
                valid.changed = true;
            }
        }
    }

    /// Some of its clusters are about to be released.
    pub(super) fn shrink_valid(&mut self, first: u32, size: u64) {
        if let Some(valid) = self.valid.get_mut().get_mut(&first) {
            if valid.len >= size {
                *valid = Valid { len: u64::MAX, changed: true, near: (0, first) };
            }
        }
    }

    /// Whether the first `end` bytes can be overwritten in place.
    pub(crate) fn is_written(&self, inode: u32, end: u64) -> bool {
        end <= self.valid_limit(decode_inode(inode).0)
    }

    /// The valid length for a directory entry with `size` bytes. Call
    /// `content_first` before the folder is read.
    pub(super) fn valid_for_entry(&self, first: u32, size: u64) -> u64 {
        self.valid_limit(first).min(size)
    }

    /// An interruption must not find an entry that calls more valid than the
    /// disk has: the old content of the clusters would appear. Therefore the
    /// content reaches the disk before an entry that has `stored` so far gets
    /// more. Returns true if that happened now. The barrier also changes
    /// folders, for example the size of one that has grown, so the caller must
    /// read the entry again. `done` keeps it from happening twice.
    pub(super) fn content_first(&mut self, first: u32, size: u64, stored: u64, done: &mut bool) -> Result<bool, FsError> {
        if *done || self.valid_for_entry(first, size) <= stored || !self.valid.get_mut().contains_key(&first) {
            return Ok(false);
        }
        self.link_barrier()?;
        *done = true;
        Ok(true)
    }

    /// Make a file longer without writing to the new part. None if that part
    /// is so small that zeros are written.
    pub(super) fn grow_at_once(
        &mut self, dir: u32, name: &str, first: u32, old_size: u64, new_size: u64,
    ) -> Result<Option<u32>, FsError> {
        if new_size - self.valid_limit(first).min(old_size) <= SMALL {
            return Ok(None);
        }
        let inode = self.grow_unwritten(first, old_size, new_size)?;
        self.update_entry(dir, name, new_size, inode)?;
        Ok(Some(inode))
    }

    /// Before a rename: the old name gets what was written so far, so that both
    /// names say the same. `complete_rename` only knows a half stored new name
    /// by that. Returns whether folders were written.
    pub(super) fn store_valid(&mut self, dir: u32, name: &str, found: &FoundEntry) -> Result<bool, FsError> {
        let (first, size) = (found.first_cluster, found.data_length);
        if found.link().is_some() || found.unwritten
            || !self.content_first(first, size, found.valid_length, &mut false)?
        {
            return Ok(false);
        }
        let valid = self.valid_for_entry(first, size);
        self.edit_entry(dir, name, |set| {
            set[40..48].copy_from_slice(&valid.to_le_bytes());
            Ok(())
        })?;
        self.valid_stored(first, size);
        self.link_barrier()?;
        Ok(true)
    }

    pub(super) fn valid_stored(&mut self, first: u32, size: u64) {
        let map = self.valid.get_mut();
        match map.get_mut(&first) {
            Some(valid) if valid.len < size => valid.changed = false,
            Some(_) => { map.remove(&first); }
            None => {}
        }
    }

    /// Write zeros from the valid length towards `target`, in a small step.
    /// Returns true if the caller should release the volume and call again.
    pub(crate) fn fill_step(&mut self, inode: u32, size: u64, target: u64) -> Result<bool, FsError> {
        let (first, contiguous) = decode_inode(inode);
        let Some(valid) = self.valid.get_mut().get(&first).copied() else { return Ok(false) };
        let target = target.min(size);
        if valid.len >= target {
            return Ok(false);
        }
        if contiguous {
            self.materialize_contiguous_chain(first, size)?;
        }
        let end = target.min((valid.len / STEP + 1) * STEP);
        let near = self.zero_range(valid.near, valid.len, end)?;
        self.set_valid(first, if end >= size { u64::MAX } else { end }, near);
        Ok(end < target)
    }

    /// Zero the gap before a write. Extends the chain if necessary.
    pub(super) fn fill_before(&mut self, first: u32, size: u64, offset: u64) -> Result<(), FsError> {
        let known = self.valid.get_mut().get(&first).copied();
        let from = known.map_or(size, |v| v.len.min(size));
        let near = known.map(|v| v.near).filter(|near| near.0 <= from).unwrap_or((0, first));
        if offset > from {
            let near = self.zero_range(near, from, offset)?;
            if known.is_some() {
                self.set_valid(first, if offset >= size { u64::MAX } else { offset }, near);
            }
        }
        Ok(())
    }

    /// Only the sector with `from` is read back: complete sectors before it
    /// can be overwritten at the same time without the volume lock.
    fn zero_range(&mut self, near: (u64, u32), from: u64, to: u64) -> Result<(u64, u32), FsError> {
        let cs = self.cluster_size() as u64;
        let (mut at, mut cluster) = near;
        debug_assert!(at <= from);
        let zeros = vec![0u8; (to - from).next_multiple_of(cs).min(256 * 1024) as usize];
        let mut pos = from;
        while pos < to {
            while at + cs <= pos {
                cluster = match self.next_cluster(cluster) {
                    Some(next) => next,
                    None => {
                        let new = self.alloc_cluster()?;
                        self.write_fat_entry(cluster, new)?;
                        new
                    }
                };
                at += cs;
            }
            let within = pos - at;
            let mut lba = self.cluster_to_lba(cluster)? + (within / SECTOR) as u32;
            let head = within % SECTOR;
            if head != 0 {
                let mut sector = [0u8; SECTOR as usize];
                self.read_sectors(lba, 1, &mut sector)?;
                sector[head as usize..].fill(0);
                self.write_sectors(lba, 1, &sector)?;
                self.drop_cached_cluster(cluster);
                pos += SECTOR - head;
                continue;
            }
            // Neighbouring clusters in one request. Zeros behind `to` do no
            // harm: that part is not valid or not in the file.
            let (first, mut last, mut room) = (cluster, cluster, cs - within);
            while room < to - pos && room + cs <= zeros.len() as u64 {
                match self.next_cluster(last) {
                    Some(next) if next == last + 1 => { last = next; room += cs; }
                    _ => break,
                }
            }
            while room > 0 {
                let n = room.min(zeros.len() as u64);
                self.write_sectors(lba, (n / SECTOR) as u32, &zeros[..n as usize])?;
                lba += (n / SECTOR) as u32;
                room -= n;
                pos += n;
            }
            for c in first..=last {
                self.drop_cached_cluster(c);
            }
            at += u64::from(last - first) * cs;
            cluster = last;
        }
        self.metadata_dirty = true;
        Ok((at, cluster))
    }

    fn drop_cached_cluster(&self, cluster: u32) {
        unsafe { &mut *self.cluster_cache.get() }.invalidate(cluster);
    }

    /// Change a part of a cluster without touching its other sectors.
    pub(super) fn write_part(&self, cluster: u32, start: usize, data: &[u8]) -> Result<(), FsError> {
        let sector = SECTOR as usize;
        let (first, last) = (start / sector, (start + data.len()).div_ceil(sector));
        let lba = self.cluster_to_lba(cluster)? + first as u32;
        let mut buf = vec![0u8; (last - first) * sector];
        self.read_sectors(lba, (last - first) as u32, &mut buf)?;
        buf[start - first * sector..][..data.len()].copy_from_slice(data);
        self.write_sectors(lba, (last - first) as u32, &buf)?;
        self.drop_cached_cluster(cluster);
        Ok(())
    }

    /// Reserve clusters for a longer file without writing its content.
    /// Returns the first cluster. The caller has checked the free space.
    pub(super) fn grow_unwritten(&mut self, first: u32, old_size: u64, new_size: u64) -> Result<u32, FsError> {
        let mut missing = u32::try_from(new_size.div_ceil(self.cluster_size() as u64))
            .map_err(|_| FsError::NoSpace)?;
        let mut last = first;
        if first >= 2 {
            missing -= 1;
            while let Some(next) = self.next_cluster(last) {
                last = next;
                missing = missing.saturating_sub(1);
            }
        }
        let (mut head, mut tail) = (0, 0);
        let mut run = missing;
        while missing > 0 {
            // The largest free runs first, for a fragmented volume.
            while run > 1 && self.find_free_run_idx(run).is_none() {
                run = run.div_ceil(2);
            }
            let linked = self.alloc_clusters(run).and_then(|new| {
                if head == 0 { head = new; } else { self.write_fat_entry(tail, new)?; }
                tail = new;
                while let Some(next) = self.next_cluster(tail) { tail = next; }
                Ok(())
            });
            if let Err(e) = linked {
                if head != 0 { self.free_chain(head, false, 0)?; }
                return Err(e);
            }
            missing -= run;
            run = run.min(missing);
        }
        let start = if first >= 2 { first } else { head };
        if first >= 2 && head != 0 {
            self.write_fat_entry(last, head)?;
        }
        let known = self.valid.get_mut().get(&start).copied();
        let len = known.map_or(old_size, |v| v.len.min(old_size));
        let near = known.map(|v| v.near).filter(|near| near.0 <= len).unwrap_or((0, start));
        self.set_valid(start, len, near);
        self.metadata_dirty = true;
        Ok(start)
    }
}

impl ExFatFsDriver {
    /// Zero the file up to `target` before a write behind its valid length.
    /// Other programs can use the volume between the steps.
    pub(crate) fn fill_before_write(&self, inode: u32, size: u64, target: u64) -> Result<(), FsError> {
        while self.lock_inner().fill_step(inode, size, target)? {
            crate::task::scheduler::schedule();
        }
        Ok(())
    }

    /// Whether the directory entry may still lack a longer valid length.
    /// Never waits, because the caller holds the VFS lock.
    pub(crate) fn valid_pending(&self, inode: u32) -> bool {
        self.try_lock_inner().map_or(true, |fs| fs.valid_changed(inode))
    }
}
