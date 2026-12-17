//! Lifetime of LXE /dev/shm files after unlink. The open file
//! descriptions own one reference to the shared frames. Each VMA owns
//! separate page references, including after fork and the last close.
use super::*;
use crate::memory::{address::PhysAddr, physical, physmap, virtual_mem};
use core::sync::atomic::{AtomicUsize, Ordering};

const PAGE: usize = 4096;
const MAX_SHM_BYTES: u64 = 128 << 20;
static LIVE: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct Object {
    frames: Vec<PhysAddr>,
    pub(crate) size: u64,
}

impl Drop for Object {
    fn drop(&mut self) {
        for frame in self.frames.drain(..) {
            virtual_mem::release_shared_frame(frame);
        }
        LIVE.fetch_sub(1, Ordering::Release);
    }
}

impl Object {
    /// Snapshot a pinned, readable file into zero-tailed shared frames.
    /// Used for unlinked LXE files and read-only WXE file sections.
    pub(crate) fn load(slot: u32, size: u64) -> Result<Self, FsError> {
        if size > MAX_SHM_BYTES {
            return Err(FsError::NoSpace);
        }
        let count = (size as usize).div_ceil(PAGE);
        let mut frames = Vec::new();
        frames.try_reserve_exact(count).map_err(|_| FsError::NoSpace)?;
        LIVE.fetch_add(1, Ordering::Release);
        let mut object = Self { frames, size };
        let mut chunk = alloc::vec![0u8; (size as usize).min(128 << 10)];
        let mut offset = 0;
        while offset < size as usize {
            let n = chunk.len().min(size as usize - offset);
            let mut used = 0;
            while used < n {
                let read = read_at(slot, (offset + used) as u64, &mut chunk[used..n])?;
                if read == 0 { return Err(FsError::IoError); }
                used += read;
            }
            for bytes in chunk[..n].chunks(PAGE) {
                let frame = physical::alloc_frame().ok_or(FsError::NoSpace)?;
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

    pub(crate) fn frames(&self) -> &[PhysAddr] {
        &self.frames
    }
}

/// Keep even an empty object alive. POSIX clients may unlink before ftruncate.
/// Record the exact descriptions *before* removing the name. A later
/// recreation of the path must not attach to an older object's pages.
pub(crate) fn unlink(path: &str) -> Result<(), FsError> {
    let (source, cookies) = {
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        let mut cookies = Vec::new();
        let mut source = None;
        for f in state.open_files.iter_mut().flatten() {
            if f.path != path || f.shm.is_some() || f.refcount == 0 || f.file_type != FileType::Regular {
                continue;
            }
            if f.lock_cookie == 0 {
                f.lock_cookie = NEXT_COOKIE.fetch_add(1, Ordering::Relaxed);
            }
            cookies.push(f.lock_cookie);
            if f.flags.read && source.is_none_or(|(_, size)| f.size > size) {
                source = Some((f.fd, f.size));
            }
        }
        if let Some((id, _)) = source {
            let f = state.open_files[id as usize].as_mut().ok_or(FsError::BadFd)?;
            f.refcount = f.refcount.checked_add(1).ok_or(FsError::TooManyOpenFiles)?;
        }
        (source, cookies)
    };
    let Some((id, size)) = source else { return delete(path); };
    let result = (|| {
        let object = Arc::new(Object::load(id, size)?);
        delete(path)?;
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        for f in state.open_files.iter_mut().flatten() {
            if !cookies.contains(&f.lock_cookie) { continue; }
            f.shm = Some(object.clone());
            f.fs_id = u32::MAX;
            f.entry_dirty = false;
            f.append_buffer.clear();
            f.size = size;
        }
        Ok(())
    })();
    decref(id);
    result
}

/// Size a previously empty, unlinked object. No pages can be mapped yet.
/// Publish all frames together, including to independently opened readers.
/// Names can be reused after unlink, so only compare object identities.
pub(super) fn set_initial_size(slot: u32, old: &Arc<Object>, size: u64) -> Result<(), FsError> {
    if size == old.size {
        return Ok(());
    }
    if old.size != 0 {
        return Err(FsError::NotSupported);
    }
    if size > MAX_SHM_BYTES {
        return Err(FsError::NoSpace);
    }
    let count = (size as usize).div_ceil(PAGE);
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(count)
        .map_err(|_| FsError::NoSpace)?;
    LIVE.fetch_add(1, Ordering::Release);
    let mut object = Object { frames, size };
    for _ in 0..count {
        let frame = physical::alloc_frame().ok_or(FsError::NoSpace)?;
        object.frames.push(frame);
        let ptr = physmap::phys_to_virt(frame).ok_or(FsError::IoError)?;
        // The frame is private until all descriptors switch below.
        unsafe {
            core::ptr::write_bytes(ptr, 0, PAGE);
        }
    }
    let object = Arc::new(object);
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let matches = |f: &OpenFile| f.shm.as_ref().is_some_and(|o| Arc::ptr_eq(o, old));
    let current = state
        .open_files
        .get(slot as usize)
        .and_then(Option::as_ref)
        .ok_or(FsError::BadFd)?;
    if !matches(current) || !current.flags.write {
        return Err(FsError::BadFd);
    }
    for f in state.open_files.iter_mut().flatten() {
        if matches(f) {
            f.shm = Some(object.clone());
            f.size = size;
        }
    }
    Ok(())
}

pub(crate) fn get(id: u32) -> Option<(Arc<Object>, FileFlags)> {
    if LIVE.load(Ordering::Acquire) == 0 { return None; }
    let vfs = vfs_lock();
    let f = vfs.as_ref()?.open_files.get(id as usize)?.as_ref()?;
    Some((f.shm.clone()?, f.flags))
}

/// Return None for ordinary files. Copy after releasing the VFS lock.
pub(super) fn io(id: u32, offset: Option<u64>, ptr: *mut u8, len: usize, write: bool)
    -> Option<Result<usize, FsError>>
{
    if LIVE.load(Ordering::Acquire) == 0 { return None; }
    let (obj, start, n) = {
        let mut vfs = vfs_lock();
        let f = vfs.as_mut()?.open_files.get_mut(id as usize)?.as_mut()?;
        let obj = f.shm.clone()?;
        if (write && !f.flags.write) || (!write && !f.flags.read) {
            return Some(Err(FsError::BadFd));
        }
        let start = offset.unwrap_or(f.position);
        let n = len.min(obj.size.saturating_sub(start) as usize);
        if n == 0 && write && len != 0 { return Some(Err(FsError::NoSpace)); }
        if offset.is_none() { f.position += n as u64; }
        (obj, start as usize, n)
    };
    let mut done = 0;
    while done < n {
        let pos = start + done;
        let off = pos % PAGE;
        let count = (n - done).min(PAGE - off);
        let Some(frame) = physmap::phys_to_virt(obj.frames[pos / PAGE]) else {
            return Some(Err(FsError::IoError));
        };
        // The Arc pins the frame, and the caller supplies a slice of len bytes.
        unsafe {
            if write {
                core::ptr::copy(ptr.add(done), frame.add(off), count);
            } else {
                core::ptr::copy(frame.add(off), ptr.add(done), count);
            }
        }
        done += count;
    }
    Some(Ok(done))
}
