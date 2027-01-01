//! A rename across two sectors first stores the new name and then removes the
//! old one. If the power fails in between, both names refer to the same
//! clusters, and deleting one would free the contents of the other.
//!
//! Before the new name, a note therefore says what is about to happen. It lies
//! in sectors that exFAT leaves unused, between the boot area and the FAT or
//! behind the FAT, or in a file if neither gap fits. Mount finishes the rename.
//!
//! A pass of the writeback stores the note before any entry, so no additional
//! flush is needed. The two places take turns, and one is only used again when
//! the medium no longer has the old name of its rename.
use super::dir_part::DirPart;
use super::rename::Place;
use super::*;
use crate::fs::blockcache::order as passes;

const MAGIC: &[u8; 8] = b"anyOSren";
/// Two names of 255 characters fit. Every sector begins with `MAGIC`.
const SECTORS: usize = 3;
const PLACE: usize = SECTORS * 512;
/// Fields before the names.
const HEAD: usize = 34;
/// Sectors to look at in each gap.
const SEARCH: u32 = 64;

#[derive(Default)]
pub(super) struct Notes {
    at: Option<[u32; 6]>,
    need_file: bool,
    #[cfg(all(feature = "kunit", target_arch = "x86_64"))]
    legacy: bool,
    next: u32,
    // A rename confined to one sector also has to be durable before a
    // different sector starts using the old name or moving the same chain.
    in_place: bool,
    vacant: BTreeMap<(u32, u32), Option<(u32, usize)>>,
    /// The pass that takes the removal of the old name, and the first cluster
    /// of the file.
    busy: [Option<(u64, u32)>; 2],
}

struct Note {
    number: u32,
    first: u32,
    directory: bool,
    old_dir: u32,
    new_dir: u32,
    old: Vec<u16>,
    new: Vec<u16>,
}

fn sum(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3))
}

impl Note {
    fn store(&self, serial: u32) -> Vec<u8> {
        let mut data = vec![0u8; 8];
        for value in [serial, self.number, self.first, self.old_dir, self.new_dir] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        data.extend_from_slice(&(self.directory as u16).to_le_bytes());
        data.extend_from_slice(&(self.old.len() as u16).to_le_bytes());
        data.extend_from_slice(&(self.new.len() as u16).to_le_bytes());
        for unit in self.old.iter().chain(&self.new) {
            data.extend_from_slice(&unit.to_le_bytes());
        }
        let hash = sum(&data[8..]);
        data[..8].copy_from_slice(&hash.to_le_bytes());
        let mut sectors = Vec::new();
        for part in data.chunks(512 - MAGIC.len()) {
            sectors.extend_from_slice(MAGIC);
            sectors.extend_from_slice(part);
        }
        sectors.resize(sectors.len().next_multiple_of(512), 0);
        sectors
    }

    fn load(place: &[u8], serial: u32) -> Option<Self> {
        let mut data = Vec::new();
        for sector in place.chunks(512).take_while(|sector| sector.starts_with(MAGIC)) {
            data.extend_from_slice(&sector[MAGIC.len()..]);
        }
        if data.len() < HEAD { return None; }
        let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let half = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
        let (old, new) = (half(30) as usize, half(32) as usize);
        let end = HEAD + (old + new) * 2;
        if !(1..=255).contains(&old) || !(1..=255).contains(&new) || end > data.len()
            || data[..8] != sum(&data[8..end]).to_le_bytes() || word(8) != serial
        {
            return None;
        }
        let names: Vec<u16> = data[HEAD..end].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(Self {
            number: word(12), first: word(16), old_dir: word(20), new_dir: word(24),
            directory: half(28) != 0, old: names[..old].to_vec(), new: names[old..].to_vec(),
        })
    }
}

/// Empty, or already used for notes.
fn usable(place: &[u8]) -> bool {
    place.chunks(512).all(|sector| sector.starts_with(MAGIC) || sector.iter().all(|&byte| byte == 0))
}

fn attributes(set: &[u8]) -> u16 {
    u16::from_le_bytes([set[4], set[5]])
}

fn first_cluster(set: &[u8]) -> u32 {
    u32::from_le_bytes(set[52..56].try_into().unwrap())
}

