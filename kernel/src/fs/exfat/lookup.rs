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

/// Names are found in any letter case. This tells whether two that mean the
/// same file are written the same way: a bit for every small letter. A name
/// that is longer has the highest bit, and equal ones can still differ.
pub(super) fn spelling(units: impl Iterator<Item = u16>) -> u128 {
    units.enumerate().fold(0, |bits, (at, unit)| match at {
        0..127 => bits | u128::from((0x61..=0x7A).contains(&unit)) << at,
        _ => bits | LONG,
    })
}

const LONG: u128 = 1 << 127;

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

    /// What the VFS learns about an entry beside its type, see `case_pairs`.
    pub(super) fn marks_of(&self, found: &FoundEntry, dir: u32, name: &str) -> u8 {
        let other = self.spelled_otherwise(found, dir, name);
        case_pairs::marks(found.attributes) | if other { case_pairs::OTHER_CASE } else { 0 }
    }

    /// Whether the name of the entry differs from this one in letter case. Also
    /// if the disk does not answer: a program must not write to a wrong file.
    pub(crate) fn other_case(&self, dir: u32, name: &str) -> bool {
        self.entry_named(dir, name).map_or(true, |found| found.is_some_and(|found| self.spelled_otherwise(&found, dir, name)))
    }

    fn spelled_otherwise(&self, found: &FoundEntry, dir: u32, name: &str) -> bool {
        let wanted = spelling(name.encode_utf16());
        if found.spelling != wanted {
            return true;
        }
        wanted & LONG != 0 && !self.read_dir_raw(dir).is_ok_and(|raw| {
            self.find_entry_in_buf(&raw, name).is_some_and(|entry| {
                let at = entry.file_entry_offset;
                let on_disk = Self::collect_name(&raw, at, entry.secondary_count, raw[at + 35].into());
                on_disk.into_iter().map(allowed_unit).eq(name.encode_utf16().map(allowed_unit))
            })
        })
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
