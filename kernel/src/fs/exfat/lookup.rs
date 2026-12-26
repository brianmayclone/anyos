//! Finding a name in a directory.
//!
//! Programs ask for many names that do not exist: a library in every directory
//! of the search path, a setting that nobody made. The answer needs the whole
//! directory. After the second such question it is kept as a complete index,
//! which can also say that a name is missing.
use super::*;

/// Directories with a recent question for a missing name.
pub(super) struct Missed {
    dirs: [u32; 32],
    next: usize,
}

impl Missed {
    pub(super) const fn new() -> Self {
        Self { dirs: [0; 32], next: 0 }
    }

    /// Note the directory. True if it was noted before.
    fn again(&mut self, dir: u32) -> bool {
        if self.dirs.contains(&dir) {
            return true;
        }
        self.dirs[self.next] = dir;
        self.next = (self.next + 1) % self.dirs.len();
        false
    }
}

impl ExFatFs {
    pub(super) fn entry_named(&self, dir: u32, name: &str) -> Result<Option<FoundEntry>, FsError> {
        if let Some(found) = self.dir_cache_lookup(dir, name) {
            return Ok(Some(found));
        }
        // Characters above ASCII can be stored in more than one way.
        if name.is_ascii() && self.dir_cache_is_indexed(dir) {
            return Ok(None);
        }
        let raw = self.read_dir_raw(dir)?;
        let found = self.find_entry_in_buf(&raw, name);
        if let Some(found) = found {
            self.dir_cache_insert(dir, name, found);
        } else if !self.dir_cache_is_indexed(dir)
            && raw.len() / 96 <= DIR_LOOKUP_CACHE_LIMIT / 4
            && self.missed.borrow_mut().again(dir)
        {
            self.dir_cache_clear_dir(dir);
            if self.index_dir_entries_from_buf(dir, &raw) {
                self.dir_cache_mark_indexed(dir);
            }
        }
        Ok(found)
    }

    /// A change that failed on the disk can have happened in part. Forget what
    /// is known about these directories then.
    pub(super) fn changed<T>(&self, dirs: &[u32], result: Result<T, FsError>) -> Result<T, FsError> {
        if matches!(result, Err(FsError::IoError | FsError::NoSpace)) {
            dirs.iter().for_each(|&dir| self.dir_cache_clear_dir(dir));
        }
        result
    }

    /// A complete index must say the same as the directory itself.
    #[cfg(feature = "kunit")]
    pub(super) fn index_agrees(&self, dir: u32) -> bool {
        if !self.dir_cache_is_indexed(dir) {
            return true;
        }
        let Ok(names) = self.read_dir(dir) else { return true };
        let Ok(raw) = self.read_dir_raw(dir) else { return true };
        let cache = unsafe { &*self.dir_lookup_cache.get() };
        let kept = || cache.buckets.iter().flatten().filter(|entry| entry.dir_cluster == dir);
        let place = |found: Option<FoundEntry>| found.map(|f| (f.first_cluster, f.data_length, f.attributes, f.mode));
        names.iter().all(|entry| self.dir_cache_lookup(dir, &entry.name).is_some())
            && kept().all(|entry| place(Some(entry.found)) == place(self.find_entry_in_buf(&raw, &entry.name)))
    }
}
