//! Lifetime of open LXE files after unlink. The open file
//! descriptions own one reference to the shared frames. Each VMA owns
//! separate page references, including after fork and the last close.
use super::*;
use crate::memory::{address::PhysAddr, physical, physmap, virtual_mem};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

const PAGE: usize = 4096;
pub(crate) const MAX_SHM_BYTES: u64 = 128 << 20;
/// Larger files stay on the disk when they are removed while open.
pub(super) const MAX_UNLINKED_COPY: u64 = 16 << 20;
/// Anonymous files may be longer than what they occupy: programs reserve room
/// that they rarely fill.
const MAX_SPARSE_BYTES: u64 = 1 << 40;
static LIVE: AtomicUsize = AtomicUsize::new(0);

// The sections of files may exceed the SHM object limit. Bound the aggregate
// physical frames occupied by these larger objects, including concurrent loads
// and views that outlive the original handle.
static LARGE_PAGES: AtomicUsize = AtomicUsize::new(0);

/// How many frames all large objects together may occupy: half of the memory,
/// and at least 512 MiB.
fn large_limit() -> usize {
    (physical::total_frames() / 2).max((512 << 20) / PAGE)
}

/// The most frames one object may take at once.
fn half_free() -> usize { physical::free_frame_count() / 2 }

#[cfg(feature = "kunit")]
pub(crate) fn large_pages() -> usize { LARGE_PAGES.load(Ordering::Acquire) }

/// Whether there is room for one more large object of this size.
pub(crate) fn large_fits(size: u64) -> bool {
    let count = size.div_ceil(PAGE as u64);
    size <= MAX_SHM_BYTES
        || (count <= half_free() as u64
            && count + LARGE_PAGES.load(Ordering::Acquire) as u64 <= large_limit() as u64)
}

pub(crate) struct Object {
    // Bytes past the last frame read as zero, see extend.
    frames: Vec<PhysAddr>,
    charged_pages: usize,
    pub(crate) size: u64,
}

impl Drop for Object {
    fn drop(&mut self) {
        for frame in self.frames.drain(..) {
            virtual_mem::release_shared_frame(frame);
        }
        if self.charged_pages != 0 {
            LARGE_PAGES.fetch_sub(self.charged_pages, Ordering::Release);
        }
        LIVE.fetch_sub(1, Ordering::Release);
    }
}

