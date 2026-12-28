//! Files whose private mappings load their pages on first access.
//!
//! All mappings of a file, in any process, share one description here, as
//! there is only room for a few thousand.
//! Entries without mappings stay for a while for the next program. `age` and
//! `sweep` close them, never the last mapping: that one ends under a spinlock.
use super::*;
use crate::memory::virtual_mem::file_cow::Kept;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize};

mod layout;
mod library;
mod viewed;
pub(crate) use layout::Layout;
pub(super) use library::finish;
pub(crate) use library::library;
pub(crate) use viewed::{viewed, Shown, Viewed};

/// Leave most of the table of open files to the programs.
const MOST: usize = MAX_OPEN_FILES / 4;
/// Seconds until a file that nobody maps is closed.
const UNUSED: u32 = 300;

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
    /// The file appears as this image of a program.
    layout: Option<Layout>,
    /// Where `file_cow` looks for the pages of this file.
    pub tag: u32,
    /// The pages that were read so far, None once this is not the file any
    /// more that a new mapping would show.
    pub kept: Mutex<Option<Kept>>,
    /// Counts writes, under the lock of `kept`. Pages that were read before
    /// one of them are not kept.
    pub changes: AtomicU64,
    /// Held while a page that is not kept is read and mapped. A change passes
    /// it before it looks for mapped pages, so none with old content follows.
    /// Its owner may wait for the VFS, but not for `FILES`.
    pub steady: Mutex<()>,
    /// For how many calls of `age` nobody has mapped it.
    unused: AtomicU32,
    /// Windows sections of it, see `Viewed`.
    views: AtomicU32,
    /// Mappings that show later changes, see `Shown`.
    shown: AtomicU32,
    /// A library, see `library`: all pages are kept until its last program ends.
    whole: AtomicBool,
    /// The file has other content than the library that runs.
    outdated: AtomicBool,
}

impl MappedFile {
    /// Bytes that a mapping of all of it shows.
    pub fn size(&self) -> u64 {
        self.layout.as_ref().map_or(self.size, |layout| layout.size)
    }

    pub fn is_library(&self) -> bool {
        self.layout.as_ref().is_some_and(Layout::is_library)
    }

    /// Give up pages that no process has mapped.
    fn trim(&self, kept: &mut Kept, most: usize) -> usize {
        if self.whole.load(Ordering::Acquire) { 0 } else { kept.trim(most) }
    }

    pub fn pages(&self) -> u64 {
        self.size().div_ceil(4096)
    }

