//! Hard links on exFAT.
//!
//! The format allows one directory entry per cluster chain. The first link
//! moves the only stream entry to a hidden store on the same volume, and
//! every visible name becomes an empty entry that carries the number of that
//! object. Files with a single name are never touched.
//!
//! Lookups report `FsError::HardLink(id)` for such a name, so that a caller
//! which does not know about links fails instead of using the empty entry.
//! The VFS repeats the operation on the object.
//!
//! Power loss: the block cache does not order writes, so a name can reach the
//! medium before its object. Each name therefore describes the stream in
//! reserved bytes, and `recover_links` can restore a missing object. A durable
//! marker in the store requests this check, which also recounts the names. An
//! object without names is released only after their removal is durable. Its
//! description can then never be mistaken for one of a missing object. In the
//! same way, clusters are free only after the entry of the object is gone, and
//! directories of the store are complete before they are used.

use super::*;
use alloc::format;
use core::sync::atomic::AtomicBool;

pub(crate) const STORE: &str = ".anyos-links";
const MARKER: &str = "dirty";
/// Custom attribute, like ATTR_SYMLINK in a bit that exFAT reserves.
pub(super) const ATTR_LINK: u16 = 0x0800;
/// The count uses reserved bytes of the object's File entry.
const COUNT: core::ops::Range<usize> = 25..29;

/// Set once a mounted volume has a store. Avoids extra lookups without one.
static ANY: AtomicBool = AtomicBool::new(false);

pub(crate) fn any() -> bool {
    ANY.load(AtomicOrdering::Acquire)
}

/// Programs must not see this store, nor that of the versions, under any
/// path. The latter holds for volumes without one as well: nobody else may
/// create it.
pub(crate) fn hidden(path: &str) -> bool {
    path.split('/').any(|part| part.starts_with('.')
        && (any() && part.eq_ignore_ascii_case(STORE) || part.eq_ignore_ascii_case(versions::STORE)))
}

/// Path of an object, relative to the root of its volume.
pub(crate) fn object_path(id: u32) -> String {
    format!("/{}/{:02x}/{:08x}", STORE, id & 0xff, id)
}

/// Inverse of `object_path`, for a path with any mount prefix.
pub(crate) fn object_id(path: &str) -> Option<u32> {
    let mut parts = path.rsplit('/');
    let name = parts.next()?;
    (parts.nth(1)? == STORE).then(|| u32::from_str_radix(name, 16).ok())?
}

pub(super) fn object_name(id: u32) -> String {
    format!("{:08x}", id)
}

impl FoundEntry {
    /// The owner fields of a name hold the number. Its mode stays readable.
    pub(super) fn link(&self) -> Option<u32> {
        (self.attributes & ATTR_LINK != 0).then(|| self.uid as u32 | (self.gid as u32) << 16)
    }

    /// Fail for a name whose stream is in the store.
    pub(super) fn plain(self) -> Result<Self, FsError> {
        match self.link() {
            Some(id) => Err(FsError::HardLink(id)),
            None => Ok(self),
        }
    }
}

/// What a name knows about its stream. Used only if the object is missing.
#[derive(Clone, Copy)]
struct Stream {
    first: u32,
    len: u64,
    contiguous: bool,
    uid: u16,
    gid: u16,
}

const FAR: u64 = 1 << 47;

impl Stream {
    fn of(file: &FoundEntry) -> Self {
        Self {
            first: file.first_cluster,
            len: file.data_length,
            contiguous: file.contiguous,
            uid: file.uid,
            gid: file.gid,
        }
    }

    /// Reserved bytes of the File and Stream entries only. Other systems see
    /// a valid empty file without clusters.
    fn write(&self, set: &mut [u8]) {
        let len = self.len | if self.contiguous { FAR } else { 0 };
        let len = len.to_le_bytes();
        let (uid, gid) = (self.uid.to_le_bytes(), self.gid.to_le_bytes());
        set[25..29].copy_from_slice(&len[..4]);
        set[29..32].copy_from_slice(&[uid[0], uid[1], gid[0]]);
        set[34] = gid[1];
        set[38..40].copy_from_slice(&len[4..6]);
        // Unique, so that this entry alone identifies the object.
        set[48..52].copy_from_slice(&self.first.to_le_bytes());
    }

