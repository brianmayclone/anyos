//! First cluster and size of open exFAT files. Every description holds a copy
//! of them, and the directory entry is written later. A step that changes one
//! of them, or that relies on it while it waits for the disk, holds the gate
//! of the file. Otherwise a writer takes data of another one for a gap, or an
//! older size replaces a newer one.
//!
//! Overwriting whole sectors changes neither of them, so it gives the gate up
//! and only keeps a place beside it. It already knows its clusters, though.
//! Who replaces parts of clusters, releases them, or takes the file to another
//! gate has to wait until these places are empty.
//!
//! Order of the locks: name, slot, file, place, VFS. Never wait for a slot with
//! the gate of a file held, nor for the gate of a file with a place. Waiting for
//! the places needs the VFS and the volumes to be free, writers finish there.
use super::*;

pub(super) static GATES: [SlotGate; 128] = [const { SlotGate::new() }; 128];

/// Those who overwrite without the gate, by the gate they came through. Like
/// the gate itself, a place does not stay taken when its thread ends.
static OVERWRITERS: [[SlotGate; 8]; GATES.len()] =
    [const { [const { SlotGate::new() }; 8] }; GATES.len()];

impl DetachedWrite {
    /// Call with the gate held, then nobody else changes what is valid.
    pub(super) fn look_up_written(&mut self) {
        if let DetachedWriteBackend::ExFat(driver) = &self.backend {
            let end = self.position.saturating_add(self.reserved as u64);
            self.written = driver.lock_inner().is_written(self.old_inode, end);
        }
    }

    /// Whole sectors within the file keep its size and clusters, so that
    /// several of these writes can go on at once.
    pub(super) fn overwrites(&self) -> bool {
        matches!(self.backend, DetachedWriteBackend::ExFat(_))
            && self.written
            && self.position % 512 == 0
            && self.reserved % 512 == 0
            && self.reserved as u64 <= self.old_size.saturating_sub(self.position)
    }
}

pub(super) struct FileGate {
    _first: SlotWriter,
    _second: Option<SlotWriter>,
    places: [usize; 2],
}

impl FileGate {
    fn new(at: usize, first: SlotWriter) -> Self {
        Self { _first: first, _second: None, places: [at; 2] }
    }

    /// A place for somebody who overwrites sectors and gives the gate up. None
    /// if too many do so already, then keep the gate instead.
    pub(super) fn overwrite(&self) -> Option<SlotWriter> {
        OVERWRITERS[self.places[0]].iter().find_map(SlotGate::try_lock)
    }

    /// Wait for all who still overwrite. New ones need the gate first.
    pub(super) fn settle_overwriters(&self) {
        let [a, b] = self.places;
        for place in OVERWRITERS[a].iter().chain(OVERWRITERS[b].iter().filter(|_| a != b)) {
            drop(place.lock());
        }
    }
}

/// Only the last part of a path counts: it stays when a folder is renamed.
fn index(path: &str) -> usize {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ byte.to_ascii_lowercase() as u64).wrapping_mul(0x100_0000_01b3)
    });
    (hash >> 32) as usize % GATES.len()
}

/// For everybody who changes the clusters or the path of a file.
pub(super) fn gate(path: &str) -> FileGate {
    let gate = gate_beside_overwriters(path);
    gate.settle_overwriters();
    gate
}

/// For somebody who only needs the size and the first cluster.
pub(super) fn gate_beside_overwriters(path: &str) -> FileGate {
    let at = index(path);
    FileGate::new(at, GATES[at].lock())
}

/// For a rename, which moves descriptions from one gate to the other.
pub(super) fn gates(old: &str, new: &str) -> FileGate {
    let (a, b) = (index(old), index(new));
    let first = GATES[a.min(b)].lock();
    let gate = FileGate { _first: first, _second: (a != b).then(|| GATES[a.max(b)].lock()), places: [a, b] };
    gate.settle_overwriters();
    gate
}

