//! The pages of files that are mapped shared. Every shared mapping of a file
//! on an exFAT volume uses the same frames, whichever process or open made
//! it. Writes to the file reach these frames as well, and reads see stores
//! that no write-back has carried to the disk yet.
use super::*;
use crate::memory::{address::{PhysAddr, VirtAddr}, physmap, virtual_mem};
use alloc::{collections::BTreeMap, sync::Weak};
use core::sync::atomic::{AtomicU64, AtomicUsize};

const PAGE: u64 = 4096;
static LIVE: AtomicUsize = AtomicUsize::new(0);
/// How many of them have `stores` set. Only then do reads have to look.
static STORING: AtomicUsize = AtomicUsize::new(0);
static FILES: Mutex<Vec<Weak<FilePages>>> = Mutex::new(Vec::new());

pub(super) fn try_files() -> Option<impl Drop> {
    FILES.try_lock()
}

pub(crate) struct FilePages {
    /// None once the file is gone. A new file of that name is another one.
    path: Mutex<Option<String>>,
    /// Someone may store into the frames, so reads have to look at them.
    stores: AtomicBool,
    /// Counts writes, to notice one between reading the disk and joining.
    changes: AtomicU64,
    /// By page of the file. Each frame has one reference from here.
    frames: Mutex<BTreeMap<u64, PhysAddr>>,
}

impl Drop for FilePages {
    fn drop(&mut self) {
        for frame in core::mem::take(&mut *self.frames.lock()).into_values() {
            virtual_mem::release_shared_frame(frame);
        }
        if *self.stores.get_mut() {
            STORING.fetch_sub(1, Ordering::Release);
        }
        LIVE.fetch_sub(1, Ordering::Release);
    }
}

impl FilePages {
    pub fn path(&self) -> Option<String> {
        self.path.lock().clone()
    }

    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    pub fn note_stores(&self) {
        if !self.stores.swap(true, Ordering::AcqRel) {
            STORING.fetch_add(1, Ordering::Release);
        }
    }

    /// Exchange the pages of a new mapping for those of the file, and
    /// contribute the ones that the file does not have yet. False if a write
    /// since `changes` makes what was read for those doubtful. Nothing has
    /// happened then.
    pub fn join(&self, addr: u64, len: u64, offset: u64, changes: u64) -> bool {
        let mut frames = self.frames.lock();
        let first = offset / PAGE;
        let count = len.div_ceil(PAGE);
        if self.changes() != changes && (first..first + count).any(|n| !frames.contains_key(&n)) {
            return false;
        }
        let mut replaced = Vec::new();
        for n in 0..count {
            let virt = VirtAddr::new(addr + n * PAGE);
            match frames.get(&(first + n)) {
                Some(&frame) => replaced.extend(virtual_mem::exchange_shared_page(virt, frame)),
                None => if let Some(frame) = virtual_mem::retain_shared_page(virt) {
                    frames.insert(first + n, frame);
                },
            }
        }
        drop(frames);
        if !replaced.is_empty() {
            // MAP_FIXED can replace a range that other threads look at.
            if virtual_mem::pcid_enabled() {
                crate::arch::x86::smp::tlb_shootdown_pcid(virtual_mem::current_pcid());
            } else {
                crate::arch::x86::smp::tlb_shootdown_full();
            }
            replaced.into_iter().for_each(virtual_mem::release_shared_frame);
        }
        true
    }

    /// Call `f` with each part of a range that has a frame: the position in
    /// the range, the address of the part and its length.
    fn parts(&self, offset: u64, len: usize, mut f: impl FnMut(usize, *mut u8, usize)) {
        let frames = self.frames.lock();
        let end = offset.saturating_add(len as u64);
        for (&n, &frame) in frames.range(offset / PAGE..end.div_ceil(PAGE)) {
            let from = offset.max(n * PAGE);
            let to = end.min((n + 1) * PAGE);
            if from < to {
                if let Some(ptr) = physmap::phys_to_virt(frame) {
                    // SAFETY: from lies in this frame.
                    let ptr = unsafe { ptr.add((from % PAGE) as usize) };
                    f((from - offset) as usize, ptr, (to - from) as usize);
                }
            }
        }
    }
}

fn find(path: &str) -> Option<Arc<FilePages>> {
    FILES.lock().iter().filter_map(Weak::upgrade)
        .find(|f| f.path.lock().as_deref().is_some_and(|p| p.eq_ignore_ascii_case(path)))
}