/// Room for a large object whose frames follow with their first use. It counts
/// towards the limit of all large objects from the start.
pub(crate) struct Room(#[allow(dead_code)] Object);

impl Room {
    pub(crate) fn new(size: u64) -> Option<Self> {
        let mut object = Object::empty();
        // Nothing is taken yet, but the last quarter stays for others.
        let most = physical::free_frame_count() / 4 * 3;
        object.charge(usize::try_from(size.div_ceil(PAGE as u64)).ok()?, most).ok()?;
        Some(Self(object))
    }
}

impl Object {
    pub(super) fn empty() -> Self {
        LIVE.fetch_add(1, Ordering::Release);
        Self { frames: Vec::new(), size: 0, charged_pages: 0 }
    }

    /// Allocate an anonymous, zero-filled object without a VFS name or fd.
    pub(crate) fn zeroed(size: u64) -> Result<Self, FsError> {
        let mut object = Self::empty();
        object.resize(size)?;
        Ok(object)
    }

    /// Like zeroed, for content that is read-only once it is filled. Above
    /// MAX_SHM_BYTES it counts towards the limit of large snapshots.
    pub(crate) fn zeroed_snapshot(size: u64) -> Result<Self, FsError> {
        if size <= MAX_SHM_BYTES { return Self::zeroed(size); }
        if !large_fits(size) { return Err(FsError::NoSpace); }
        let count = (size as usize).div_ceil(PAGE);
        let mut object = Self::empty();
        object.charge(count, half_free())?;
        object.frames.try_reserve_exact(count).map_err(|_| FsError::NoSpace)?;
        for _ in 0..count {
            let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any).ok_or(FsError::NoSpace)?;
            object.frames.push(frame);
            let ptr = physmap::phys_to_virt(frame).ok_or(FsError::IoError)?;
            // SAFETY: this frame is private to the object until published.
            unsafe { core::ptr::write_bytes(ptr, 0, PAGE); }
        }
        object.size = size;
        Ok(object)
    }

    fn charge(&mut self, count: usize, most: usize) -> Result<(), FsError> {
        if count > most {
            return Err(FsError::NoSpace);
        }
        LARGE_PAGES.fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
            used.checked_add(count).filter(|&n| n <= large_limit())
        }).map_err(|_| FsError::NoSpace)?;
        self.charged_pages += count;
        Ok(())
    }

    /// Keep a stable slice of a named file alive while MAP_FIXED removes
    /// any previous mappings. No inode lock may span that operation.
    pub(super) fn pin(&self, offset: u64, len: u64) -> Result<Self, FsError> {
        if offset % PAGE as u64 != 0 || len == 0
            || offset.saturating_add(len) > (self.frames.len() * PAGE) as u64
        {
            return Err(FsError::InvalidPath);
        }
        let start = offset as usize / PAGE;
        let count = (len as usize).div_ceil(PAGE);
        let mut object = Self::empty();
        object.frames.try_reserve_exact(count).map_err(|_| FsError::NoSpace)?;
        for &frame in &self.frames[start..start + count] {
            if !virtual_mem::retain_shared_frame(frame) {
                return Err(FsError::NoSpace);
            }
            object.frames.push(frame);
        }
        object.size = self.size.saturating_sub(offset).min(len);
        Ok(object)
    }

    /// The caller holds the inode lock and applies its seal or quota policy.
    pub(super) fn resize(&mut self, size: u64) -> Result<(), FsError> {
        if size > MAX_SHM_BYTES { return Err(FsError::NoSpace); }
        if size < self.size {
            self.shrink(size)?;
        }
        self.occupy(size)?;
        self.size = size;
        Ok(())
    }

    /// Like resize, but beyond its limit frames follow with their first use.
    fn extend(&mut self, size: u64) -> Result<(), FsError> {
        if size <= MAX_SHM_BYTES { return self.resize(size); }
        if size > MAX_SPARSE_BYTES { return Err(FsError::NoSpace); }
        if size < self.size {
            self.shrink(size)?;
        }
        self.size = size;
        Ok(())
    }

    fn shrink(&mut self, size: u64) -> Result<(), FsError> {
        let count = (size as usize).div_ceil(PAGE);
        let frames = &mut self.frames;
        if size as usize / PAGE < frames.len() {
            // No reverse map yet. Refuse to detach a mapped page rather
            // than letting a stale writable mapping survive truncation.
            if frames[size as usize / PAGE..].iter().copied().any(virtual_mem::shared_frame_mapped) {
                return Err(FsError::Busy);
            }
            for frame in frames.drain(count..) {
                virtual_mem::release_shared_frame(frame);
            }
            let spare = self.charged_pages.saturating_sub(count);
            if spare != 0 {
                self.charged_pages -= spare;
                LARGE_PAGES.fetch_sub(spare, Ordering::Release);
            }
            let tail = size as usize % PAGE;
            if tail != 0 {
                let ptr = physmap::phys_to_virt(frames[count-1]).ok_or(FsError::IoError)?;
                unsafe { core::ptr::write_bytes(ptr.add(tail), 0, PAGE - tail); }
            }
        }
        Ok(())
    }

    /// Provide zeroed frames for everything before end. Graphics drivers keep
    /// all their memory in one file. Above MAX_SHM_BYTES it counts towards the
    /// limit of large objects.
    pub(crate) fn occupy(&mut self, end: u64) -> Result<(), FsError> {
        let count = usize::try_from(end).map_err(|_| FsError::NoSpace)?.div_ceil(PAGE);
        if count > self.frames.len() {
            if end > MAX_SHM_BYTES {
                if end > MAX_SPARSE_BYTES { return Err(FsError::NoSpace); }
                self.charge(count.saturating_sub(self.charged_pages), half_free())?;
            }
            let frames = &mut self.frames;
            let previous = frames.len();
            let extra = count - previous;
            // Keep at least 16 MiB for page tables and process exit.
            if physical::free_frame_count() < extra + 4096 { return Err(FsError::NoSpace); }
            frames.try_reserve(extra).map_err(|_| FsError::NoSpace)?;
            for _ in 0..extra {
                let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any);
                let Some(ptr) = frame.and_then(physmap::phys_to_virt) else {
                    if let Some(frame) = frame { physical::free_frame(frame); }
                    for frame in frames.drain(previous..) { virtual_mem::release_shared_frame(frame); }
                    return Err(FsError::NoSpace);
                };
                unsafe { core::ptr::write_bytes(ptr, 0, PAGE); }
                frames.push(frame.unwrap());
            }
        }
        Ok(())
    }

    /// Fill a range of a new, unpublished object without exposing frame addresses.
    pub(crate) fn initialize_at(&mut self, start: u64, bytes: &[u8]) -> Result<(), FsError> {
        if start > self.size || bytes.len() as u64 > self.size - start {
            return Err(FsError::InvalidPath);
        }
        // SAFETY: transfer in write mode only reads the supplied slice.
        unsafe { self.transfer(start, bytes.as_ptr() as *mut u8, bytes.len(), true)?; }
        Ok(())
    }

    /// The object pins the frames. The caller must supply a valid buffer
    /// for len bytes, readable for a write and writable for a read.
    pub(super) unsafe fn transfer(&self, start: u64, ptr: *mut u8, len: usize, write: bool)
        -> Result<usize, FsError>
    {
        let n = len.min(self.size.saturating_sub(start) as usize);
        let mut done = 0;
        while done < n {
            let pos = start as usize + done;
            let off = pos % PAGE;
            let count = (n - done).min(PAGE - off);
            let Some(&frame) = self.frames.get(pos / PAGE) else {
                if write { return Err(FsError::NoSpace); }
                // SAFETY: the caller supplies len writable bytes.
                unsafe { core::ptr::write_bytes(ptr.add(done), 0, count); }
                done += count;
                continue;
            };
            let Some(frame) = physmap::phys_to_virt(frame) else {
                return Err(FsError::IoError);
            };
            // The object lock pins the frame and the caller supplies len bytes.
            unsafe {
                if write {
                    core::ptr::copy(ptr.add(done), frame.add(off), count);
                } else {
                    core::ptr::copy(frame.add(off), ptr.add(done), count);
                }
            }
            done += count;
        }
        Ok(done)
    }

    /// Snapshot a pinned, readable file into zero-tailed shared frames.
    /// Used for unlinked LXE files and read-only WXE file sections.
    pub(crate) fn load(slot: u32, size: u64) -> Result<Self, FsError> {
        if size > MAX_SHM_BYTES {
            return Err(FsError::NoSpace);
        }
        Self::load_section(slot, size, size)
    }

    /// For sections of files, which can be larger. The caller must pin a
    /// readable regular file. From `filled` on it is known to hold only zeros.
    /// This does not change anonymous or LXE SHM limits.
    pub(crate) fn load_section(slot: u32, size: u64, filled: u64) -> Result<Self, FsError> {
        if !large_fits(size) {
            return Err(FsError::NoSpace);
        }
        let count = (size as usize).div_ceil(PAGE);
        let mut frames = Vec::new();
        frames.try_reserve_exact(count).map_err(|_| FsError::NoSpace)?;
        LIVE.fetch_add(1, Ordering::Release);
        let mut object = Self { frames, size, charged_pages: 0 };
        if size > MAX_SHM_BYTES {
            object.charge(count, half_free())?;
        }
        let mut chunk = alloc::vec![0u8; (size as usize).min(128 << 10)];
        let mut offset = 0;
        while offset < size as usize {
            let n = chunk.len().min(size as usize - offset);
            let known = (filled.saturating_sub(offset as u64)).min(n as u64) as usize;
            chunk[known..n].fill(0);
            let mut used = 0;
            while used < known {
                let read = read_at(slot, (offset + used) as u64, &mut chunk[used..known])?;
                if read == 0 { return Err(FsError::IoError); }
                used += read;
            }
            for bytes in chunk[..n].chunks(PAGE) {
                let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any).ok_or(FsError::NoSpace)?;
                object.frames.push(frame);
                let ptr = physmap::phys_to_virt(frame).ok_or(FsError::IoError)?;
                // SAFETY: this frame is private to the object until published.
                unsafe {
                    core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                    core::ptr::write_bytes(ptr.add(bytes.len()), 0, PAGE - bytes.len());
                }
            }
            offset += n;
        }
        Ok(object)
    }

    /// Whether a range inside the file holds nothing but zeros.
    pub(crate) fn blank(&self, offset: u64, len: u64) -> bool {
        let Some(end) = offset.checked_add(len).filter(|&end| end <= self.size.next_multiple_of(PAGE as u64)) else {
            return false;
        };
        let (start, end) = (offset as usize / PAGE, (end as usize).div_ceil(PAGE).min(self.frames.len()));
        self.frames.get(start..end).unwrap_or(&[]).iter().all(|&frame| {
            physmap::phys_to_virt(frame).is_some_and(|ptr| {
                // SAFETY: the object owns the frame, the caller holds its lock.
                unsafe { core::slice::from_raw_parts(ptr as *const u64, PAGE / 8) }.iter().all(|&word| word == 0)
            })
        })
    }

    pub(crate) fn frames(&self) -> &[PhysAddr] {
        &self.frames
    }
}

