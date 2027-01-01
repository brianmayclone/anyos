//! How the content of a file becomes a version. See `docs/filesystem-versions.md`.
//!
//! 1. `begin_version` writes a record, before the entry of the file changes.
//! 2. `finish_version` notes the pass that takes this change.
//! 3. `settle_versions` adds the entry of the version when the medium has the
//!    change, and clears the record when it has the entry.
use super::{index::Version, pending::{self, Record}, *};
use crate::fs::blockcache::order as passes;

/// Steps for one flush, as other programs wait meanwhile
const BATCH: usize = 64;
/// Seconds that fewer versions wait for their entries
const PATIENCE: u64 = 5;

pub(super) struct Waiting {
    id: Id,
    version: Version,
    file: [u8; 32],
    slot: usize,
    /// The pass that takes the change of the file
    pass: u64,
    /// The pass that takes the entry of the version
    pub(super) entered: Option<u64>,
    /// No version: the chain is released when the medium has the change. The
    /// number belongs to another one.
    only_chain: bool,
}

/// A record is written, but the file still has the chain.
#[must_use]
pub(in crate::fs::exfat) struct Ticket(Waiting);

impl Ticket {
    pub(super) fn mark(&self) -> Mark {
        (self.0.id.0, self.0.id.1 as u16)
    }
}

/// What an entry set says about versions: the history, and the end of the
/// number of the version that the last change made. A record with a later
/// number belongs to a change that has not reached the medium. Its chain may
/// not be there completely either.
pub(in crate::fs::exfat) type Mark = (u32, u16);

/// (0, 0) without versions
pub(in crate::fs::exfat) fn mark_of(set: &[u8]) -> Mark {
    let attributes = u16::from_le_bytes([set[4], set[5]]);
    let history = u32::from_le_bytes(set[48..52].try_into().unwrap());
    if attributes & (ATTR_DIRECTORY | ATTR_SYMLINK | links::ATTR_LINK) != 0 || history & HISTORY == 0 {
        return (0, 0);
    }
    (history, u16::from_le_bytes([set[38], set[39]]))
}

pub(in crate::fs::exfat) fn set_mark(set: &mut [u8], (history, last): Mark) {
    set[38..40].copy_from_slice(&last.to_le_bytes());
    set[48..52].copy_from_slice(&history.to_le_bytes());
}

/// Everything on the volume that has an entry
struct Names {
    /// First clusters, and where the entry is for those that were asked for
    owned: BTreeMap<u32, Option<(u32, String)>>,
    /// The latest mark of each history, and how many files have it
    marks: BTreeMap<u32, (u16, u32)>,
}

pub(super) fn owner_of(set: &[u8]) -> u16 {
    u16::from_le_bytes([set[6], set[7]])
}

/// Other systems can leave the end of a file as it was on the disk, and store
/// how much was written. A version would show what was there before.
pub(super) fn is_complete(set: &[u8]) -> bool {
    set[40..48] == set[56..64]
}

impl ExFatFs {
    /// The file with this entry set is about to lose its chain. None if that
    /// makes no version: then the caller releases the chain as always.
    ///
    /// With `emptied` nothing has the new content yet. Then the last one stays
    /// also within one edit, as a spare that the next one replaces.
    pub(in crate::fs::exfat) fn begin_version(
        &mut self, set: &[u8], chain @ (first, contiguous, size): (u32, bool, u64), emptied: bool,
    ) -> Option<Ticket> {
        let attributes = u16::from_le_bytes([set[4], set[5]]);
        // Its entry can already say more than what was written (#2283).
        if first < 2 || attributes & !u16::from(DOS_MASK) != 0 || self.is_partly_valid(first)
            || self.pinned_swap.contains(&first) || self.is_unwritten(first) || !is_complete(set)
        {
            return None;
        }
        let (id, spare) = self.next_version(mark_of(set), owner_of(set), size, emptied)?;
        let ticket = self.record_version(id, set, chain, false)?;
        if let Some(spare) = spare {
            self.remove_version(spare);
        }
        Some(ticket)
    }

