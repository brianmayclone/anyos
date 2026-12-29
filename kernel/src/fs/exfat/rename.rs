//! Renaming. The new name is stored before the old one disappears, and the
//! clusters of a replaced file are released last. A failure therefore keeps
//! both files, and an interruption keeps the renamed one.
use super::dir_part::DirPart;
use super::*;

/// An entry set where it lies in its directory.
pub(super) struct Place {
    pub(super) part: DirPart,
    pub(super) found: FoundEntry,
}

impl Place {
    pub(super) fn set(&self) -> &[u8] {
        &self.part.data[self.range()]
    }

    pub(super) fn range(&self) -> core::ops::Range<usize> {
        let at = self.found.file_entry_offset;
        at..at + (1 + self.found.secondary_count as usize) * 32
    }

    fn is(&self, other: &Place) -> bool {
        self.part.cluster() == other.part.cluster() && self.range() == other.range()
    }

    /// A disk stores a sector completely or not at all.
    fn in_one_sector(&self) -> bool {
        let range = self.range();
        range.start / 512 == (range.end - 1) / 512
    }

    fn shares_sector(&self, other: &Place) -> bool {
        self.part.cluster() == other.part.cluster() && self.in_one_sector() && other.in_one_sector()
            && self.range().start / 512 == other.range().start / 512
    }

    /// Put a set here that is not longer than the present one.
    fn put(&mut self, set: &[u8]) {
        let range = self.range();
        let old = &mut self.part.data[range];
        old[..set.len()].copy_from_slice(set);
        old[set.len()..].iter_mut().step_by(32).for_each(|kind| *kind &= 0x7f);
    }
}

impl ExFatFsDriver {
    /// The way to both names, all checks and the change happen under one lock
    /// of the volume. No link is followed. Without `replace` the new name must
    /// be free, also in another case.
    pub(crate) fn rename_entry_of(&self, old: &str, new: &str, replace: bool) -> Result<(), FsError> {
        use crate::fs::vfs::path::split_parent_name;
        let ((old_parent, old_name), (new_parent, new_name)) = (split_parent_name(old)?, split_parent_name(new)?);
        let mut fs = self.lock_inner();
        let from = fs.checked_parent(old_parent, old_name, false)?;
        let to = fs.checked_parent(new_parent, new_name, true)?;
        if crate::fs::path::below_any_case(new, old) {
            return Err(FsError::InvalidPath);
        }
        let keep = replace && fs.keeps_versions() && crate::fs::vfs::versions::wanted(new);
        let thread = crate::task::scheduler::current_tid();
        if replace {
            fs.rename_over(thread, keep, |fs| fs.rename_entry(from, old_name, to, new_name))?;
        } else {
            fs.rename_to_free(from, old_name, to, new_name)?;
        }
        if fs.keeps_versions() && crate::fs::vfs::versions::wanted(old) {
            fs.note_renamed((from, old_name), (to, new_name));
        }
        Ok(())
    }

    /// Rename an entry that `allowed` accepts by its owner and mode. The way to
    /// both names, the check and the rename happen under one lock. No link is
    /// followed, and a link or a name of a shared file is refused.
    pub(crate) fn rename_if(
        &self, old: &str, new: &str, replace: bool, allowed: impl Fn(u16, u16) -> bool,
    ) -> Result<(), FsError> {
        let (old_parent, old_name) = crate::fs::vfs::path::split_parent_name(old)?;
        let (new_parent, new_name) = crate::fs::vfs::path::split_parent_name(new)?;
        let mut fs = self.lock_inner();
        let from = fs.checked_parent(old_parent, old_name, false)?;
        let to = fs.checked_parent(new_parent, new_name, true)?;
        if crate::fs::path::below_any_case(new, old) {
            return Err(FsError::InvalidPath);
        }
        let (_, kind, _, link, uid, _, mode, ..) = fs.lookup_in_dir(from, old_name).map_err(|e| match e {
            FsError::HardLink(_) => FsError::PermissionDenied,
            e => e,
        })?;
        if link || !allowed(uid, mode) {
            return Err(FsError::PermissionDenied);
        }
        match fs.lookup_in_dir(to, new_name) {
            Err(FsError::NotFound) => {}
            Ok(_) | Err(FsError::HardLink(_)) if replace && kind == FileType::Regular => {}
            Ok(_) | Err(FsError::HardLink(_)) => return Err(FsError::AlreadyExists),
            Err(e) => return Err(e),
        }
        fs.rename_entry(from, old_name, to, new_name)
    }
}