/// Keep even an empty object alive. POSIX clients may unlink before ftruncate.
/// Record the exact descriptions *before* removing the name. A later
/// recreation of the path must not attach to an older object's pages.
pub(crate) fn unlink(path: &str) -> Result<(), FsError> {
    retire(path, || delete(path))
}

/// Replacing a file takes its name away like an unlink. Programs that still
/// have the old one open keep reading it: dpkg replaces libraries in use.
pub(crate) fn rename(old: &str, new: &str) -> Result<(), FsError> {
    if old.eq_ignore_ascii_case(new) {
        return super::rename(old, new); // The same file.
    }
    retire(new, || super::rename(old, new))
}

/// `change` puts something else in the place of `path`. Whoever has the old file
/// open keeps it.
pub(super) fn replacing(path: &str, change: impl FnOnce() -> Result<(), FsError>) -> Result<(), FsError> {
    retire(path, change)
}

/// The same for the file behind an open description. It fails if that file does
/// not have the name `old` any more.
pub(crate) fn rename_open(id: u32, old: &str, new: &str) -> Result<(), FsError> {
    if old.eq_ignore_ascii_case(new) {
        return super::rename_description(id, old, new);
    }
    retire(new, || super::rename_description(id, old, new))
}

/// Counts up before the clusters of an open file are released and again when
/// its content is in memory. A read from the disk is only valid if the number
/// is the same before and after it.
static LEAVING: [AtomicU32; super::MAX_OPEN_FILES] = [const { AtomicU32::new(0) }; super::MAX_OPEN_FILES];