    /// Whether a change makes a version of a file with this mark, which one,
    /// and which one it replaces
    pub(super) fn next_version(&mut self, (known, last): Mark, user: u16, size: u64, emptied: bool) -> Option<(Id, Option<Id>)> {
        let Settings { merge_seconds, largest_file } = self.versions.settings;
        let must = self.versions.must.is_some();
        if !must && (!self.versions.keep || !self.versions.enabled || size > largest_file) || size == 0
            || !self.versions.stale.is_empty()
        {
            return None;
        }
        let now = timestamps::changed_now(false).mtime?.0;
        let (newest, before) = {
            let mut latest = self.versions.index.of(known).rev().map(|(number, version)| (number, version.saved)).filter(|_| known != 0);
            (latest.next(), latest.next())
        };
        let same_edit = |a: u32, b: u32| a.abs_diff(b) < merge_seconds;
        let young = newest.filter(|&(_, saved)| !must && same_edit(now, saved));
        if young.is_some() && !emptied {
            return None;
        }
        let index = &self.versions.index;
        let limits = &self.versions.limits;
        let spare = young.filter(|&(_, saved)| before.is_some_and(|(_, earlier)| same_edit(saved, earlier)));
        let mut instead = spare.map(|(number, _)| (known, number));
        if instead.is_none() && known != 0 && index.of(known).count() >= limits.file {
            instead = Some(index.oldest_of(known)?);
        }
        // Everybody makes room with their own versions.
        if instead.is_none() && (index.len() >= limits.volume || index.count_by(user) >= limits.user) {
            instead = Some(index.oldest_by(user)?);
        }
        let id = match newest {
            // A later number can belong to a file that somebody has open.
            Some((number, _)) => (known, number.checked_add(1 + u32::from(last.wrapping_sub(number as u16)) % (1 << 15))?),
            // All have expired. The numbers go on.
            None if known != 0 => (known, u32::from(last) + 1),
            None => (self.new_history()?, 1),
        };
        Some((id, instead))
    }

    pub(super) fn record_version(&mut self, id: Id, set: &[u8], chain @ (first, contiguous, size): (u32, bool, u64), only_chain: bool) -> Option<Ticket> {
        if !self.versions.stale.is_empty() {
            return None;
        }
        let now = timestamps::changed_now(false).mtime?.0;
        let clusters = self.chain_count(first, contiguous, size);
        let version = Version { clusters, ..pending::describe(set, chain, now) };
        let file = set[..32].try_into().ok()?;
        // Without a record the file is saved all the same.
        let slot = self.write_record(&Record { id, version, file, only_chain }).ok()??;
        Some(Ticket(Waiting { id, version, file, slot, pass: 0, entered: None, only_chain }))
    }

    /// A file keeps its number when its versions have expired, and nobody can
    /// know all files. So no number is used twice.
    fn new_history(&mut self) -> Option<u32> {
        loop {
            let history = self.next_history().ok()? | HISTORY;
            if self.versions.index.newest(history).is_none() {
                return Some(history);
            }
        }
    }

    /// The entry of the file has changed, nothing else names the chain now.
    pub(in crate::fs::exfat) fn finish_version(&mut self, Ticket(waiting): Ticket) {
        let pass = passes::next(self.device_id as u8);
        self.giving.freed(waiting.version.first);
        self.forget_valid(waiting.version.first);
        self.versions.index.add(waiting.id, waiting.version);
        self.versions.waiting.push_back(Waiting { pass, ..waiting });
        self.show_free();
        self.metadata_dirty = true;
    }

    /// The same for a chain that becomes no version. Its record tells whose it
    /// is until the medium has the change.
    pub(super) fn release_ticket(&mut self, Ticket(waiting): Ticket) {
        let pass = passes::next(self.device_id as u8);
        self.forget_valid(waiting.version.first);
        self.versions.waiting.push_back(Waiting { pass, ..waiting });
        // Until then its clusters count neither as free nor as a version.
        self.hurry_versions();
        self.metadata_dirty = true;
    }

    /// The change failed and the file keeps its chain.
    pub(in crate::fs::exfat) fn cancel_version(&mut self, ticket: Option<Ticket>) {
        if let Some(Ticket(waiting)) = ticket {
            if self.clear_record(waiting.slot).is_err() {
                self.versions.stale.push(waiting.slot);
                self.metadata_dirty = true;
            }
        }
    }