impl ExFatFs {
    pub(super) fn place(&self, dir: u32, name: &str) -> Result<Place, FsError> {
        if let Some(seen) = self.seen_at(dir, name) {
            let part = self.read_dir_part(seen)?;
            if let Some(found) = self.find_entry_in_buf(&part.data, name) {
                return Ok(Place { part, found });
            }
        }
        let mut cur = dir;
        loop {
            let part = self.read_dir_part(cur)?;
            if let Some(found) = self.find_entry_in_buf(&part.data, name) {
                self.saw(dir, name, cur);
                return Ok(Place { part, found });
            }
            cur = self.next_cluster(cur).ok_or(FsError::NotFound)?;
        }
    }

    /// Change a directory. After an error the previous content is back.
    fn change(&mut self, place: &mut Place, edit: impl FnOnce(&mut Place)) -> Result<(), FsError> {
        let before = place.part.data.clone();
        edit(place);
        let result = self.write_dir_part(&place.part);
        if result.is_err() {
            place.part.data = before;
            let _ = self.write_dir_part(&place.part);
        }
        self.metadata_dirty = true;
        result
    }

    /// Rename to a name that is still free. A power failure during an earlier
    /// attempt can have left both names. They share the content, and giving the
    /// file a third name would let a removal of one destroy the others. Then
    /// only the old name goes away.
    pub(super) fn rename_to_free(&mut self, from: u32, old: &str, to: u32, new: &str) -> Result<(), FsError> {
        match self.lookup_in_dir(to, new) {
            Err(FsError::NotFound) => return self.rename_entry(from, old, to, new),
            Ok(_) => {}
            Err(FsError::HardLink(_)) => return Err(FsError::AlreadyExists),
            Err(e) => return Err(e),
        }
        let (source, target) = (self.place(from, old)?, self.place(to, new)?);
        let (a, b) = (source.found, target.found);
        let same = !source.is(&target) && a.link().is_none() && b.link().is_none()
            && a.first_cluster >= 2 && a.first_cluster == b.first_cluster
            && (a.attributes ^ b.attributes) & ATTR_DIRECTORY == 0;
        if !same {
            return Err(FsError::AlreadyExists);
        }
        let result = self.link_barrier().and_then(|()| {
            let mut source = self.place(from, old)?;
            self.clear(&mut source)
        });
        self.dir_cache_remove(from, old);
        self.changed(&[from, to], result)
    }

    /// Remove an entry set from its directory.
    pub(super) fn clear(&mut self, place: &mut Place) -> Result<(), FsError> {
        let mut rest = Vec::new();
        self.change(place, |place| rest = place.part.remove(place.range()))?;
        self.forget_later(rest);
        Ok(())
    }

    /// Rename (move) a file or directory. Replaces an existing target.
    pub fn rename_entry(
        &mut self, old_parent: u32, old_name: &str, new_parent: u32, new_name: &str,
    ) -> Result<(), FsError> {
        let before = self.notes_written();
        let mut first = 0;
        let mut sector = None;
        let result = self.rename_entry_now(old_parent, old_name, new_parent, new_name, &mut first, &mut sector);
        self.note_done(before, first);
        if result.is_ok() { self.after_rename(old_parent, old_name, sector); }
        self.changed(&[old_parent, new_parent], result)
    }