/// The number of a slot, once no removal is in progress.
pub(super) fn leaving(slot: u32) -> u32 {
    let Some(count) = LEAVING.get(slot as usize) else { return 0 };
    let mut attempts = 0;
    loop {
        let now = count.load(Ordering::SeqCst);
        if now & 1 == 0 { return now; }
        crate::task::scheduler::contention_backoff(&mut attempts);
    }
}

pub(super) struct Leaving(Vec<u32>);

impl Leaving {
    /// One that `retire` has marked already stays its own.
    fn start(mut slots: Vec<u32>) -> Self {
        slots.retain(|&slot| {
            let count = &LEAVING[slot as usize];
            let now = count.load(Ordering::SeqCst);
            now & 1 == 0 && count.compare_exchange(now, now + 1, Ordering::SeqCst, Ordering::SeqCst).is_ok()
        });
        Self(slots)
    }
}

/// The content of this file goes away without a copy, and its clusters get
/// free. A read that has begun must not return what is in them afterwards.
/// Call it with the gate held, and keep it until the descriptions are marked.
pub(super) fn content_leaves(path: &str) -> Leaving {
    let slots = vfs_lock().as_ref().map_or(Vec::new(), |state| state.open_files.iter().flatten()
        .filter(|file| super::extent::same_name(file, path)).map(|file| file.fd).collect());
    Leaving::start(slots)
}

impl Drop for Leaving {
    fn drop(&mut self) {
        for &slot in &self.0 { LEAVING[slot as usize].fetch_add(1, Ordering::SeqCst); }
    }
}

