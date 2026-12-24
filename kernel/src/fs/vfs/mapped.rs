//! Files whose private mappings load their pages on first access.
//!
//! All mappings of a file, in any process, share one description here, as
//! there is only room for a few thousand.
//! Entries without mappings are closed by `sweep`, never by the last mapping:
//! that one ends under a spinlock.
use super::*;
use crate::memory::virtual_mem::file_cow::Kept;
use core::sync::atomic::{AtomicU64, AtomicUsize};

/// Leave most of the table of open files to the programs.
const MOST: usize = MAX_OPEN_FILES / 4;

static FILES: Mutex<Vec<Arc<MappedFile>>> = Mutex::new(Vec::new());

pub(super) fn try_files() -> Option<impl Drop> {
    FILES.try_lock()
}
static LIVE: AtomicUsize = AtomicUsize::new(0);
/// Marks by `inode` of the files above. Writes to all others need no search.
static MARKS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];

fn mark(inode: u32) -> (&'static AtomicU64, u64) {
    let hash = inode.wrapping_mul(0x9e37_79b1) >> 20;
    (&MARKS[hash as usize / 64], 1 << (hash % 64))
}

pub(crate) struct MappedFile {
    slot: FileDescriptor,
    /// Size at the first mapping. Less than that later means truncation.
    size: u64,
    /// Where `file_cow` looks for the pages of this file.
    pub tag: u32,
    /// The pages that were read so far, None once the content has changed.
    pub kept: Mutex<Option<Kept>>,
}

impl MappedFile {
    pub fn pages(&self) -> u64 {
        self.size.div_ceil(4096)
    }

    /// Fill `buf` from `offset` on. Returns the bytes before the end of the
    /// file, or None after an error or if `page` was cut off.
    pub fn read(&self, offset: u64, page: u64, buf: &mut [u8]) -> Option<usize> {
        let mut n = 0;
        while n < buf.len() {
            match read_at(self.slot, offset + n as u64, &mut buf[n..]) {
                Ok(0) => break,
                Ok(got) => n += got,
                Err(_) => return None,
            }
        }
        (offset + n as u64 > page || page >= self.size).then_some(n)
    }
}

/// The entry for the file behind a description that the caller has pinned.
/// None if its pages have to be loaded at once: other file systems, files
/// that somebody may write, or too many files.
pub(crate) fn of(slot: FileDescriptor) -> Option<Arc<MappedFile>> {
    let mut files = FILES.lock();
    let mut vfs = vfs_lock();
    let state = vfs.as_mut()?;
    let file = state.open_files.get(slot as usize)?.as_ref()?;
    if !matches!(file.fs_id, 3 | 6) || file.path_retired || file.inode < 2
        || file.file_type != FileType::Regular || file.shm.is_some() || file.tmpfs.is_some()
    {
        return None;
    }
    let same = |other: &OpenFile| other.inode == file.inode && ofd::same_file(file, other);
    if state.open_files.iter().flatten().any(|other| other.flags.write && same(other)) {
        return None;
    }
    if let Some(known) = files.iter().find(|known| {
        state.open_files[known.slot as usize].as_ref().is_some_and(|other| same(other)) && known.kept.lock().is_some()
    }) {
        return (file.size >= known.size).then(|| known.clone());
    }
    if files.len() >= MOST || files.try_reserve(1).is_err() {
        return None;
    }
    let tag = file.path.bytes().fold(0x811c_9dc5u32, |hash, b| {
        (hash ^ b.to_ascii_lowercase() as u32).wrapping_mul(0x0100_0193)
    });
    let mut own = OpenFile {
        dos_attrs: file.dos_attrs,
        fd: 0,
        path: file.path.clone(),
        file_type: file.file_type,
        flags: FileFlags::READ_ONLY,
        position: 0,
        size: file.size,
        times: file.times,
        mode: file.mode,
        path_retired: false,
        link: None,
        mount_pin: None,
        tmpfs: None,
        fs_id: file.fs_id,
        inode: file.inode,
        parent_cluster: file.parent_cluster,
        refcount: 1,
        advisory_lock: None,
        lock_cookie: 0,
        ofd_locks: Vec::new(),
        listing: None,
        shm: None,
        seek_cache_offset: 0,
        seek_cache_cluster: 0,
        entry_dirty: false,
        append_buffer_offset: 0,
        append_buffer: Vec::new(),
        readahead: ReadAheadState::new(0),
    };
    let size = own.size;
    let slot = state.alloc_slot()?;
    let (word, bit) = mark(own.inode);
    word.fetch_or(bit, Ordering::AcqRel);
    own.fd = slot;
    state.open_files[slot as usize] = Some(own);
    let entry = Arc::new(MappedFile { slot, size, tag, kept: Mutex::new(Some(Kept::default())) });
    files.push(entry.clone());
    LIVE.store(files.len(), Ordering::Release);
    Some(entry)
}

/// Close the files that nobody maps any more.
pub(crate) fn sweep() {
    if LIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    let low = crate::memory::physical::free_frame_count() < crate::memory::physical::total_frames() / 8;
    let mut unused = Vec::new();
    {
        // `of` hands out entries only under this lock, so a sole owner stays one.
        let mut files = FILES.lock();
        files.retain(|file| {
            let used = Arc::strong_count(file) > 1;
            if !used {
                *file.kept.lock() = None;
                unused.push(file.slot);
            } else if low {
                file.kept.lock().iter_mut().for_each(Kept::trim);
            }
            used
        });
        LIVE.store(files.len(), Ordering::Release);
    }
    for slot in unused {
        let _ = close_deferred(slot);
    }
}

/// The content behind this description was written. Its new pages must not
/// mix with kept ones. Pages that are already mapped stay as they are.
pub(super) fn written(slot: FileDescriptor) {
    if LIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    let path = {
        let vfs = vfs_lock();
        let Some(file) = vfs.as_ref().and_then(|state| state.open_files.get(slot as usize)?.as_ref()) else { return };
        let (word, bit) = mark(file.inode);
        if word.load(Ordering::Acquire) & bit == 0 {
            return;
        }
        file.path.clone()
    };
    changed(&path);
}

pub(super) fn changed(path: &str) {
    if LIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    let files = FILES.lock();
    let vfs = vfs_lock();
    let Some(state) = vfs.as_ref() else { return };
    let mut dropped = Vec::new();
    for file in files.iter() {
        if state.open_files[file.slot as usize].as_ref()
            .is_some_and(|own| !own.path_retired && own.path.eq_ignore_ascii_case(path))
        {
            dropped.push(file.clone());
        }
    }
    drop(vfs);
    dropped.iter().for_each(|file| *file.kept.lock() = None);
    // The references go first, `files` is still held.
    drop(dropped);
    drop(files);
}

/// Whether the current thread holds the lock that a read needs. Waiting for
/// it would never end.
pub(crate) fn would_deadlock() -> bool {
    let tid = crate::task::scheduler::current_tid();
    VFS.is_owned_by_thread(tid) || FILES.is_owned_by_thread(tid)
}