fn is_named(set: &[u8], name: &[u16]) -> bool {
    ExFatFs::names_equal_utf16(&ExFatFs::collect_name(set, 0, set[1], set[35] as usize), name)
}

/// Whether this place has a part of `set`, and the rest was not stored.
fn is_part_of(place: &[u8], at: usize, set: &[u8]) -> bool {
    if place[0] != ENTRY_FILE || place == set {
        return false;
    }
    let len = (1 + place[1] as usize) * 32;
    if len < 96 || len > place.len() || links::sealed(&place[..len]) {
        return false;
    }
    let mut start = 0;
    while start < set.len() {
        let end = (start + 512 - (at + start) % 512).min(set.len());
        // Entries with only a part of the name also fit to other files.
        if place[start..end] == set[start..end] && (start < 64 || is_named(&place[..len], &ExFatFs::collect_name(set, 0, set[1], set[35] as usize))) {
            return true;
        }
        start = end;
    }
    false
}

fn may_write(disk: u8, at: u32) -> bool {
    #[cfg(target_arch = "x86_64")]
    if crate::drivers::storage::read_only(disk) {
        return false;
    }
    crate::fs::blockcache::write_range_allows(disk, at, 1)
}

impl ExFatFs {
    /// Called once per mount. `tables` is the end of the last FAT.
    pub(super) fn open_notes(&mut self, tables: u32) -> Result<(), FsError> {
        #[cfg(all(feature = "kunit", target_arch = "x86_64"))]
        if self.device_id == super::links_test::DISK as u32 && super::rename_note_test::WITHOUT.load(AtomicOrdering::Relaxed) {
            self.notes.legacy = true;
            return Ok(());
        }
        let mut notes: Vec<Note> = Vec::new();
        for (from, to) in [(24, self.fat_offset), (tables, self.cluster_heap_offset)] {
            let count = to.saturating_sub(from).min(SEARCH) as usize / (2 * SECTORS) * (2 * SECTORS);
            if count == 0 || self.notes.at.is_some() { continue; }
            let mut data = vec![0u8; count * 512];
            let start = self.partition_start_lba + from;
            if !disk_read_sectors(self.device_id, start, count as u32, &mut data) {
                return Err(FsError::IoError);
            }
            let Some(pair) = data.chunks(2 * PLACE).position(usable) else { continue };
            self.notes.at = Some(core::array::from_fn(|i| start + (pair * 2 * SECTORS + i) as u32));
            let places = data[pair * 2 * PLACE..][..2 * PLACE].chunks(PLACE);
            notes = places.filter_map(|place| Note::load(place, self.volume_serial)).collect();
        }
        if self.notes.at.is_none() {
            let at = match self.note_file() {
                Ok(at) => at,
                Err(FsError::NotFound) => {
                    self.notes.need_file = true;
                    return Ok(());
                }
                // A foreign entry at the reserved path is not a note.
                // Leave it readable and never reuse it for a rename.
                Err(FsError::NotADirectory | FsError::NotSupported) => return Ok(()),
                Err(e) => return Err(e),
            };
            let mut data = vec![0; 2 * PLACE];
            for (sector, buf) in at.iter().zip(data.chunks_mut(512)) {
                self.read_sectors(*sector, 1, buf)?;
            }
            if !usable(&data) { return Err(FsError::IoError); }
            notes = data.chunks(PLACE).filter_map(|place| Note::load(place, self.volume_serial)).collect();
            self.notes.at = Some(at);
        }
        if self.notes.at.iter().flatten().any(|&at| !may_write(self.device_id as u8, at)) {
            self.notes.at = None;
            return Ok(());
        }
        // In this order, because a file can have been renamed twice.
        notes.sort_by(|a, b| (a.number.wrapping_sub(b.number) as i32).cmp(&0));
        self.notes.next = notes.last().map_or(0, |note| note.number.wrapping_add(1));
        for note in &notes {
            if self.complete_rename(note)? {
                crate::serial_println!("exFAT: an interrupted rename was completed");
            }
        }
        Ok(())
    }

