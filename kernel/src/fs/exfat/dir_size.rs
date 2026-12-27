//! The size of a directory. Its entry must name whole clusters, and only the
//! last cluster can have an end marker.
use super::dir_part::DirPart;
use super::*;

/// The largest directory that exFAT allows.
const LIMIT: u64 = 256 << 20;
/// Directories to repair at a time, while other programs wait.
const BATCH: usize = 16;

/// Images of older versions store size 0 for directories that have clusters.
/// Other systems then show them as empty.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Repair {
    Wanted,
    /// Something else is damaged. Leave it to a check of the volume.
    Refused,
}

/// Lookups only see the directories on their way. The first one without its
/// size starts a search of the whole volume, a few directories at a time.
pub(super) enum Search {
    Idle,
    /// Directories to read, and those found so far: damaged ones can have a
    /// parent as their child.
    Running(Vec<u32>, BTreeSet<u32>),
    Done,
}

/// The entry set of a directory in its parent.
struct Stream {
    parent: u32,
    part: DirPart,
    at: usize,
}

impl Stream {
    fn range(&self) -> core::ops::Range<usize> {
        self.at..self.at + (1 + self.part.data[self.at + 1] as usize) * 32
    }

    fn set(&self) -> &[u8] {
        &self.part.data[self.range()]
    }

    fn set_mut(&mut self) -> &mut [u8] {
        let range = self.range();
        &mut self.part.data[range]
    }
}

fn size_of(set: &[u8]) -> u64 {
    u64::from_le_bytes(set[56..64].try_into().unwrap())
}

fn sealed(set: &[u8]) -> bool {
    set[2..4] == ExFatFs::entry_set_checksum(set, set.len() / 32).to_le_bytes()
}

fn set_size(set: &mut [u8], size: u64) {
    set[33] = (set[33] & !FLAG_CONTIGUOUS) | 1;
    set[40..48].copy_from_slice(&size.to_le_bytes());
    set[56..64].copy_from_slice(&size.to_le_bytes());
    let checksum = ExFatFs::entry_set_checksum(set, set.len() / 32);
    set[2..4].copy_from_slice(&checksum.to_le_bytes());
}

impl ExFatFs {
    // exFAT has no ".." entry. Use the parent learned during traversal,
    // rechecking the stream by cluster rather than trusting a cached offset.
    fn find_stream(&self, dir: u32) -> Result<Stream, FsError> {
        let parent = *self.dir_parents.borrow().get(&dir).ok_or(FsError::NotFound)?;
        for cluster in self.dir_cluster_chain(parent)? {
            let part = self.read_dir_part(cluster)?;
            let data = &part.data;
            for at in (0..data.len().saturating_sub(63)).step_by(32) {
                let set = &data[at..];
                if set[0] == ENTRY_FILE && set[4] & ATTR_DIRECTORY as u8 != 0
                    && set[32] == ENTRY_STREAM && set[52..56] == dir.to_le_bytes()
                {
                    let count = 1 + set[1] as usize;
                    if count < 3 || count * 32 > set.len() {
                        return Err(FsError::IoError);
                    }
                    return Ok(Stream { parent, at, part });
                }
            }
        }
        Err(FsError::NotFound)
    }

    fn directory_stream(&self, dir: u32) -> Result<Stream, FsError> {
        let stream = self.find_stream(dir)?;
        let set = stream.set();
        // A multi-cluster contiguous stream cannot be extended by following
        // FAT links. Never truncate its existing extent.
        if !sealed(set) || (set[33] & FLAG_CONTIGUOUS != 0 && size_of(set) > self.cluster_size() as u64) {
            return Err(FsError::IoError);
        }
        Ok(stream)
    }

    fn store_dir_size(&mut self, dir: u32, mut stream: Stream, clusters: usize) -> Result<(), FsError> {
        let size = clusters as u64 * self.cluster_size() as u64;
        set_size(stream.set_mut(), size);
        self.write_dir_part(&stream.part)?;
        self.unsized_dirs.get_mut().remove(&dir);
        self.metadata_dirty = true;
        Ok(())
    }

    pub(super) fn update_dir_size(&mut self, dir: u32, clusters: usize) -> Result<(), FsError> {
        let stream = self.directory_stream(dir)?;
        let parent = stream.parent;
        self.store_dir_size(dir, stream, clusters)?;
        self.dir_cache_clear_dir(parent);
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
        if changed { self.write_entries(cluster, &data)?; }
        Ok(())
    }

    pub(super) fn note_unsized(&self, dir: u32) {
        if dir >= 2 {
            self.unsized_dirs.borrow_mut().entry(dir).or_insert(Repair::Wanted);
        }
    }

    /// The clusters of a directory, only if nothing about them is doubtful.
    fn sound_chain(&self, dir: u32) -> Option<Vec<u32>> {
        let limit = (LIMIT / self.cluster_size() as u64) as usize;
        let mut chain = Vec::new();
        let mut cur = dir;
        // The limit also ends a chain with a loop.
        while self.is_valid_cluster(cur) && chain.len() < limit {
            let index = cur as usize - 2;
            if self.bitmap.get(index / 8)? & (1 << (index % 8)) == 0 {
                return None;
            }
            chain.push(cur);
            let at = cur as usize * 4;
            let next = u32::from_le_bytes(self.fat_cache.get(at..at + 4)?.try_into().ok()?);
            if next >= 0xFFFF_FFF8 {
                return Some(chain);
            }
            cur = next;
        }
        None
    }