/// Path and position of an open file that can have shared pages.
fn source(slot: FileDescriptor) -> Option<(String, u64)> {
    let vfs = vfs_lock();
    let file = vfs.as_ref()?.open_files.get(slot as usize)?.as_ref()?;
    (matches!(file.fs_id, 3 | 6) && !file.path_retired && file.file_type == FileType::Regular)
        .then(|| (file.path.clone(), file.position))
}

/// The pages of an open file, for a new mapping. None if the file cannot
/// share them.
pub(crate) fn of(slot: FileDescriptor) -> Option<Arc<FilePages>> {
    let (path, _) = source(slot)?;
    let mut files = FILES.lock();
    files.retain(|f| f.strong_count() != 0);
    let known = files.iter().filter_map(Weak::upgrade)
        .find(|f| f.path.lock().as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&path)));
    if known.is_some() {
        return known;
    }
    LIVE.fetch_add(1, Ordering::Release);
    let file = Arc::new(FilePages {
        path: Mutex::new(Some(path)),
        stores: AtomicBool::new(false),
        changes: AtomicU64::new(0),
        frames: Mutex::new(BTreeMap::new()),
    });
    files.push(Arc::downgrade(&file));
    Some(file)
}

fn any() -> bool {
    LIVE.load(Ordering::Acquire) != 0
}

/// `data` has just been written. `offset` None means up to the position.
pub(super) fn written(slot: FileDescriptor, offset: Option<u64>, data: &[u8]) {
    mapped::written(slot);
    if !any() || data.is_empty() {
        return;
    }
    let Some((path, position)) = source(slot) else { return };
    let Some(file) = find(&path) else { return };
    let offset = offset.unwrap_or(position.saturating_sub(data.len() as u64));
    file.changes.fetch_add(1, Ordering::AcqRel);
    // SAFETY: parts() stays within data and within the frames it holds.
    file.parts(offset, data.len(), |at, ptr, n| unsafe {
        core::ptr::copy_nonoverlapping(data[at..at + n].as_ptr(), ptr, n)
    });
}

/// Whether reads of this file have to go through `read`.
pub(super) fn stored(path: &str) -> bool {
    STORING.load(Ordering::Acquire) != 0
        && find(path).is_some_and(|f| f.stores.load(Ordering::Acquire))
}

/// `data` has just been read. Stores into a mapping are newer than the disk.
pub(super) fn read(slot: FileDescriptor, offset: Option<u64>, data: &mut [u8]) {
    if STORING.load(Ordering::Acquire) == 0 || data.is_empty() {
        return;
    }
    let Some((path, position)) = source(slot) else { return };
    let Some(file) = find(&path).filter(|f| f.stores.load(Ordering::Acquire)) else { return };
    let offset = offset.unwrap_or(position.saturating_sub(data.len() as u64));
    file.parts(offset, data.len(), |at, ptr, n| unsafe {
        // SAFETY: as above.
        core::ptr::copy_nonoverlapping(ptr, data[at..at + n].as_mut_ptr(), n)
    });
}

/// The file now ends at `size`. What follows reads as zero, also if the file
/// grows again.
pub(super) fn truncated(path: &str, size: u64) {
    mapped::changed(path);
    if !any() {
        return;
    }
    let Some(file) = find(path) else { return };
    file.changes.fetch_add(1, Ordering::AcqRel);
    // SAFETY: parts() passes a range inside a frame that it holds.
    file.parts(size, (i64::MAX as u64).saturating_sub(size) as usize, |_, ptr, n| unsafe {
        core::ptr::write_bytes(ptr, 0, n)
    });
}

pub(super) fn removed(path: &str) {
    if any() {
        if let Some(file) = find(path) {
            *file.path.lock() = None;
        }
    }
}

/// A file or a directory above it has another name now.
pub(super) fn renamed(old: &str, new: &str) {
    if !any() || old == new {
        return;
    }
    if !old.eq_ignore_ascii_case(new) {
        removed(new);
    }
    for file in FILES.lock().iter().filter_map(Weak::upgrade) {
        let mut path = file.path.lock();
        let moved = path.as_deref().and_then(|p| {
            let rest = p.get(old.len()..)?;
            (p[..old.len()].eq_ignore_ascii_case(old) && (rest.is_empty() || rest.starts_with('/')))
                .then(|| alloc::format!("{new}{rest}"))
        });
        if moved.is_some() {
            *path = moved;
        }
    }
}
