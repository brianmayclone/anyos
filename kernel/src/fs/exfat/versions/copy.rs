//! Files that are changed inside keep their clusters, so what they had is
//! copied before the first change. This goes in parts, and the volume is free
//! for others between them. The caller makes sure that the file stays as it is
//! meanwhile.
use super::{index::Version, pending, *};

/// Larger files have no version when they are changed inside.
const LARGEST: u64 = 64 << 20;
const PART: usize = 1 << 20;

pub(crate) struct Job {
    id: Id,
    folder: u32,
    name: String,
    set: Vec<u8>,
    from: u32,
    size: u64,
    to: u32,
    done: u64,
}

impl ExFatFs {
    /// None if the file needs no version now, or there is no room for one.
    /// Older versions are not given up for it.
    pub(crate) fn begin_copy(&mut self, folder: u32, name: &str, inode: u32, size: u64) -> Option<Job> {
        let first = decode_inode(inode).0;
        let needed = size.div_ceil(u64::from(self.cluster_size()));
        if !self.versions.enabled || size > LARGEST || first < 2 || u64::from(self.free_clusters) < 2 * needed
            || self.versions.records.is_none() || self.pinned_swap.contains(&first) || self.is_unwritten(first)
        {
            return None;
        }
        let set = self.place(folder, name).ok()?.set().to_vec();
        if u16::from_le_bytes([set[4], set[5]]) & !u16::from(DOS_MASK) != 0 {
            return None;
        }
        let (id, _) = self.keeping(true, |fs| fs.next_version(mark_of(&set), size, false))?;
        Some(Job { id, folder, name: String::from(name), set, from: inode, size, to: 0, done: 0 })
    }

    /// Returns whether all is copied.
    pub(crate) fn copy_part(&mut self, job: &mut Job) -> Result<bool, FsError> {
        let mut data = vec![0; (job.size - job.done).min(PART as u64) as usize];
        if self.read_file(job.from, job.done, &mut data)? != data.len() {
            return Err(FsError::IoError);
        }
        let busy = core::mem::replace(&mut self.versions.busy, true);
        let written = self.write_file(job.to, job.done, &data, job.done);
        self.versions.busy = busy;
        (job.to, job.done) = written?;
        Ok(job.done == job.size)
    }

    /// The copy has no entry before, so an interruption leaves no wrong version.
    pub(crate) fn finish_copy(&mut self, job: Job) -> Result<(), FsError> {
        let (first, contiguous) = decode_inode(job.to);
        let Some((now, _)) = timestamps::changed_now(false).mtime else { return Err(FsError::IoError) };
        let clusters = self.chain_count(first, contiguous, job.size);
        let version = Version { clusters, ..pending::describe(&job.set, (first, contiguous, job.size), now) };
        let file = job.set[..32].try_into().map_err(|_| FsError::IoError)?;
        let busy = core::mem::replace(&mut self.versions.busy, true);
        let entered = self.enter_version(job.id, &version, &file);
        self.versions.busy = busy;
        match entered {
            Ok(()) => {}
            // It can have an entry.
            Err(FsError::IoError) => return Err(FsError::IoError),
            Err(e) => {
                self.drop_copy(job);
                return Err(e);
            }
        }
        self.versions.index.add(job.id, version);
        self.show_free();
        self.metadata_dirty = true;
        let marked = self.edit_entry(job.folder, &job.name, |set| {
            set_mark(set, (job.id.0, job.id.1 as u16));
            Ok(())
        });
        if marked.is_err() {
            self.remove_version(job.id);
        }
        marked
    }

    pub(crate) fn drop_copy(&mut self, job: Job) {
        let (first, contiguous) = decode_inode(job.to);
        let _ = self.free_chain(first, contiguous, job.done);
    }
}