    /// Say what the next change of a folder is going to do. Returns whether
    /// this wrote folders, so that the caller has to read them again.
    pub(super) fn note_rename(
        &mut self, found: &FoundEntry, old_dir: u32, old: &str, new_dir: u32, new: &[u16],
    ) -> Result<bool, FsError> {
        if found.first_cluster < 2 || found.link().is_some() {
            return Ok(false);
        }
        let disk = self.device_id as u8;
        let created = self.notes.need_file;
        if created {
            let at = self.create_note_file()?;
            self.notes.at = Some(at);
            self.notes.need_file = false;
        }
        #[cfg(all(feature = "kunit", target_arch = "x86_64"))]
        if self.notes.legacy { return Ok(false); }
        let at = self.notes.at.ok_or(FsError::NotSupported)?;
        let slot = self.notes.next as usize % 2;
        let wait = self.notes.busy[slot].is_some_and(|(pass, _)| !passes::durable(disk, pass));
        if wait {
            self.link_barrier()?;
        }
        let number = self.notes.next;
        self.notes.next = number.wrapping_add(1);
        let data = Note {
            number, first: found.first_cluster,
            directory: found.attributes & ATTR_DIRECTORY != 0,
            old_dir, new_dir, old: Self::encode_name_utf16(old), new: new.to_vec(),
        }.store(self.volume_serial);
        for (i, sector) in data.chunks_exact(512).enumerate() {
            self.write_sectors(at[slot * SECTORS + i], 1, sector)?;
        }
        if !self.ordered_entries() && !passes::barrier(disk) {
            return Err(FsError::IoError);
        }
        Ok(wait || created)
    }

    /// Reusing a name in the same sector is atomic. Else the old entry
    /// might survive alongside the new one. Hash collisions only force a
    /// barrier. Also settle in-place changes before recording a new source.
    pub(super) fn order_rename(
        &mut self, to: u32, name: &str, sector: Option<(u32, usize)>,
    ) -> Result<bool, FsError> {
        let settle = self.notes.vacant.len() >= 512 || (sector.is_none() && self.notes.in_place)
            || self.notes.vacant.get(&(to, DirLookupCache::name_hash(name)))
                .is_some_and(|&old| old.is_none() || old != sector);
        if settle { self.link_barrier()?; }
        Ok(settle)
    }

    pub(super) fn after_rename(&mut self, from: u32, name: &str, sector: Option<(u32, usize)>) {
        self.notes.in_place |= sector.is_some();
        let entry = self.notes.vacant.entry((from, DirLookupCache::name_hash(name))).or_insert(sector);
        if *entry != sector { *entry = None; }
    }

    pub(super) fn notes_written(&self) -> u32 {
        self.notes.next
    }

    /// The old name is gone, or the new one after an error.
    pub(super) fn note_done(&mut self, before: u32, first: u32) {
        if self.notes.next != before {
            self.notes.busy[before as usize % 2] = Some((passes::next(self.device_id as u8), first));
        }
    }

    /// Call before this file gets another name. The medium can still have the
    /// name before the last one, and its note only knows the last one. Returns
    /// whether this wrote folders.
    pub(super) fn settle_rename(&mut self, first: u32) -> Result<bool, FsError> {
        let disk = self.device_id as u8;
        let open = self.notes.busy.iter().flatten()
            .any(|&(pass, of)| of == first && !(self.ordered_entries() && passes::durable(disk, pass)));
        if open { self.link_barrier()?; }
        Ok(open)
    }

    /// The medium has everything written so far.
    pub(super) fn renames_settled(&mut self) {
        self.notes.busy = [None; 2];
        self.notes.in_place = false;
        self.notes.vacant.clear();
    }

    /// Preserve the last note after a failed rollback. Refuse further moves
    /// that would need a note until the next mount.
    pub(super) fn keep_note(&mut self) {
        self.notes.at = None;
    }