    fn rename_entry_now(
        &mut self, old_parent: u32, old_name: &str, new_parent: u32, new_name: &str, first: &mut u32,
        sector: &mut Option<(u32, usize)>,
    ) -> Result<(), FsError> {
        if old_parent == new_parent && old_name == new_name {
            return Ok(());
        }
        let mut source = self.place(old_parent, old_name)?;
        if source.found.attributes & ATTR_DIRECTORY != 0 && self.is_growing(source.found.first_cluster) {
            // Its size is about to change.
            self.link_barrier()?;
            source = self.place(old_parent, old_name)?;
        }
        if self.store_valid(old_parent, old_name, &source.found)? {
            source = self.place(old_parent, old_name)?;
        }
        *first = source.found.first_cluster;
        if self.settle_rename(*first)? {
            source = self.place(old_parent, old_name)?;
        }
        let found = source.found;
        if found.unwritten || self.pinned_swap.contains(&found.first_cluster) {
            return Err(FsError::PermissionDenied);
        }
        let utf16 = Self::validate_name_utf16_len(new_name)?;
        let target = match self.lookup_in_dir(new_parent, new_name) {
            Err(FsError::NotFound) => None,
            Ok(_) | Err(FsError::HardLink(_)) => {
                // The same entry if only the case of the name changes.
                Some(self.place(new_parent, new_name)?).filter(|target| !target.is(&source))
            }
            Err(e) => return Err(e),
        };
        if let Some(target) = &target {
            // Two names of one file: POSIX requires that nothing happens.
            if found.link().is_some() && found.link() == target.found.link() {
                return Ok(());
            }
            self.check_replace(&target.found)?;
        }
        if target.is_none() && self.versions.must.is_some() {
            return Err(FsError::NotFound);
        }
        let mut target = target;
        let same_name = target.is_none() && old_parent == new_parent
            && Self::names_equal_utf16(&Self::encode_name_utf16(old_name), &utf16);
        if found.link().is_some() {
            // An interruption can leave both names. The next mount counts them.
            self.begin_link_change()?;
            source = self.place(old_parent, old_name)?;
            // The barrier can publish a grown folder's size in the target buffer too.
            if target.is_some() {
                target = Some(self.place(new_parent, new_name)?);
            }
        }

        // Two steps, between which the file has both names
        let len = (2 + utf16.len().div_ceil(15)) * 32;
        let fits = old_parent == new_parent && len <= source.range().len();
        let at_once = match &target {
            Some(target) => source.shares_sector(target),
            None => fits && (same_name || source.in_one_sector()),
        };
        if at_once && source.in_one_sector() {
            *sector = Some((source.part.cluster(), source.range().start / 512));
        }
        let settled = self.order_rename(new_parent, new_name, *sector)?;
        let changed = !at_once && self.note_rename(&found, old_parent, old_name, new_parent, &utf16)?;
        if settled || changed {
            source = self.place(old_parent, old_name)?;
            if target.is_some() {
                target = Some(self.place(new_parent, new_name)?);
            }
        }

        let (set, entry) = self.renamed_set(&source, &utf16)?;
        if found.contiguous {
            // This can have changed the folder.
            source = self.place(old_parent, old_name)?;
        }
        if let Some(mut target) = target {
            if found.contiguous {
                target = self.place(new_parent, new_name)?;
            }
            return self.replace(source, old_parent, old_name, target, new_parent, new_name, &set, entry);
        }
        if !at_once {
            match self.insert_entry_set(new_parent, new_name, &set, entry) {
                Ok(()) => return self.leave_old_name(old_parent, old_name, new_parent, new_name),
                Err(FsError::NoSpace) if fits => {}
                Err(e) => return Err(e),
            }
        }
        self.change(&mut source, |place| place.put(&set))?;
        self.dir_cache_remove(old_parent, old_name);
        self.dir_cache_insert(
            new_parent, new_name, FoundEntry { file_entry_offset: found.file_entry_offset, ..entry },
        );
        Ok(())
    }

    fn check_replace(&self, target: &FoundEntry) -> Result<(), FsError> {
        if self.pinned_swap.contains(&target.first_cluster) {
            return Err(FsError::PermissionDenied);
        }
        if target.attributes & ATTR_DIRECTORY != 0 && target.first_cluster >= 2
            && Self::dir_raw_has_active_entries(&self.read_dir_raw(target.first_cluster)?)
        {
            return Err(FsError::DirectoryNotEmpty);
        }
        Ok(())
    }

    /// The entry set of the source with another name. Attributes, ownership,
    /// times and the valid length stay as they are.
    pub(super) fn renamed_set(&mut self, source: &Place, name: &[u16]) -> Result<(Vec<u8>, FoundEntry), FsError> {
        let found = source.found;
        // Do not trust that a file without FAT links is still contiguous: a
        // reader would follow a missing chain or read foreign clusters.
        let chained = found.contiguous && found.first_cluster >= 2 && found.data_length > 0;
        if chained {
            self.materialize_contiguous_chain(found.first_cluster, found.data_length)?;
            // A full cache can evict a sector directly. Persist the chain
            // before a directory entry can stop using the contiguous flag.
            self.link_barrier()?;
        }
        let set = Self::set_with_name(source, name, found.contiguous && !chained);
        let entry = FoundEntry {
            spelling: spelling(name.iter().copied()),
            contiguous: found.contiguous && !chained, file_entry_offset: 0, secondary_count: set[1], ..found
        };
        Ok((set, entry))
    }

    pub(super) fn set_with_name(source: &Place, name: &[u16], contiguous: bool) -> Vec<u8> {
        let found = source.found;
        let old = &source.part.data[source.range()];
        let mut set = Self::build_entry_set_from_utf16(
            name, found.attributes, found.first_cluster, found.data_length, contiguous,
            found.uid, found.gid, found.mode,
        );
        set[6..25].copy_from_slice(&old[6..25]);
        set[40..48].copy_from_slice(&old[40..48]);
        versions::set_mark(&mut set, versions::mark_of(old));
        if found.link().is_some() {
            Self::copy_link(old, &mut set);
        }
        let checksum = Self::entry_set_checksum(&set, set.len() / 32);
        set[2..4].copy_from_slice(&checksum.to_le_bytes());
        set
    }