    /// A file takes the place of another one. `set` is its new entry set.
    /// An error if that had to make a version. Then nothing has changed.
    pub(in crate::fs::exfat) fn take_over_history(
        &mut self, before: &[u8], set: &mut [u8], old: &FoundEntry,
    ) -> Result<Option<Ticket>, FsError> {
        let field = |at: usize| u16::from_le_bytes([before[at], before[at + 1]]);
        if let Some(must) = self.versions.must {
            let now = Must { history: mark_of(before).0, owner: (field(6), field(8)), mode: field(10) };
            // A large file that somebody has open has no history in its name.
            if old.link().is_some() {
                return Err(FsError::Busy);
            }
            // User, group and mode
            if now != must || set[6..12] != before[6..12] {
                return Err(FsError::PermissionDenied);
            }
        }
        if let Some(object) = old.link() {
            self.take_over_object(object, set);
            return Ok(None);
        }
        let ticket = self.take_over_file(before, set, old);
        if self.versions.must.is_some() && ticket.is_none() && old.data_length != 0 {
            self.versions.replaced = None;
            return Err(FsError::NoSpace);
        }
        Ok(ticket)
    }

    fn take_over_file(&mut self, before: &[u8], set: &mut [u8], old: &FoundEntry) -> Option<Ticket> {
        let (theirs, own) = (mark_of(before), mark_of(set));
        let plain = ATTR_DIRECTORY | ATTR_SYMLINK | links::ATTR_LINK;
        // Somebody else must not get to read what the owner had in there.
        if set[6..8] != before[6..8] || u16::from_le_bytes([set[4], set[5]]) & plain != 0 {
            self.versions.replaced = (theirs.0 != 0).then_some(theirs.0);
            return None;
        }
        let ticket = self.begin_version(before, (old.first_cluster, old.contiguous, old.data_length), false);
        let mark = ticket.as_ref().map_or(theirs, Ticket::mark);
        self.inherit(set, mark, own);
        ticket
    }

    /// The file with this set goes on with the history `mark`.
    pub(super) fn inherit(&mut self, set: &mut [u8], mark: Mark, own: Mark) {
        if mark.0 != 0 {
            set_mark(set, mark);
            let checksum = Self::entry_set_checksum(set, set.len() / 32);
            set[2..4].copy_from_slice(&checksum.to_le_bytes());
            self.versions.replaced = (own.0 != 0 && own.0 != mark.0).then_some(own.0);
        }
    }

    /// Cut a file to nothing and release its chain.
    pub(in crate::fs::exfat) fn empty_file(
        &mut self, dir: u32, name: &str, chain @ (first, contiguous, size): (u32, bool, u64),
    ) -> Result<(), FsError> {
        let version = if self.versions.keep && self.versions.enabled && first >= 2 {
            let place = self.place(dir, name)?;
            self.begin_version(place.set(), chain, true)
        } else {
            None
        };
        self.versions.assign = version.as_ref().map(Ticket::mark);
        let changed = self.update_entry(dir, name, 0, 0);
        self.versions.assign = None;
        match (version, changed) {
            (version, Err(e)) => {
                self.cancel_version(version);
                Err(e)
            }
            (Some(version), Ok(())) => {
                self.finish_version(version);
                Ok(())
            }
            (None, Ok(())) if first >= 2 => self.free_chain(first, contiguous, size),
            (None, Ok(())) => Ok(()),
        }
    }

    /// The file is gone for good, and so are its versions.
    pub(crate) fn forget_history(&mut self, history: u32) {
        self.forget_moved(history);
        if history != 0 && self.versions.index.newest(history).is_some() {
            self.versions.doomed.push(history);
            self.metadata_dirty = true;
        }
    }

    pub(in crate::fs::exfat) fn versions_unsettled(&self) -> bool {
        !self.versions.waiting.is_empty() || !self.versions.doomed.is_empty()
    }

    fn short_of_records(&self) -> bool {
        self.versions.records.as_ref().is_some_and(|records| self.versions.waiting.len() >= records.slots() / 2)
    }