    fn read(set: &[u8]) -> Self {
        let mut len = [0; 8];
        len[..4].copy_from_slice(&set[25..29]);
        len[4..6].copy_from_slice(&set[38..40]);
        let len = u64::from_le_bytes(len);
        Self {
            first: u32::from_le_bytes(set[48..52].try_into().unwrap()),
            len: len & !FAR,
            contiguous: len & FAR != 0,
            uid: u16::from_le_bytes([set[29], set[30]]),
            gid: u16::from_le_bytes([set[31], set[34]]),
        }
    }
}

/// Turn an entry set into a name of the object, keeping name and times.
fn make_name(set: &mut [u8], id: u32, stream: Stream, mode: u16) {
    set[4..6].copy_from_slice(&(ATTR_LINK | ATTR_ARCHIVE).to_le_bytes());
    set[6..10].copy_from_slice(&id.to_le_bytes());
    set[10..12].copy_from_slice(&mode.to_le_bytes());
    set[33] = 1; // AllocationPossible, no clusters
    set[40..48].fill(0);
    set[52..64].fill(0);
    stream.write(set);
    seal(set);
}

fn seal(set: &mut [u8]) {
    let sum = ExFatFs::entry_set_checksum(set, set.len() / 32);
    set[2..4].copy_from_slice(&sum.to_le_bytes());
}

pub(super) fn sealed(set: &[u8]) -> bool {
    set[2..4] == ExFatFs::entry_set_checksum(set, set.len() / 32).to_le_bytes()
}

/// The part with the name was not stored when the entry was created.
fn half_created(set: &[u8]) -> bool {
    let name = ExFatFs::collect_name(set, 0, set[1], set[35] as usize);
    !sealed(set) && set[36..38] != ExFatFs::name_hash(&name).to_le_bytes()
}

/// Visit the active entry sets of a directory.
pub(super) fn each_entry(raw: &[u8], mut visit: impl FnMut(usize, &[u8], u16, u32)) {
    let mut i = 0;
    while i + 64 <= raw.len() {
        let total = 1 + raw[i + 1] as usize;
        if total < 2 || raw[i] != ENTRY_FILE || raw[i + 32] != ENTRY_STREAM || i + total * 32 > raw.len() {
            i += 32;
            continue;
        }
        let set = &raw[i..i + total * 32];
        visit(
            i,
            set,
            u16::from_le_bytes([set[4], set[5]]),
            u32::from_le_bytes(set[52..56].try_into().unwrap()),
        );
        i += total * 32;
    }
}

impl ExFatFs {
    /// Everything written so far must reach the medium before a later write.
    pub(super) fn link_barrier(&mut self) -> Result<(), FsError> {
        self.flush_metadata()?;
        let disk = self.device_id as u8;
        if !crate::fs::blockcache::writeback_flush_checked(disk).1
            || !crate::fs::blockcache::order::barrier(disk)
        {
            return Err(FsError::IoError);
        }
        // Now the medium has the content of all new clusters of folders, and
        // the entries in them count once it knows the clusters.
        if self.has_growth() {
            return self.link_barrier();
        }
        self.fresh_names.clear();
        self.renames_settled();
        Ok(())
    }