/// Whether a file was opened by this name. exFAT finds every spelling of a
/// name, the others only the one they have.
pub(super) fn has_name(file: &crate::fs::file::OpenFile, path: &str) -> bool {
    if matches!(file.fs_id, 3 | 6) { file.path.eq_ignore_ascii_case(path) } else { file.path == path }
}

fn retire(path: &str, remove: impl FnOnce() -> Result<(), FsError>) -> Result<(), FsError> {
    let route = tmpfs::route(path);
    if matches!(route, tmpfs::Route::Ram(..)) {
        // A tmpfs file description already pins its own node.
        return remove();
    }
    let backing = route.writable(path)?;
    super::mapped::forget(backing);
    let _gate = super::name_gate(backing);
    let (source, cookies, slots) = {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        let mut cookies = Vec::new();
        let mut slots = Vec::new();
        let mut source = None;
        for f in state.open_files.iter_mut().flatten() {
            if !has_name(f, backing) || f.path_retired || f.shm.is_some() || f.tmpfs.is_some()
                || f.refcount == 0 || f.file_type != FileType::Regular
                || !matches!(f.fs_id, 3 | 6 | 8)
            {
                continue;
            }
            if f.lock_cookie == 0 {
                f.lock_cookie = NEXT_COOKIE.fetch_add(1, Ordering::Relaxed);
            }
            cookies.push(f.lock_cookie);
            slots.push(f.fd);
            // The snapshot is internal to the VFS. A write-only opener
            // retains its access mode and can size a fresh, empty object.
            if source.is_none_or(|(_, size)| f.size > size) {
                source = Some((f.fd, f.size));
            }
        }
        if let Some((id, _)) = source {
            let f = state.open_files[id as usize].as_mut().ok_or(FsError::BadFd)?;
            f.refcount = f.refcount.checked_add(1).ok_or(FsError::TooManyOpenFiles)?;
        }
        (source, cookies, slots)
    };
    let Some((id, size)) = source else { return remove(); };
    let result = (|| {
        // Copying a large file would take long and need as much memory.
        if size > MAX_UNLINKED_COPY {
            match super::links::keep_open(backing) {
                Ok(()) => return remove(),
                Err(FsError::NotSupported) => {}
                Err(e) => return Err(e),
            }
        }
        let object = Anonymous::new(Object::load(id, size)?, Label::Unlinked(String::from(path)), false);
        let _leaving = Leaving::start(slots);
        remove()?;
        #[cfg(feature = "kunit")]
        super::extent_test::removed();
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        for f in state.open_files.iter_mut().flatten() {
            if !has_name(f, backing) || !cookies.contains(&f.lock_cookie) { continue; }
            f.shm = Some(object.clone());
            f.fs_id = u32::MAX;
            f.path_retired = true;
            f.entry_dirty = false;
            f.touched = false;
            f.append_buffer.clear();
            f.size = size;
        }
        Ok(())
    })();
    decref(id);
    result
}

pub(crate) const DEVICE: u32 = 0x7f01;
const SEAL_SEAL: u32 = 1;
const SEAL_SHRINK: u32 = 2;
const SEAL_GROW: u32 = 4;
const SEAL_WRITE: u32 = 8;
const SEAL_FUTURE_WRITE: u32 = 16;
const SEAL_EXEC: u32 = 32;

/// These are display labels for procfs only. They are never resolved by the VFS.
pub(crate) enum Label {
    Memfd(String),
    Unlinked(String),
}

/// File descriptions share the same size, frame array and seals even
/// when opened independently before unlink. The object lock serializes
/// frame publication, mmap, sealing and writes. Never wait for it in VFS.
pub(crate) struct Anonymous {
    pub ino: u64,
    pub name: Label,
    pub data: Mutex<Contents>,
}

pub(crate) struct Contents {
    pub object: Object,
    seals: u32,
}

impl Anonymous {
    fn new(object: Object, name: Label, allow_sealing: bool) -> Arc<Self> {
        Arc::new(Self {
            ino: NEXT_COOKIE.fetch_add(1, Ordering::Relaxed),
            name,
            data: Mutex::new(Contents {
                object,
                seals: if allow_sealing { 0 } else { SEAL_SEAL },
            }),
        })
    }