    /// Whether it is time to add entries and to clear records. Every save can
    /// be a pass of its own. One by one, they would cost as much as the saves,
    /// and the records are enough until then.
    fn settles_now(&mut self) -> bool {
        let now = crate::time::wall_clock_unix_ns() / 1_000_000_000;
        let due = self.versions.hurry || self.versions.waiting.len() >= BATCH
            || now.abs_diff(self.versions.settled) >= PATIENCE;
        if due { self.versions.settled = now; }
        due
    }

    /// Let nothing wait for company any more.
    pub(in crate::fs::exfat) fn hurry_versions(&mut self) {
        self.versions.hurry = self.versions_unsettled();
    }

    /// Before a change that can need a record. When many files change at once,
    /// those before it have to become entries first, or this one would get no
    /// version.
    pub(super) fn room_for_records(&mut self) {
        if !self.versions.enabled || self.versions.busy || !self.short_of_records() {
            return;
        }
        // The changes of the files, the entries of the versions, the records
        self.hurry_versions();
        for _ in 0..3 {
            if self.link_barrier().is_err() { break; }
        }
    }

    /// Part of every flush of the metadata. Waits for nothing.
    pub(in crate::fs::exfat) fn settle_versions(&mut self) {
        self.clear_stale();
        if !self.versions_unsettled() || core::mem::replace(&mut self.versions.busy, true) {
            return;
        }
        let disk = self.device_id as u8;
        let now = self.settles_now();
        let mut steps = if self.short_of_records() { usize::MAX } else { BATCH.max(self.versions.waiting.len() / 2) };
        for mut waiting in core::mem::take(&mut self.versions.waiting) {
            let ready = now && steps > 0 && passes::durable(disk, waiting.entered.unwrap_or(waiting.pass));
            steps -= usize::from(ready);
            match waiting.entered {
                _ if !ready => {}
                _ if waiting.only_chain => {
                    self.release_unnamed(&waiting);
                    continue;
                }
                Some(_) => match self.clear_record(waiting.slot) {
                    Ok(()) => continue,
                    Err(_) => steps = 0,
                },
                // Without an entry its chain would be released.
                None if self.versions.index.is_pinned(waiting.id) => {}
                None => match self.enter_version(waiting.id, &waiting.version, &waiting.file) {
                    Ok(()) => waiting.entered = Some(passes::next(disk)),
                    Err(FsError::IoError) => {
                        // The entry can be on the medium or not. The clusters
                        // stay in use, and the next mount looks.
                        self.versions.index.remove(waiting.id);
                        continue;
                    }
                    // The record keeps it until there is room for an entry, and
                    // whoever needs its clusters still gets them.
                    Err(FsError::NoSpace) => steps = 0,
                    Err(_) => {
                        self.versions.index.remove(waiting.id);
                        self.release_unnamed(&waiting);
                        continue;
                    }
                },
            }
            self.versions.waiting.push_back(waiting);
        }
        while let Some(&history) = self.versions.doomed.last().filter(|_| steps > 0) {
            let Some(number) = self.versions.index.removable(history) else {
                self.versions.doomed.pop();
                continue;
            };
            steps -= 1;
            self.remove_version((history, number));
        }
        self.show_free();
        self.metadata_dirty |= self.versions_unsettled();
        self.versions.hurry &= self.versions_unsettled();
        self.versions.busy = false;
    }

    /// Nothing on the medium names this chain but the record.
    fn release_unnamed(&mut self, waiting: &Waiting) {
        if self.clear_record(waiting.slot).is_ok() {
            let Version { first, contiguous, size, .. } = waiting.version;
            let _ = self.free_chain(first, contiguous, size);
        }
    }

    /// The clusters can be used again after `make_room`.
    pub(crate) fn remove_version(&mut self, id: Id) {
        // One that is open goes when it is closed.
        let Some(version) = self.versions.index.remove(id) else { return };
        let at = self.versions.waiting.iter().position(|waiting| waiting.id == id && !waiting.only_chain);
        let waiting = at.and_then(|at| self.versions.waiting.remove(at));
        let named = waiting.as_ref().is_none_or(|waiting| waiting.entered.is_some());
        match if named { self.leave_version(id) } else { Ok(()) } {
            Ok(()) => match &waiting {
                Some(waiting) => self.release_unnamed(waiting),
                None => { let _ = self.free_chain(version.first, version.contiguous, version.size); }
            },
            Err(FsError::NotFound) => {}
            // It can still have its entry and keeps its clusters.
            Err(_) => {
                self.versions.index.add(id, version);
                self.versions.index.fix(id);
                self.versions.waiting.extend(waiting);
            }
        }
        self.show_free();
    }