    pub(super) fn child_dir(&self, parent: u32, name: &str) -> Result<Option<u32>, FsError> {
        match self.lookup_in_dir(parent, name) {
            Ok((inode, FileType::Directory, ..)) => Ok(Some(decode_inode(inode).0)),
            Ok(_) | Err(FsError::HardLink(_)) => Err(FsError::NotADirectory),
            Err(FsError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub(super) fn shard(&self, id: u32) -> Result<u32, FsError> {
        let store = self.child_dir(self.root_cluster, STORE)?.ok_or(FsError::NotFound)?;
        self.child_dir(store, &format!("{:02x}", id & 0xff))?.ok_or(FsError::NotFound)
    }

    pub(super) fn system_dir(&mut self, parent: u32, name: &str) -> Result<u32, FsError> {
        if let Some(dir) = self.child_dir(parent, name)? {
            return Ok(dir);
        }
        // Its cluster must never show old data after a crash.
        let dir = self.alloc_cluster()?;
        let size = self.cluster_size() as usize;
        let created = self.write_cluster(dir, &vec![0; size])
            .and_then(|_| self.link_barrier())
            .and_then(|_| self.create_entry_with_mode(
                parent, name, true, dir, size as u64, false, Some(0xF00), super::caller(),
            ));
        if let Err(e) = created {
            let _ = self.free_chain(dir, false, size as u64);
            return Err(e);
        }
        self.link_barrier()?;
        Ok(dir)
    }

    pub(super) fn link_directory(&mut self) -> Result<u32, FsError> {
        let store = self.system_dir(self.root_cluster, STORE)?;
        self.link_store = store;
        ANY.store(true, AtomicOrdering::Release);
        Ok(store)
    }

    /// Ask for a check after a crash. Durable before the first change.
    pub(super) fn begin_link_change(&mut self) -> Result<u32, FsError> {
        let store = self.link_directory()?;
        if !self.links_dirty {
            match self.create_file_with_mode(store, MARKER, Some(0xF00), super::caller()) {
                Ok(()) | Err(FsError::AlreadyExists) => {}
                Err(e) => return Err(e),
            }
            self.link_barrier()?;
            self.links_dirty = true;
        }
        Ok(store)
    }

    /// Everything is durable and consistent: the next mount need not check.
    pub(crate) fn settle_links(&mut self) -> Result<(), FsError> {
        if !self.links_dirty || !self.orphans.is_empty() {
            return Ok(());
        }
        self.link_barrier()?;
        if let Some(store) = self.child_dir(self.root_cluster, STORE)? {
            match self.delete_file(store, MARKER) {
                Ok(()) | Err(FsError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        self.links_dirty = false;
        self.flush_metadata()
    }

    /// Edit the entry set of a name in place, in one directory write.
    pub(super) fn edit_entry(
        &mut self, dir: u32, name: &str, edit: impl FnOnce(&mut [u8]) -> Result<(), FsError>,
    ) -> Result<(), FsError> {
        let mut cur = dir;
        loop {
            let mut part = self.read_dir_part(cur)?;
            if let Some(found) = self.find_entry_in_buf(&part.data, name) {
                let off = found.file_entry_offset;
                let set = &mut part.data[off..off + (1 + found.secondary_count as usize) * 32];
                edit(set)?;
                seal(set);
                let written = self.write_dir_part(&part);
                self.changed(&[dir], written)?;
                self.metadata_dirty = true;
                self.dir_cache_remove(dir, name);
                if let Some(found) = self.find_entry_in_buf(&part.data, name) {
                    self.dir_cache_insert(dir, name, found);
                }
                return Ok(());
            }
            cur = self.next_cluster(cur).ok_or(FsError::NotFound)?;
        }
    }

    /// Remove an entry, but keep its clusters.
    fn forget_entry(&mut self, dir: u32, name: &str) -> Result<(), FsError> {
        let mut place = self.place(dir, name)?;
        let written = self.clear(&mut place);
        self.changed(&[dir], written)?;
        self.dir_cache_remove(dir, name);
        Ok(())
    }

    fn change_count(&mut self, id: u32, change: i32) -> Result<u32, FsError> {
        let dir = self.shard(id)?;
        let mut count = 0;
        self.edit_entry(dir, &object_name(id), |set| {
            let old = u32::from_le_bytes(set[COUNT].try_into().unwrap());
            count = old.checked_add_signed(change).ok_or(FsError::NoSpace)?;
            set[COUNT].copy_from_slice(&count.to_le_bytes());
            Ok(())
        })?;
        self.link_counts.get_mut().insert(id, count);
        Ok(count)
    }

    /// Entry of the object, for listings.
    pub(super) fn object(&self, id: u32) -> Result<FoundEntry, FsError> {
        let dir = self.shard(id)?;
        let name = object_name(id);
        if let Some(found) = self.dir_cache_lookup(dir, &name) {
            return Ok(found);
        }
        let raw = self.read_dir_raw(dir)?;
        self.find_entry_in_buf(&raw, &name).ok_or(FsError::NotFound)
    }

    pub(crate) fn link_count(&self, id: u32) -> Result<u32, FsError> {
        if let Some(&count) = self.link_counts.borrow().get(&id) {
            return Ok(count);
        }
        let raw = self.read_dir_raw(self.shard(id)?)?;
        let found = self.find_entry_in_buf(&raw, &object_name(id)).ok_or(FsError::NotFound)?;
        let count = u32::from_le_bytes(raw[found.file_entry_offset..][COUNT].try_into().unwrap());
        let mut counts = self.link_counts.borrow_mut();
        if counts.len() >= 4096 {
            counts.clear();
        }
        counts.insert(id, count);
        Ok(count)
    }

    /// Move a file into the store. Its name refers to the object afterwards.
    /// Returns None if that was already the case.
    pub(crate) fn move_to_store(&mut self, dir: u32, name: &str) -> Result<Option<(u32, u32)>, FsError> {
        let raw = self.read_dir_raw(dir)?;
        let found = self.find_entry_in_buf(&raw, name).ok_or(FsError::NotFound)?;
        if found.link().is_some() {
            return Ok(None);
        }
        if found.attributes & ATTR_DIRECTORY != 0 {
            return Err(FsError::IsADirectory);
        }
        if found.attributes & ATTR_SYMLINK != 0 {
            return Err(FsError::NotSupported);
        }
        if found.unwritten || self.pinned_swap.contains(&found.first_cluster) {
            return Err(FsError::PermissionDenied);
        }
        self.validate_found_entry_cluster(&found, name)?;
        if self.settle_rename(found.first_cluster)? {
            return self.move_to_store(dir, name);
        }
        let store = self.begin_link_change()?;
        let (id, shard) = loop {
            #[cfg(not(feature = "kunit"))]
            let id = crate::random::next_u64() as u32;
            #[cfg(feature = "kunit")]
            let id = links_test::number();
            let shard = self.system_dir(store, &format!("{:02x}", id & 0xff))?;
            match self.lookup_in_dir(shard, &object_name(id)) {
                Err(FsError::NotFound) => break (id, shard),
                Ok(_) => {}
                Err(e) => return Err(e),
            }
        };
        let set = raw[found.file_entry_offset..][..(1 + found.secondary_count as usize) * 32].to_vec();
        let file = &set[..32];
        self.insert_object(shard, id, &found, &file[12..25], 1)?;
        // The change of the name covers the File and Stream entries. If they
        // are in different sectors, a crash can store one half. Recovery then
        // needs the object, and knows that only one name can be affected.
        // A name also cannot tell which part of the content is valid.
        if found.file_entry_offset % 512 == 480 || self.is_partly_valid(found.first_cluster) {
            if let Err(e) = self.link_barrier() {
                self.forget_entry(shard, &object_name(id))?;
                return Err(e);
            }
        }
        let stream = Stream::of(&found);
        let changed = self.edit_entry(dir, name, |set| {
            make_name(set, id, stream, found.mode);
            Ok(())
        });
        if let Err(e) = changed {
            // Two entries must not own one stream.
            self.dir_cache_remove(dir, name);
            self.forget_entry(shard, &object_name(id))?;
            return Err(e);
        }
        self.history_moved(id, &set);
        Ok(Some((id, shard)))
    }

    fn insert_object(
        &mut self, shard: u32, id: u32, file: &FoundEntry, times: &[u8], count: u32,
    ) -> Result<(), FsError> {
        let name = object_name(id);
        let mut set = Self::build_entry_set_from_utf16(
            &Self::encode_name_utf16(&name), file.attributes, file.first_cluster,
            file.data_length, file.contiguous, file.uid, file.gid, file.mode,
        );
        set[12..25].copy_from_slice(times);
        set[COUNT].copy_from_slice(&count.to_le_bytes());
        self.content_first(file.first_cluster, file.data_length, file.valid_length, &mut false)?;
        let valid_length = self.valid_for_entry(file.first_cluster, file.data_length);
        set[40..48].copy_from_slice(&valid_length.to_le_bytes());
        seal(&mut set);
        let entry = FoundEntry {
            spelling: spelling(name.encode_utf16()), file_entry_offset: 0, secondary_count: set[1], valid_length, ..*file
        };
        self.insert_entry_set(shard, &name, &set, entry)?;
        self.link_counts.get_mut().insert(id, count);
        Ok(())
    }

    /// Add a name for a file that `move_to_store` has prepared.
    pub(crate) fn add_name(
        &mut self, old_dir: u32, old_name: &str, dir: u32, name: &str,
    ) -> Result<(), FsError> {
        let utf16 = Self::validate_name_utf16_len(name)?;
        match self.lookup_in_dir(dir, name) {
            Err(FsError::NotFound) => {}
            Ok(_) | Err(FsError::HardLink(_)) => return Err(FsError::AlreadyExists),
            Err(e) => return Err(e),
        }
        let id = match self.lookup_in_dir(old_dir, old_name) {
            Err(FsError::HardLink(id)) => id,
            Ok(_) => return Err(FsError::Busy), // Replaced in the meantime.
            Err(e) => return Err(e),
        };
        self.begin_link_change()?;
        let object = self.object(id)?;
        self.change_count(id, 1)?;
        let mut set = Self::build_entry_set_from_utf16(&utf16, 0, 0, 0, false, 0, 0, 0);
        make_name(&mut set, id, Stream::of(&object), object.mode);
        let entry = FoundEntry {
            spelling: spelling(name.encode_utf16()),
            unwritten: false,
            valid_length: 0,
            first_cluster: 0,
            data_length: 0,
            attributes: ATTR_LINK | ATTR_ARCHIVE,
            contiguous: false,
            file_entry_offset: 0,
            secondary_count: set[1],
            uid: id as u16,
            gid: (id >> 16) as u16,
            mode: object.mode,
            times: timestamps::read(&set),
        };
        if let Err(e) = self.insert_entry_set(dir, name, &set, entry) {
            let _ = self.change_count(id, -1);
            return Err(e);
        }
        self.fresh_names.insert(id);
        Ok(())
    }

    /// Copy the private bytes of a name to its new entry set for a rename.
    pub(super) fn copy_link(old: &[u8], new: &mut [u8]) {
        new[25..32].copy_from_slice(&old[25..32]);
        new[34] = old[34];
        new[38..40].copy_from_slice(&old[38..40]);
        new[48..52].copy_from_slice(&old[48..52]);
    }

    /// Programs create a file under a temporary name, link the final one and
    /// remove the first. The removal must not be stored before the link.
    pub(super) fn begin_name_removal(&mut self, id: u32) -> Result<(), FsError> {
        self.begin_link_change()?;
        if self.fresh_names.contains(&id) {
            self.link_barrier()?;
        }
        Ok(())
    }

    /// A name was removed. Without names, the VFS releases the object later.
    pub(super) fn drop_link(&mut self, id: u32) -> Result<(), FsError> {
        match self.change_count(id, -1) {
            Ok(0) => self.orphans.push(id),
            Ok(_) | Err(FsError::NotFound) => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }

    pub(crate) fn orphans(&self) -> &[u32] {
        &self.orphans
    }

    /// Delete objects without names. The caller has checked that no open
    /// descriptor uses them.
    pub(crate) fn release_objects(&mut self, ids: &[u32]) -> Result<(), FsError> {
        if ids.is_empty() {
            return Ok(());
        }
        self.link_barrier()?;
        let mut streams = Vec::new();
        for &id in ids {
            match self.object(id) {
                Ok(file) => {
                    let version = self.begin_object_version(id);
                    if let Err(e) = self.forget_entry(self.shard(id)?, &object_name(id)) {
                        self.cancel_version(version);
                        return Err(e);
                    }
                    match version {
                        Some(version) => self.finish_version(version),
                        None => streams.push(file),
                    }
                }
                Err(FsError::NotFound) => {}
                Err(e) => return Err(e),
            }
            self.link_counts.get_mut().remove(&id);
            self.orphans.retain(|&other| other != id);
        }
        self.link_barrier()?;
        for file in streams {
            self.free_chain(file.first_cluster, file.contiguous, file.data_length)?;
        }
        Ok(())
    }

    /// Can this description still belong to a stream that lost its object?
    fn stream_intact(&self, stream: &Stream) -> bool {
        if stream.len == 0 {
            return stream.first == 0;
        }
        let clusters = stream.len.div_ceil(self.cluster_size() as u64);
        let mut cluster = stream.first;
        for i in 0..clusters {
            if !self.is_valid_cluster(cluster) || self.is_cluster_free_idx(cluster - 2) {
                return false;
            }
            if i + 1 < clusters {
                cluster = match stream.contiguous {
                    true => cluster + 1,
                    false => match self.next_cluster(cluster) {
                        Some(next) => next,
                        None => return false,
                    },
                };
            }
        }
        true
    }

    /// Remove an unusable entry set at an offset in its directory.
    fn clear_entry(&mut self, dir: u32, at: usize) -> Result<(), FsError> {
        let size = self.cluster_size() as usize;
        let cluster = *self.dir_cluster_chain(dir)?.get(at / size).ok_or(FsError::IoError)?;
        let mut buf = vec![0u8; size];
        self.read_cluster(cluster, &mut buf)?;
        let at = at % size;
        let end = (at + (1 + buf[at + 1] as usize) * 32).min(size);
        buf[at..end].iter_mut().step_by(32).for_each(|kind| *kind &= 0x7f);
        self.dir_cache_clear_dir(dir);
        self.write_entries(cluster, &buf)?;
        self.metadata_dirty = true;
        Ok(())
    }

    /// Turn the entry that owns a stream into a name of the object.
    fn name_owner(&mut self, dir: u32, id: u32, file: &FoundEntry) -> Result<(), FsError> {
        let mut name = None;
        each_entry(&self.read_dir_raw(dir)?, |_, set, attributes, first| {
            if first == file.first_cluster && attributes & (ATTR_LINK | ATTR_DIRECTORY) == 0 {
                name = Self::utf16_name_to_string(&Self::collect_name(set, 0, set[1], set[35] as usize));
            }
        });
        let name = name.ok_or(FsError::IoError)?;
        self.edit_entry(dir, &name, |set| {
            make_name(set, id, Stream::of(file), file.mode);
            Ok(())
        })
    }

    /// Called once per mount. Walks the volume only after an unclean end.
    pub(super) fn recover_links(&mut self) -> Result<(), FsError> {
        let Some(store) = self.child_dir(self.root_cluster, STORE)? else { return Ok(()) };
        self.link_store = store;
        ANY.store(true, AtomicOrdering::Release);
        match self.lookup_in_dir(store, MARKER) {
            Ok(_) => {}
            Err(FsError::NotFound) => return Ok(()),
            Err(e) => return Err(e),
        }
        struct Object { shard: u32, first: u32, count: u32, names: u32 }
        struct Lost { stream: Stream, mode: u16, times: [u8; 13], names: u32 }
        let mut objects: BTreeMap<u32, Object> = BTreeMap::new();
        let mut halves: Vec<(u32, usize)> = Vec::new();
        let mut shards = Vec::new();
        each_entry(&self.read_dir_raw(store)?, |_, _, attributes, first| {
            if attributes & ATTR_DIRECTORY != 0 { shards.push(first); }
        });
        for &shard in &shards {
            each_entry(&self.read_dir_raw(shard)?, |at, set, _, first| {
                if half_created(set) {
                    halves.push((shard, at));
                    return;
                }
                let name = Self::collect_name(set, 0, set[1], set[35] as usize);
                let id = Self::utf16_name_to_string(&name).and_then(|n| u32::from_str_radix(&n, 16).ok());
                if let Some(id) = id {
                    let count = u32::from_le_bytes(set[COUNT].try_into().unwrap());
                    objects.insert(id, Object { shard, first, count, names: 0 });
                }
            });
        }
        let mut lost: BTreeMap<u32, Lost> = BTreeMap::new();
        // Names of which only one of two sectors was stored.
        let mut torn: Vec<(u32, Vec<u8>)> = Vec::new();
        // Directory of the entry that owns a stream, by first cluster.
        let mut owners: BTreeMap<u32, u32> = BTreeMap::new();
        let mut seen = BTreeSet::from([store]);
        let mut dirs = vec![self.root_cluster];
        while let Some(dir) = dirs.pop() {
            if !seen.insert(dir) { continue; }
            each_entry(&self.read_dir_raw(dir)?, |at, set, attributes, first| {
                let half = !sealed(set);
                if attributes & ATTR_DIRECTORY != 0 {
                    if first >= 2 { dirs.push(first); }
                } else if half && attributes & (ATTR_LINK | ATTR_SYMLINK) == 0 && set[52..64] == [0; 12] {
                    torn.push((dir, set.to_vec()));
                } else if attributes & ATTR_LINK != 0 && half_created(set) {
                    halves.push((dir, at));
                } else if attributes & ATTR_LINK != 0 {
                    let id = u32::from_le_bytes(set[6..10].try_into().unwrap());
                    if half && objects.contains_key(&id) {
                        torn.push((dir, set.to_vec()));
                    }
                    if let Some(object) = objects.get_mut(&id) {
                        object.names += 1;
                    } else if half {
                        halves.push((dir, at));
                    } else {
                        lost.entry(id).or_insert_with(|| Lost {
                            stream: Stream::read(set),
                            mode: u16::from_le_bytes([set[10], set[11]]),
                            times: set[12..25].try_into().unwrap(),
                            names: 0,
                        }).names += 1;
                    }
                } else if first >= 2 {
                    owners.insert(first, dir);
                }
            });
        }
        for &(dir, at) in &halves {
            self.clear_entry(dir, at)?;
        }
        for (dir, set) in &torn {
            let linked = u16::from_le_bytes([set[4], set[5]]) & ATTR_LINK != 0;
            let id = if linked {
                Some(u32::from_le_bytes(set[6..10].try_into().unwrap()))
            } else {
                // The number is in the missing half, the stream is not.
                let first = u32::from_le_bytes(set[48..52].try_into().unwrap());
                objects.iter().find(|(_, o)| first >= 2 && o.first == first).map(|(&id, _)| id)
            };
            let Some(object) = id.and_then(|id| objects.get_mut(&id)) else { continue };
            let id = id.unwrap_or(0);
            let file = self.object(id)?;
            let name = Self::utf16_name_to_string(&Self::collect_name(set, 0, set[1], set[35] as usize));
            let Some(name) = name else { continue };
            // The slot can also hold halves of two different entries. The
            // newer one was not complete, so its file still has another name.
            if linked && file.first_cluster >= 2
                && Stream::read(set).first != file.first_cluster
                && set[52..56] != file.first_cluster.to_le_bytes()
            {
                self.forget_entry(*dir, &name)?;
                object.names -= 1;
                continue;
            }
            self.edit_entry(*dir, &name, |set| {
                make_name(set, id, Stream::of(&file), file.mode);
                Ok(())
            })?;
            if !linked {
                object.names += 1;
            }
            #[cfg(feature = "kunit")]
            links_test::TORN.fetch_add(1, AtomicOrdering::Relaxed);
        }
        let mut unused = Vec::new();
        let (mut counted, mut released, mut restored, mut failed) = (0, 0, 0, 0);
        for (&id, object) in &objects {
            let name = object_name(id);
            let owner = owners.get(&object.first).copied();
            let mut names = object.names;
            match owner {
                Some(_) if names == 0 => {
                    // The first name still owns the stream.
                    self.forget_entry(object.shard, &name)?;
                    released += 1;
                    continue;
                }
                Some(dir) => {
                    // Another name arrived, but the change of the first did not.
                    let file = self.object(id)?;
                    self.name_owner(dir, id, &file)?;
                    names += 1;
                }
                None => {}
            }
            if names == 0 {
                unused.push(id);
                released += 1;
            } else if names != object.count {
                self.edit_entry(object.shard, &name, |set| {
                    set[COUNT].copy_from_slice(&names.to_le_bytes());
                    Ok(())
                })?;
                counted += 1;
            }
        }
        for (&id, name) in &lost {
            let stream = name.stream;
            if !self.stream_intact(&stream)
                || (stream.first >= 2 && objects.values().any(|o| o.first == stream.first))
            {
                failed += name.names;
                continue;
            }
            let file = FoundEntry {
                spelling: 0,
                unwritten: false,
                valid_length: stream.len,
                first_cluster: stream.first,
                data_length: stream.len,
                attributes: ATTR_ARCHIVE,
                contiguous: stream.contiguous,
                file_entry_offset: 0,
                secondary_count: 0,
                uid: stream.uid,
                gid: stream.gid,
                mode: name.mode,
                times: FileTimes::default(),
            };
            let shard = self.system_dir(store, &format!("{:02x}", id & 0xff))?;
            let mut names = name.names;
            if let Some(&dir) = owners.get(&stream.first) {
                self.name_owner(dir, id, &file)?;
                names += 1;
            }
            self.insert_object(shard, id, &file, &name.times, names)?;
            restored += 1;
        }
        self.release_objects(&unused)?;
        self.link_counts.get_mut().clear();
        crate::serial_println!(
            "exFAT: unclean end, checked {} linked files: {} recounted, {} released, {} restored, {} names without content",
            objects.len() + lost.len(), counted, released, restored, failed
        );
        self.links_dirty = true;
        self.settle_links()
    }
}