/// The gate of an open file, None for other file systems. It does not wait for
/// those who overwrite.
pub(super) fn gate_of(slot: FileDescriptor) -> Result<Option<FileGate>, FsError> {
    let current = || {
        let vfs = vfs_lock();
        let file = vfs.as_ref().ok_or(FsError::IoError)?.open_files
            .get(slot as usize).and_then(Option::as_ref).ok_or(FsError::BadFd)?;
        Ok(matches!(file.fs_id, 3 | 6).then(|| index(&file.path)))
    };
    loop {
        let Some(at) = current()? else { return Ok(None) };
        let first = GATES[at].lock();
        // A rename may have finished while this waited.
        if current()? == Some(at) {
            return Ok(Some(FileGate::new(at, first)));
        }
    }
}

/// Whether this path still leads to an open file on exFAT, in any spelling.
pub(super) fn same_name(file: &OpenFile, path: &str) -> bool {
    matches!(file.fs_id, 3 | 6) && !file.path_retired && shm::has_name(file, path)
}

/// Where a file inside a renamed folder is now.
pub(super) fn below(file: &str, old: &str, new: &str) -> Option<String> {
    let (folder, rest) = (file.get(..old.len())?, file.get(old.len()..)?);
    (folder.eq_ignore_ascii_case(old) && rest.starts_with('/')).then(|| alloc::format!("{new}{rest}"))
}

/// Tell the other descriptions of a file what a writer has changed. A WAL
/// reader can open an empty journal before the writer allocates its first
/// cluster, and flushing metadata alone would leave that reader returning EOF
/// forever. One with data in its buffer needs the first cluster too, or it
/// allocates another one. No size becomes smaller here.
pub(super) fn publish(state: &mut VfsState, slot: usize, old_inode: u32) {
    state.pending_exfat.mark(slot);
    let (before, tail) = state.open_files.split_at_mut(slot);
    let Some((Some(writer), after)) = tail.split_first_mut() else { return; };
    for peer in before.iter_mut().chain(after).flatten() {
        if peer.fs_id != writer.fs_id || peer.path_retired != writer.path_retired
            || peer.inode != old_inode || !peer.path.eq_ignore_ascii_case(&writer.path)
        {
            continue;
        }
        peer.inode = writer.inode;
        peer.size = peer.size.max(writer.size);
        peer.seek_cache_cluster = 0;
        peer.seek_cache_offset = 0;
        peer.readahead.reset(peer.position);
    }
}

/// Every open description of a resized file follows it. One that kept the old
/// extent would read and write clusters that may belong to another file by
/// now. Data that somebody has buffered meanwhile counts as written before.
pub(super) fn resized(state: &mut VfsState, path: &str, inode: u32, size: u64, times: FileTimes) {
    for file in state.open_files.iter_mut().flatten().filter(|file| same_name(file, path)) {
        file.append_buffer.clear();
        file.append_buffer_offset = size;
        file.entry_dirty = false;
        file.touched = false;
        file.inode = inode;
        file.size = size;
        file.times = times;
        file.readahead.reset(file.position);
        file.seek_cache_offset = 0;
        file.seek_cache_cluster = 0;
    }
}

/// Whether an open file was deleted or replaced. Look at it with the gate held.
/// Its content can be in memory already, then it is on no file system any more.
pub(super) fn removed(state: &VfsState, slot: FileDescriptor) -> bool {
    state.open_files.get(slot as usize).and_then(Option::as_ref)
        .is_some_and(|file| file.shm.is_some() || file.path_retired && matches!(file.fs_id, 3 | 6))
}

/// Whether nothing of the content is left for an open file. Its clusters can
/// belong to another file by now.
pub(super) fn lost(file: &OpenFile) -> bool {
    file.path_retired && file.shm.is_none() && matches!(file.fs_id, 3 | 6)
}

fn appends(state: &VfsState, slot: FileDescriptor) -> bool {
    state.open_files.get(slot as usize).and_then(Option::as_ref)
        .is_some_and(|file| file.flags.append && matches!(file.fs_id, 3 | 6))
}