    /// After a loss of power: give each chain with a record to whom it belongs.
    pub(super) fn recover_records(&mut self) -> Result<(), FsError> {
        let live = self.versions.records.as_ref().map_or(Vec::new(), |records| records.live());
        if live.is_empty() {
            return Ok(());
        }
        let mut names = None;
        for slot in live {
            let record = self.versions.records.as_ref().and_then(|records| records.get(slot));
            let stored = |record: &Record| !record.only_chain && self.versions.index.get(record.id).is_some_and(|v| v.first == record.version.first);
            let Some(Record { id, version, file, only_chain }) = record.filter(|record| !stored(record)) else {
                self.clear_record(slot)?;
                continue;
            };
            if names.is_none() {
                names = Some(self.all_names()?);
            }
            let Some(Names { owned, marks }) = &mut names else { return Err(FsError::IoError) };
            // Chains of changes that never arrived stay in use. They can be
            // incomplete and lead into those of other files.
            let mark = marks.get_mut(&id.0);
            let arrived = mark.as_ref().is_some_and(|(last, _)| last.wrapping_sub(id.1 as u16) as i16 >= 0);
            if let (Some((_, files)), Some(Some((folder, name)))) = (mark.filter(|(_, files)| *files > 1), owned.get(&version.first)) {
                // See `delete_renamed`: the new file has the history already.
                self.edit_entry(*folder, name, |set| {
                    set_mark(set, (0, 0));
                    Ok(())
                })?;
                *files -= 1;
                self.link_barrier()?;
            }
            if !arrived || owned.contains_key(&version.first) || !self.is_intact(&version) || !only_chain && self.versions.index.get(id).is_some() {
                self.clear_record(slot)?;
                continue;
            }
            if !only_chain {
                self.versions.index.add(id, version);
            }
            self.versions.waiting.push_back(Waiting { id, version, file, slot, pass: 0, entered: None, only_chain });
        }
        self.show_free();
        self.metadata_dirty = true;
        Ok(())
    }

    fn all_names(&self) -> Result<Names, FsError> {
        let records = self.versions.records.as_ref();
        let asked: BTreeSet<u32> = records.map_or(BTreeSet::new(), |records| {
            records.live().into_iter().filter_map(|slot| records.get(slot)).map(|record| record.version.first).collect()
        });
        let mut owned = BTreeMap::from([(self.root_cluster, None)]);
        let mut marks: BTreeMap<u32, (u16, u32)> = BTreeMap::new();
        let mut folders = vec![self.root_cluster];
        while let Some(folder) = folders.pop() {
            links::each_entry(&self.read_dir_raw(folder)?, |_, set, attributes, first| {
                let (history, last) = mark_of(set);
                if history != 0 {
                    // A rename can have left two names.
                    let (newest, files) = marks.entry(history).or_insert((last, 0));
                    if last.wrapping_sub(*newest) as i16 > 0 { *newest = last; }
                    *files += 1;
                }
                if first >= 2 && !owned.contains_key(&first) {
                    let name = || Self::utf16_name_to_string(&Self::collect_name(set, 0, set[1], set[35] as usize));
                    let place = asked.contains(&first).then(name).flatten().map(|name| (folder, name));
                    owned.insert(first, place);
                    if attributes & ATTR_DIRECTORY != 0 { folders.push(first); }
                }
            });
        }
        Ok(Names { owned, marks })
    }

    fn is_intact(&self, version: &Version) -> bool {
        let used = |cluster: u32| self.is_valid_cluster(cluster) && !self.is_cluster_free_idx(cluster - 2);
        let mut at = version.first;
        for left in (0..version.clusters).rev() {
            if !used(at) { return false; }
            let next = if version.contiguous { Some(at + 1) } else { self.next_cluster(at) };
            match next {
                Some(next) => at = next,
                None => return left == 0,
            }
        }
        version.clusters != 0
    }
}