    /// The new entry exists. Remove the old one, or the new one on failure.
    fn leave_old_name(
        &mut self, old_parent: u32, old_name: &str, new_parent: u32, new_name: &str,
    ) -> Result<(), FsError> {
        let result = self.link_barrier().and_then(|()| {
            // Inserting may have changed the same cluster.
            let mut source = self.place(old_parent, old_name)?;
            self.clear(&mut source)?;
            self.set_dir_insert_hint(old_parent, source.part.cluster());
            Ok(())
        });
        let (parent, name) = match result {
            Ok(()) => (old_parent, old_name),
            Err(_) => (new_parent, new_name),
        };
        if result.is_err() {
            let undone = self.place(new_parent, new_name).and_then(|mut added| self.clear(&mut added));
            if undone.is_err() { self.keep_note(); }
        }
        self.dir_cache_remove(parent, name);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn replace(
        &mut self, mut source: Place, old_parent: u32, old_name: &str,
        mut target: Place, new_parent: u32, new_name: &str, set: &[u8], entry: FoundEntry,
    ) -> Result<(), FsError> {
        let old = target.found;
        if let Some(id) = old.link() {
            self.begin_name_removal(id)?;
            target = self.place(new_parent, new_name)?;
            source = self.place(old_parent, old_name)?;
        }
        // Other systems can store a set with fewer or more entries.
        if set.len() > target.range().len() {
            return Err(FsError::NotSupported);
        }
        let before = target.part.data[target.range()].to_vec();
        let mut set = set.to_vec();
        let version = self.take_over_history(&before, &mut set, &old)?;
        let together = source.shares_sector(&target);
        if together {
            let range = source.range();
            let changed = self.change(&mut target, |place| {
                place.put(&set);
                place.part.data[range].iter_mut().step_by(32).for_each(|kind| *kind &= 0x7f);
            });
            if let Err(e) = changed {
                self.cancel_version(version);
                return Err(e);
            }
        } else {
            if let Err(e) = self.change(&mut target, |place| place.put(&set)) {
                self.cancel_version(version);
                return Err(e);
            }
            let cleared = self.link_barrier().and_then(|()| {
                let mut source = self.place(old_parent, old_name)?;
                self.clear(&mut source)
            });
            if let Err(e) = cleared {
                let undone = self.place(new_parent, new_name).and_then(|mut target| {
                    // The original set can have been longer than the new one.
                    let at = target.found.file_entry_offset;
                    self.change(&mut target, |place| {
                        place.part.data[at..at + before.len()].copy_from_slice(&before);
                    })
                });
                if undone.is_err() { self.keep_note(); }
                self.dir_cache_remove(new_parent, new_name);
                self.cancel_version(version);
                return Err(e);
            }
        }
        self.dir_cache_remove(old_parent, old_name);
        self.dir_cache_remove(new_parent, new_name);
        self.dir_cache_insert(
            new_parent, new_name, FoundEntry { file_entry_offset: old.file_entry_offset, ..entry },
        );
        let replaced = self.versions.replaced.take();
        self.forget_history(replaced.unwrap_or(0));
        // From here on the rename has happened. An error can only leave
        // clusters behind that nothing uses.
        // A single sector changes both names together. free_chain already
        // delays reuse until that sector is durable. For separate writes
        // finish removing the old name before returning to the caller.
        let files = (old.attributes | entry.attributes) & (ATTR_DIRECTORY | ATTR_SYMLINK) == 0
            && old.link().is_none() && entry.link().is_none();
        let ready = if together && files && self.ordered_entries() {
            Ok(())
        } else {
            self.link_barrier()
        };
        let released = ready.and_then(|()| match old.link() {
            Some(id) => self.drop_link(id),
            None => {
                if old.attributes & ATTR_DIRECTORY != 0 {
                    self.dir_parents.get_mut().remove(&old.first_cluster);
                    self.unsized_dirs.get_mut().remove(&old.first_cluster);
                    self.dir_cache_clear_dir(old.first_cluster);
                }
                if let Some(version) = version {
                    self.finish_version(version);
                    return Ok(());
                }
                self.free_chain(old.first_cluster, old.contiguous, old.data_length)
            }
        });
        if let Err(e) = released {
            crate::serial_println!("exFAT: clusters of the replaced '{}' stay in use: {:?}", new_name, e);
        }
        Ok(())
    }
}