    /// Memory for a caller that needs no descriptor.
    pub(crate) fn unnamed(name: &str, size: u64) -> Result<Arc<Self>, FsError> {
        let file = Self::new(Object::empty(), Label::Memfd(String::from(name)), false);
        file.data.lock().object.extend(size)?;
        Ok(file)
    }

    pub(super) fn truncate(&self, size: u64) -> Result<(), FsError> {
        self.data.lock().resize(self, size)
    }

    pub(crate) fn exec_sealed(&self) -> bool {
        self.data.lock().seals & SEAL_EXEC != 0
    }

    pub(crate) fn seals(&self, add: Option<u32>) -> Result<u32, FsError> {
        if !matches!(self.name, Label::Memfd(_)) { return Err(FsError::InvalidPath); }
        let mut data = self.data.lock();
        let Some(bits) = add else { return Ok(data.seals) };
        if bits & !(SEAL_SEAL | SEAL_SHRINK | SEAL_GROW | SEAL_WRITE | SEAL_FUTURE_WRITE) != 0 {
            return Err(FsError::InvalidPath);
        }
        if data.seals & SEAL_SEAL != 0 { return Err(FsError::Sealed); }
        if bits & SEAL_WRITE != 0 && data.seals & SEAL_WRITE == 0
            && data.object.frames.iter().copied().any(virtual_mem::shared_frame_mapped)
        {
            return Err(FsError::Busy);
        }
        data.seals |= bits;
        Ok(0)
    }
}

impl Contents {
    pub(crate) fn may_write(&self) -> bool {
        self.seals & (SEAL_WRITE | SEAL_FUTURE_WRITE) == 0
    }

    /// Occupy everything before end, which a sealed file may not pass.
    pub(crate) fn reserve(&mut self, end: u64) -> Result<(), FsError> {
        if end > self.object.size && self.seals & SEAL_GROW != 0 {
            return Err(FsError::Sealed);
        }
        self.object.occupy(end)
    }

    fn resize(&mut self, file: &Anonymous, size: u64) -> Result<(), FsError> {
        let old = self.object.size;
        if old == size { return Ok(()); }
        if (size > old && self.seals & SEAL_GROW != 0) || (size < old && self.seals & SEAL_SHRINK != 0) {
            return Err(FsError::Sealed);
        }
        self.object.extend(size)?;
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        for f in state.open_files.iter_mut().flatten() {
            if f.shm.as_deref().is_some_and(|o| core::ptr::eq(o, file)) { f.size = size; }
        }
        Ok(())
    }
}

pub(crate) fn create(name: &str, allow_sealing: bool) -> Result<u32, FsError> {
    create_memfd(name, allow_sealing, false)
}

pub(crate) fn create_memfd(name: &str, allow_sealing: bool, noexec: bool) -> Result<u32, FsError> {
    // MFD_NOEXEC_SEAL implies ALLOW_SEALING. Publish the inode only after
    // both the execute bits and the initial seal are in place.
    let file = Anonymous::new(Object::empty(), Label::Memfd(String::from(name)), allow_sealing || noexec);
    if noexec {
        file.data.lock().seals |= SEAL_EXEC;
    }
    let mode = if noexec { 0o666 } else { 0o777 };
    description(file, FileFlags::READ_WRITE, tmpfs::encode_mode(mode, false))
}

/// An exec keeps the anonymous inode alive even after the last CLOEXEC
/// description closes. Each procfs open gets an independent file offset.
#[derive(Clone)]
pub(crate) struct Executable {
    pub file: Arc<Anonymous>,
    pub mode: u16,
}

impl Executable {
    pub fn from_fd(id: u32) -> Option<Self> {
        let (file, _) = get(id)?;
        let mode = super::fstat_with_metadata(id).ok()?.4;
        Some(Self { file, mode })
    }

    pub fn reopen(&self) -> Result<u32, FsError> {
        description(self.file.clone(), FileFlags::READ_ONLY, self.mode)
    }
}

/// Another description of the same memory.
pub(super) fn reopen(file: Arc<Anonymous>, flags: FileFlags, mode: u16) -> Result<u32, FsError> {
    let new = description(file, flags, mode)?;
    if flags.truncate {
        if let Err(error) = super::ftruncate_to(new, 0) {
            super::decref(new);
            return Err(error);
        }
    }
    Ok(new)
}