    /// Fill `buf` from `offset` on. Returns the bytes before the end of the
    /// file, or None after an error or if `page` was cut off.
    pub fn read(&self, offset: u64, page: u64, buf: &mut [u8]) -> Option<usize> {
        if self.outdated.load(Ordering::Acquire) {
            return None;
        }
        if let Some(layout) = &self.layout {
            return layout.read(self.slot, offset, page, buf);
        }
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
    arranged(slot, None)
}

fn arranged(slot: FileDescriptor, layout: Option<Layout>) -> Option<Arc<MappedFile>> {
    if LIVE.load(Ordering::Acquire) >= MOST {
        sweep();
    }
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
    if let Some(known) = files.iter().find(|known| known.layout == layout && {
        state.open_files[known.slot as usize].as_ref().is_some_and(|other| same(other)) && known.kept.lock().is_some()
    }) {
        known.unused.store(0, Ordering::Relaxed);
        return (file.size >= known.size).then(|| known.clone());
    }
    if files.len() >= MOST || files.try_reserve(1).is_err() {
        return None;
    }
    let first = match &layout {
        Some(layout) if layout.is_library() => library::FIRST,
        Some(_) => 0x1b87_3593,
        None => 0x811c_9dc5u32,
    };
    let tag = library::tag(first, &file.path);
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
        owner: file.owner,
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
        touched: false,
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
    let entry = Arc::new(MappedFile { slot, size, layout, tag, kept: Mutex::new(Some(Kept::default())), changes: AtomicU64::new(0), steady: Mutex::new(()), unused: AtomicU32::new(0), views: AtomicU32::new(0), shown: AtomicU32::new(0), whole: AtomicBool::new(false), outdated: AtomicBool::new(false) });
    files.push(entry.clone());
    library::COUNT.fetch_add(entry.is_library() as usize, Ordering::AcqRel);
    LIVE.store(files.len(), Ordering::Release);
    Some(entry)
}

/// Close all files that nobody maps any more.
pub(crate) fn sweep() {
    close_unused(|_, _| false);
}

/// Close this file if nobody maps it any more. Its name is about to go.
pub(super) fn forget(path: &str) {
    close_unused(|_, own| !own.path.eq_ignore_ascii_case(path) && !own.name().eq_ignore_ascii_case(path));
}

/// Close the files on this volume that nobody maps any more.
pub(super) fn forget_volume(mount: &str) {
    close_unused(|_, own| !on_volume(&own.path, mount));
}

/// Once a second: programs that start again find the pages of their libraries
/// for a while, as long as memory is plentiful. The longest unused go first.
pub(super) fn age() {
    if LIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    let (free, total) = (crate::memory::physical::free_frame_count(), crate::memory::physical::total_frames());
    let mut files = FILES.lock();
    if free < total / 8 {
        files.iter().for_each(|file| { file.kept.lock().as_mut().map(|kept| file.trim(kept, usize::MAX)); });
    }
    // Only the order of the unused ones changes anything.
    files.sort_by_key(|file| file.unused.load(Ordering::Relaxed));
    drop(files);
    // Programs come first, also when it is about places for open files.
    let places = vfs_lock().as_ref().map_or(0, |state| MAX_OPEN_FILES - state.open_files.len() + state.free_slots.len());
    let plenty = free > total / 4 && places > MAX_OPEN_FILES / 4;
    let (mut room, mut count) = (if plenty { total / 16 } else { 0 }, 0);
    close_unused(|file, own| {
        let pages = file.kept.lock().as_ref().map(Kept::pages);
        count += 1;
        match pages {
            Some(pages) if plenty && pages <= room && count <= MOST / 4 && !own.path_retired && !own.name_gone()
                && file.unused.fetch_add(1, Ordering::Relaxed) < UNUSED => { room -= pages; true }
            _ => false,
        }
    });
}

/// Memory is short: give back some pages that no process has mapped. Called by
/// the allocator, so this neither waits nor touches the kernel heap.
pub(crate) fn reclaim() -> bool {
    if LIVE.load(Ordering::Acquire) == 0 {
        return false;
    }
    let Some(files) = FILES.try_lock() else { return false };
    files.iter().any(|file| file.kept.try_lock().is_some_and(|mut kept| {
        kept.as_mut().is_some_and(|kept| file.trim(kept, 64) != 0)
    }))
}

/// Close the files that nobody maps, except those that `stays` picks.
fn close_unused(mut stays: impl FnMut(&MappedFile, &OpenFile) -> bool) {
    if LIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    let mut closed = Vec::new();
    {
        // `of` hands out entries only under this lock, so a sole owner stays one.
        let mut files = FILES.lock();
        let vfs = vfs_lock();
        let Some(state) = vfs.as_ref() else { return };
        let mut at = 0;
        while at < files.len() {
            let file = &files[at];
            let own = state.open_files[file.slot as usize].as_ref();
            if Arc::strong_count(file) > 1 || own.is_some_and(|own| stays(file, own)) {
                at += 1;
            } else {
                closed.push(files.remove(at));
            }
        }
        LIVE.store(files.len(), Ordering::Release);
    }
    for file in closed {
        library::COUNT.fetch_sub(file.is_library() as usize, Ordering::AcqRel);
        *file.kept.lock() = None;
        let _ = close_deferred(file.slot);
    }
}

/// Path and position of an open file, if somebody maps a file like it.
fn watched(slot: FileDescriptor) -> Option<(String, u64)> {
    if LIVE.load(Ordering::Acquire) == 0 {
        return None;
    }
    let vfs = vfs_lock();
    let file = vfs.as_ref()?.open_files.get(slot as usize)?.as_ref()?;
    let (word, bit) = mark(file.inode);
    (word.load(Ordering::Acquire) & bit != 0).then(|| (file.path.clone(), file.position))
}

/// Where the next write goes, None if that does not matter to anybody here.
pub(super) fn position(slot: FileDescriptor) -> Option<u64> {
    watched(slot).map(|(_, position)| position)
}

/// The content behind this description was written, from `start` on if that
/// is known. Its new pages must not mix with kept ones. Pages that LXE has
/// mapped stay as they are.
pub(super) fn written(slot: FileDescriptor, start: Option<u64>, len: usize) {
    if len == 0 {
        return;
    }
    if let Some((path, _)) = watched(slot) {
        changed(&path, start.map(|start| start..start.saturating_add(len as u64)));
    }
}

/// None for `range` means all of the file.
pub(super) fn changed(path: &str, range: Option<core::ops::Range<u64>>) {
    if LIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    let mut found = Vec::new();
    {
        let files = FILES.lock();
        let vfs = vfs_lock();
        let Some(state) = vfs.as_ref() else { return };
        found.extend(files.iter().filter(|file| {
            state.open_files[file.slot as usize].as_ref()
                .is_some_and(|own| !own.path_retired && own.path.eq_ignore_ascii_case(path))
        }).cloned());
    }
    // `FILES` is free again. Its entries stay while somebody refers to them.
    for file in found {
        if file.is_library() {
            // Programs that run with it go on with what `finish` has loaded.
            let mut kept = file.kept.lock();
            file.changes.fetch_add(1, Ordering::AcqRel);
            file.outdated.store(true, Ordering::Release);
            if !file.whole.load(Ordering::Acquire) { *kept = None; }
            drop(kept);
            crate::task::loader::forget_image(path);
            continue;
        }
        // The parts of an image are elsewhere than in the file. A file that
        // grows gets a new entry, this one knows the old size.
        let part = range.clone().filter(|range| file.layout.is_none() && range.end <= file.size);
        {
            let mut kept = file.kept.lock();
            file.changes.fetch_add(1, Ordering::AcqRel);
            match (&part, kept.as_mut()) {
                (Some(range), Some(kept)) => kept.forget(range.start / 4096..range.end.div_ceil(4096)),
                _ => *kept = None,
            }
        }
        // Views show what was written. LXE's private mappings may keep what
        // they have.
        if file.shown.load(Ordering::Acquire) != 0 {
            drop(file.steady.lock());
            crate::memory::vma::lazy_files::renew(&file, part.unwrap_or(0..u64::MAX));
        }
    }
}

/// Whether the current thread holds the lock that a read needs. Waiting for
/// it would never end.
pub(crate) fn would_deadlock() -> bool {
    let tid = crate::task::scheduler::current_tid();
    VFS.is_owned_by_thread(tid) || FILES.is_owned_by_thread(tid)
}