    /// Find an entry set in a folder.
    fn find_set(&self, dir: u32, mut wanted: impl FnMut(u32, usize, &[u8]) -> bool) -> Result<Option<Place>, FsError> {
        let mut cur = dir;
        for _ in 0..self.cluster_count {
            let part = self.read_dir_part(cur)?;
            let mut at = None;
            links::each_entry(&part.data, |start, set, _, _| {
                if at.is_none() && set.len() >= 96 && wanted(cur, start, set) {
                    let name = Self::collect_name(set, 0, set[1], set[35] as usize);
                    at = self.find_entry_in_buf_utf16(set, &name)
                        .map(|found| FoundEntry { file_entry_offset: start, ..found });
                }
            });
            if let Some(found) = at {
                return Ok(Some(Place { part, found }));
            }
            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => break,
            }
        }
        Ok(None)
    }

    /// Find a place where only a part of `set` was stored.
    fn find_part_of(&self, dir: u32, set: &[u8]) -> Result<Option<(DirPart, usize)>, FsError> {
        let mut cur = dir;
        for _ in 0..self.cluster_count {
            let part = self.read_dir_part(cur)?;
            let last = part.data.len().saturating_sub(set.len());
            if let Some(at) = (0..=last).step_by(32).find(|&at| part.data.len() >= set.len() && is_part_of(&part.data[at..at + set.len()], at, set)) {
                return Ok(Some((part, at)));
            }
            match self.next_cluster(cur) {
                Some(next) => cur = next,
                None => break,
            }
        }
        Ok(None)
    }

    /// Whether these clusters are folders of the volume. A cluster can belong
    /// to a file by now that looks like a folder.
    fn are_folders(&self, wanted: [u32; 2]) -> Result<bool, FsError> {
        let mut seen = BTreeSet::new();
        let mut waiting = vec![self.root_cluster];
        while let Some(dir) = waiting.pop() {
            if !self.is_valid_cluster(dir) || !seen.insert(dir) { continue; }
            if wanted.iter().all(|dir| seen.contains(dir)) { return Ok(true); }
            links::each_entry(&self.read_dir_raw(dir)?, |_, _, attributes, first| {
                if attributes & ATTR_DIRECTORY != 0 && first >= 2 { waiting.push(first); }
            });
        }
        Ok(false)
    }

    /// Remove the old name if the new one has the same clusters. An
    /// interruption at any point leaves a state that this function knows.
    fn complete_rename(&mut self, note: &Note) -> Result<bool, FsError> {
        let used = |cluster: u32| self.is_valid_cluster(cluster) && !self.is_cluster_free_idx(cluster - 2);
        if ![note.first, note.old_dir, note.new_dir].into_iter().all(used) {
            return Ok(false);
        }
        let same = |set: &[u8], name: &[u16]| {
            links::sealed(set) && first_cluster(set) == note.first && is_named(set, name)
                && attributes(set) & links::ATTR_LINK == 0
                && (attributes(set) & ATTR_DIRECTORY != 0) == note.directory
        };
        let Some(old) = self.find_set(note.old_dir, |_, _, set| same(set, &note.old))? else { return Ok(false) };
        let place = (old.part.cluster(), old.found.file_entry_offset);
        let new = self.find_set(note.new_dir, |cluster, at, set| (cluster, at) != place && same(set, &note.new))?;
        if new.is_none() {
            let set = Self::set_with_name(&old, &note.new, old.found.contiguous && old.found.data_length == 0);
            let Some((mut part, at)) = self.find_part_of(note.new_dir, &set)? else { return Ok(false) };
            if !self.are_folders([note.old_dir, note.new_dir])? { return Ok(false); }
            if old.found.contiguous && old.found.data_length > 0 {
                self.materialize_contiguous_chain(note.first, old.found.data_length)?;
                self.link_barrier()?;
            }
            part.data[at..at + set.len()].copy_from_slice(&set);
            self.write_dir_part(&part)?;
            self.metadata_dirty = true;
            self.link_barrier()?;
        } else if !self.are_folders([note.old_dir, note.new_dir])? {
            return Ok(false);
        }
        // The other name can be in the same cluster.
        let Some(mut old) = self.find_set(note.old_dir, |cluster, at, set| (cluster, at) == place && same(set, &note.old))?
            else { return Err(FsError::IoError) };
        let done = self.clear(&mut old).and_then(|()| self.link_barrier());
        self.dir_cache_clear_dir(note.old_dir);
        self.dir_cache_clear_dir(note.new_dir);
        done.map(|()| true)
    }
}