    /// The set of a directory whose size can be stored. It can be left from
    /// an interrupted repair, with the size and the checksum in different
    /// sectors, and only one of them on the disk.
    fn repairable(&self, dir: u32) -> Result<Option<(Stream, Vec<u32>)>, FsError> {
        let stream = self.find_stream(dir)?;
        let set = stream.set();
        let Some(chain) = self.sound_chain(dir) else { return Ok(None) };
        let size = chain.len() as u64 * self.cluster_size() as u64;
        let known = sealed(set) || [0, size].into_iter().any(|other| {
            let mut copy = set.to_vec();
            set_size(&mut copy, other);
            copy[2..4] == set[2..4]
        });
        // Without FAT links, only the size could tell the length.
        let ours = known && set[33] & FLAG_CONTIGUOUS == 0 && (size_of(set) == 0 || size_of(set) == size);
        Ok(ours.then_some((stream, chain)))
    }

    /// Store the real size of a directory if it is missing.
    pub(super) fn repair_dir_size(&mut self, dir: u32) {
        if self.unsized_dirs.get_mut().get(&dir) != Some(&Repair::Wanted) {
            return;
        }
        if self.is_growing(dir) {
            // The medium does not know all its clusters. It gets a size then.
            return;
        }
        let result = self.repairable(dir).and_then(|found| {
            let Some((stream, chain)) = found else { return Ok(false) };
            for &cluster in &chain[..chain.len() - 1] {
                self.remove_end_markers(cluster)?;
            }
            self.store_dir_size(dir, stream, chain.len())?;
            Ok(true)
        });
        if !matches!(result, Ok(true)) {
            crate::serial_println!("exFAT: directory at cluster {} keeps its wrong size: {:?}", dir, result);
            self.unsized_dirs.get_mut().insert(dir, Repair::Refused);
        }
    }

    /// Search and repair some directories. More follow with the next change.
    pub(super) fn repair_dir_sizes(&mut self) {
        let is_wanted = |state: &Repair| *state == Repair::Wanted;
        if matches!(self.size_search, Search::Idle) && self.unsized_dirs.get_mut().values().any(is_wanted) {
            self.size_search = Search::Running(vec![self.root_cluster], BTreeSet::new());
        }
        if let Search::Running(mut todo, mut seen) = core::mem::replace(&mut self.size_search, Search::Done) {
            for _ in 0..BATCH {
                let Some(dir) = todo.pop() else { break };
                for child in self.search_dir(dir) {
                    if seen.insert(child) { todo.push(child); }
                }
            }
            if !todo.is_empty() {
                self.size_search = Search::Running(todo, seen);
                self.metadata_dirty = true;
            }
        }
        let wanted: Vec<u32> = self.unsized_dirs.get_mut().iter()
            .filter(|(_, state)| is_wanted(state)).map(|(&dir, _)| dir).take(BATCH).collect();
        for dir in wanted {
            self.repair_dir_size(dir);
        }
    }

    /// Note the children that need their size. Returns all of them.
    fn search_dir(&self, dir: u32) -> Vec<u32> {
        let mut children = Vec::new();
        let mut raw = Vec::new();
        for cluster in self.sound_chain(dir).unwrap_or_default() {
            let Ok(part) = self.read_dir_part(cluster) else { return children };
            raw.extend_from_slice(&part.data);
        }
        let mut at = 0;
        while at + 64 <= raw.len() {
            let set = &raw[at..];
            let count = 1 + set[1] as usize;
            if set[0] != ENTRY_FILE || set[32] != ENTRY_STREAM || count < 3 || count * 32 > set.len() {
                at += 32;
                continue;
            }
            let child = u32::from_le_bytes(set[52..56].try_into().unwrap());
            if set[4] & ATTR_DIRECTORY as u8 != 0 && self.is_valid_cluster(child) {
                children.push(child);
                if size_of(set) == 0 || !sealed(&set[..count * 32]) {
                    self.dir_parents.borrow_mut().insert(child, dir);
                    self.note_unsized(child);
                }
            }
            at += count * 32;
        }
        children
    }

    pub(super) fn extend_directory(&mut self, dir: u32, tail: u32, entry: &[u8]) -> Result<u32, FsError> {
        let cs = self.cluster_size() as usize;
        let chain = self.dir_cluster_chain(dir)?;
        if entry.len() > cs || chain.last() != Some(&tail) {
            return Err(FsError::IoError);
        }
        let stream = if dir == self.root_cluster { None } else { Some(self.directory_stream(dir)?) };
        self.remove_end_markers(tail)?;
        // Several at once for a large folder, so that this is rare.
        let wanted = (chain.len() as u32 / 2).clamp(1, 32);
        let count = if self.free_clusters > wanted * 64 { wanted } else { 1 };
        let new = self.alloc_clusters(count)?;
        let result = (|| {
            // What the entry refers to, and the chain of the new clusters.
            self.store_tables()?;
            let mut cluster = Some(new);
            while let Some(at) = cluster {
                cluster = self.next_cluster(at);
                let mut buf = vec![0u8; cs];
                if cluster.is_some() {
                    buf.iter_mut().step_by(32).for_each(|kind| *kind = 1);
                }
                if at == new {
                    buf[..entry.len()].copy_from_slice(entry);
                }
                self.write_cluster(at, &buf)?;
            }
            // Nobody may find the old content of these clusters in the folder.
            let at_once = self.settled(dir, new);
            if !at_once && stream.as_ref().is_some_and(|stream| stream.parent == self.link_store) {
                // Names elsewhere depend on these entries.
                self.link_barrier()?;
            } else if !at_once {
                self.write_fat_entry(tail, new)?;
                self.note_growth(dir, tail);
                return Ok(());
            }
            self.write_fat_entry(tail, new)?;
            match stream {
                Some(stream) => {
                    let parent = stream.parent;
                    self.store_dir_size(dir, stream, chain.len() + count as usize)?;
                    self.dir_cache_clear_dir(parent);
                    Ok(())
                }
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