/// The gate for a description with O_APPEND. Two of them must not choose the
/// same end of the file.
pub(super) fn gate_to_append(slot: FileDescriptor) -> Result<Option<FileGate>, FsError> {
    let append = vfs_lock().as_ref().is_some_and(|state| appends(state, slot));
    if append { gate_of(slot) } else { Ok(None) }
}

/// Whether data for the end of the file can wait in the buffer. With another
/// writer it goes to the file at once: that one has to see the new end.
pub(super) fn may_buffer(state: &mut VfsState, slot: FileDescriptor) -> bool {
    let Some(Some(file)) = state.open_files.get(slot as usize) else { return false };
    if !file.append_buffer.is_empty() {
        return true;
    }
    let shared = state.open_files.iter().enumerate().any(|(at, other)| {
        at != slot as usize && other.as_ref().is_some_and(|other| {
            other.flags.write && other.fs_id == file.fs_id && other.path_retired == file.path_retired
                && other.path.eq_ignore_ascii_case(&file.path)
        })
    });
    !shared && to_end(state, slot).is_none()
}

/// Move a description with O_APPEND to the end of the file, for somebody who
/// holds the gate. Returns another one whose buffer has to be written before.
pub(super) fn to_end(state: &mut VfsState, slot: FileDescriptor) -> Option<FileDescriptor> {
    if !appends(state, slot) {
        return None;
    }
    if let Some(peer) = ofd::unwritten_peer(state, slot) {
        return Some(peer);
    }
    let file = state.open_files[slot as usize].as_mut()?;
    if file.position != file.size {
        file.position = file.size;
        file.readahead.reset(file.position);
    }
    None
}

/// First cluster and size on the disk, from the open descriptions. The size of
/// one with a buffer includes data that is not written yet.
fn current(state: &VfsState, path: &str) -> Option<(u32, u64)> {
    state.open_files.iter().flatten().filter(|file| same_name(file, path)).map(|file| {
        (file.inode, if file.append_buffer.is_empty() { file.size } else { file.append_buffer_offset })
    }).max_by_key(|&(inode, size)| (size, inode))
}

/// A new description takes over what others have written since its lookup.
pub(super) fn adopt(state: &VfsState, path: &str, inode: &mut u32, size: &mut u64) {
    if let Some((first, bytes)) = current(state, path) {
        if bytes >= *size {
            (*inode, *size) = (first, bytes);
        }
    }
}

/// Write the directory entry of an open file. A size that was read without the
/// gate could replace a newer one of somebody else. Without `times` the time
/// of data that was overwritten in place waits for a later call.
pub(super) fn commit(slot: usize, durable: bool, times: bool) -> Result<Option<(DetachedExFatCommit, u8)>, FsError> {
    let _gate = gate_of(slot as FileDescriptor)?;
    let commit = {
        let vfs = vfs_lock();
        snapshot_open_exfat_commit(vfs.as_ref().ok_or(FsError::IoError)?, slot, durable)?
    };
    let Some(mut commit) = commit else { return Ok(None) };
    commit.touched &= times;
    #[cfg(feature = "kunit")]
    extent_test::pause();
    let disk = finish_detached_exfat_commit(&commit)?;
    Ok(Some((commit, disk)))
}

/// Bring the directory entry up to date for somebody who holds the gate and
/// goes on with the entry.
pub(super) fn settle(path: &str) -> Result<(), FsError> {
    let commit = {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        let dirty = state.open_files.iter().position(|file| {
            file.as_ref().is_some_and(|file| file.entry_dirty && same_name(file, path))
        });
        let (Some(slot), Some((inode, size))) = (dirty, current(state, path)) else { return Ok(()) };
        snapshot_open_exfat_commit(state, slot, false)?
            .map(|commit| DetachedExFatCommit { inode, size, ..commit })
    };
    commit.map_or(Ok(()), |commit| finish_detached_exfat_commit(&commit).map(|_| ()))
}