fn description(file: Arc<Anonymous>, flags: FileFlags, mode: u16) -> Result<u32, FsError> {
    let size = file.data.lock().object.size;
    let many = crate::task::scheduler::current_fd_many();
    let caller = (crate::task::scheduler::current_thread_uid(), crate::task::scheduler::current_thread_gid());
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if !state.has_slot(many) {
        return Err(FsError::TooManyOpenFiles);
    }
    // The same content has one owner, whoever opens it once more.
    let owner = state.open_files.iter().flatten()
        .find(|other| other.shm.as_ref().is_some_and(|shm| Arc::ptr_eq(shm, &file)))
        .and_then(|other| other.owner)
        .unwrap_or(caller);
    let fd = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
    state.open_files[fd as usize] = Some(OpenFile {
        dos_attrs: 0,
        fd,
        path: String::new(),
        file_type: FileType::Regular,
        flags,
        position: 0,
        size,
        times: FileTimes::default(),
        mode,
        owner: Some(owner),
        mount_pin: None,
        path_retired: true,
        link: None,
        fs_id: u32::MAX,
        inode: file.ino as u32,
        parent_cluster: 0,
        refcount: 1,
        advisory_lock: None,
        lock_cookie: file.ino,
        ofd_locks: Vec::new(),
        listing: None,
        tmpfs: None,
        shm: Some(file),
        seek_cache_offset: 0,
        seek_cache_cluster: 0,
        entry_dirty: false,
        touched: false,
        append_buffer_offset: 0,
        append_buffer: Vec::new(),
        readahead: ReadAheadState::new(0),
    });
    Ok(fd)
}

pub(crate) fn get(id: u32) -> Option<(Arc<Anonymous>, FileFlags)> {
    if LIVE.load(Ordering::Acquire) == 0 { return None; }
    let vfs = vfs_lock();
    let f = vfs.as_ref()?.open_files.get(id as usize)?.as_ref()?;
    Some((f.shm.clone()?, f.flags))
}

/// Positional writes must leave a shared description's cursor untouched.
pub(crate) fn write_at(id: u32, offset: u64, bytes: &[u8]) -> Result<usize, FsError> {
    io(id, Some(offset), bytes.as_ptr() as *mut u8, bytes.len(), true)
        .unwrap_or(Err(FsError::BadFd))
}

/// Return None for ordinary files. Copy after releasing the VFS lock.
pub(super) fn io(id: u32, offset: Option<u64>, ptr: *mut u8, len: usize, write: bool)
    -> Option<Result<usize, FsError>>
{
    let (file, flags) = get(id)?;
    if (write && !flags.write) || (!write && !flags.read) {
        return Some(Err(FsError::BadFd));
    }
    let mut data = file.data.lock();
    let start = {
        let vfs = vfs_lock();
        let Some(f) = vfs.as_ref().and_then(|v| v.open_files.get(id as usize)).and_then(Option::as_ref)
            .filter(|f| f.shm.as_ref().is_some_and(|other| Arc::ptr_eq(other, &file))) else {
                return Some(Err(FsError::BadFd));
            };
        if write && flags.append { data.object.size } else { offset.unwrap_or(f.position) }
    };
    if write && len != 0 {
        if !data.may_write() { return Some(Err(FsError::Sealed)); }
        let end = start.saturating_add(len as u64);
        if end > data.object.size {
            if let Err(e) = data.reserve(end).and_then(|_| data.resize(&file, end)) {
                return Some(Err(e));
            }
        }
        if let Err(e) = data.reserve(end) { return Some(Err(e)); }
    }
    let done = match unsafe { data.object.transfer(start, ptr, len, write) } {
        Ok(done) => done,
        Err(e) => return Some(Err(e)),
    };
    if offset.is_none() && done != 0 {
        let mut vfs = vfs_lock();
        if let Some(f) = vfs.as_mut().and_then(|v| v.open_files.get_mut(id as usize)).and_then(Option::as_mut)
            .filter(|f| f.shm.as_ref().is_some_and(|other| Arc::ptr_eq(other, &file))) {
                f.position = start + done as u64;
            }
    }
    Some(Ok(done))
}
