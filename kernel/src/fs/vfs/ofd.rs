//! Record locks. Keep them separate from BSD flock.
//!
//! A lock belongs either to an open file description (OFD), whose last close
//! retires it, or to a process (classic POSIX locks). A process loses its
//! locks on a file as soon as it closes any descriptor of this file.
use super::*;

pub(crate) const EOF: u64 = 1 << 63;
const MAX_LOCKS: usize = 1024;

/// Canonical half-open range [start, end).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Lock {
    pub start: u64,
    pub end: u64,
    pub exclusive: bool,
    /// Descriptor table of the owning process, 0 for an OFD lock.
    pub owner: u64,
    /// Native ID of the owning process, as reported by F_GETLK.
    pub pid: u32,
}

impl Lock {
    fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Op {
    Query,
    Set,
    Unlock,
}

/// Restrict this extension to an isolated, unprotected mount. Neither a
/// rename nor moving a parent directory can cross the mount boundary.
pub(super) fn link_mount(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/System/var/wxe/drive_c/") else { return false; };
    rest.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !rest.split('/').next().unwrap_or("").eq_ignore_ascii_case("Windows")
}

/// Link two names only within a single native inode namespace. No VFS
/// lock is held while locking the driver or committing its journal.
pub(crate) fn hard_link(source: &str, target: &str) -> Result<(), FsError> {
    if !matches!(tmpfs::route(source), tmpfs::Route::Native)
        || !matches!(tmpfs::route(target), tmpfs::Route::Native)
    {
        return Err(FsError::NotSupported);
    }
    let mount = {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::IoError)?;
        let safe = find_submount(source, &state.mount_points)
            .is_some_and(|(path, _, kind)| kind == FsType::CoreFs && link_mount(path));
        if !safe {
            return Err(FsError::NotSupported);
        }
        state.corefs_handle_for_path(source).ok_or(FsError::NotSupported)?
    };
    // A grant for protected runtime files must not outlive the operation
    // through an alias in an unrestricted directory.
    if protected::scope(source).is_some() || protected::scope(target).is_some() {
        return Err(FsError::PermissionDenied);
    }
    let _change = file_bind::changing(target, None)?;
    let plan = prepare_detached_rename(source, target)?.ok_or(FsError::NotSupported)?;
    let DetachedRenameBackend::CoreFs(driver) = plan.backend else {
        return Err(FsError::NotSupported);
    };
    if !Arc::ptr_eq(&mount, &driver) { return Err(FsError::Busy); }
    driver.hard_link(&plan.old_path, &plan.new_path)
}

pub(crate) fn corefs_details(slot: FileDescriptor) -> Option<(u32, u32, u64, u64, u32, bool)> {
    let (driver, id) = {
        let vfs = vfs_lock();
        let state = vfs.as_ref()?;
        let file = state.open_files.get(slot as usize)?.as_ref()?;
        if file.fs_id != 8 { return None; }
        (state.corefs_handle_for_path(&file.path)?, file.inode)
    };
    let (serial, size, allocated, links, directory) = driver.file_details(id)?;
    Some((serial, id, size, allocated, links, directory))
}

/// Use the same serial as open-file identity. Release the VFS lock before
/// reading the optional volume label from the root directory.
pub(crate) fn exfat_volume(root: &str, with_label: bool) -> Result<(u32, Vec<u16>), FsError> {
    let driver = {
        let vfs = vfs_lock();
        let state = vfs.as_ref().ok_or(FsError::NotFound)?;
        if root == "/" {
            state.exfat_fs.clone()
        } else {
            state.mounted_exfat.iter().find(|(path, _)| path == root)
                .map(|(_, driver)| Arc::clone(driver))
        }.ok_or(FsError::NotFound)?
    };
    let label = if with_label { driver.lock_inner().volume_label()? } else { Vec::new() };
    Ok((driver.volume_serial, label))
}

/// Size and allocation unit for an open exFAT object, including empty
/// files without a first cluster. Obtain them under the same VFS lock.
pub(crate) fn exfat_sizes(slot: FileDescriptor) -> Option<(u64, u64, bool, bool)> {
    let vfs = vfs_lock();
    let state = vfs.as_ref()?;
    let file = state.open_files.get(slot as usize)?.as_ref()?;
    let cluster = match file.fs_id {
        3 => state.exfat_fs.as_ref()?.cluster_bytes(),
        6 => state.mounted_exfat_handle_for_path(&file.path)?.cluster_bytes(),
        _ => return None,
    } as u64;
    let directory = file.file_type == crate::fs::file::FileType::Directory;
    let size = if directory { 0 } else { file.size };
    let allocated = size.checked_next_multiple_of(cluster)?;
    Some((size, allocated, directory, file.path_retired))
}

/// An allocated exFAT file has a first cluster unique on its live volume.
/// Do not substitute a descriptor slot or a pathname for an unallocated file.
pub(crate) fn exfat_identity(slot: FileDescriptor) -> Option<(u32, u32)> {
    let vfs = vfs_lock();
    let state = vfs.as_ref()?;
    let file = state.open_files.get(slot as usize)?.as_ref()?;
    if file.path_retired {
        return None;
    }
    let serial = match file.fs_id {
        3 => state.exfat_fs.as_ref()?.volume_serial,
        6 => state.mounted_exfat_handle_for_path(&file.path)?.volume_serial,
        _ => return None,
    };
    // The layout bit of an inode changes when a file becomes fragmented.
    let (cluster, _) = crate::fs::exfat::decode_inode(file.inode);
    if cluster >= 2 {
        return Some((serial, cluster));
    }
    // An empty file has no cluster yet. Tell it apart by its name, outside of
    // the range of clusters. The identity changes with the first data.
    let name = file.path.bytes().fold(0x811c_9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    });
    Some((serial, name | 0x8000_0000))
}

pub(super) fn same_file(file: &OpenFile, other: &OpenFile) -> bool {
    if file.fs_id != other.fs_id {
        return false;
    }
    match (&file.tmpfs, &other.tmpfs) {
        (Some(a), Some(b)) => return Arc::ptr_eq(&a.node, &b.node),
        (None, None) => (),
        _ => return false,
    }
    #[cfg(target_arch = "x86_64")]
    match (&file.shm, &other.shm) {
        (Some(a), Some(b)) => return Arc::ptr_eq(a, b),
        (None, None) => (),
        _ => return false,
    }
    // A replacement may reuse the pathname of a still-open, deleted file.
    if file.path_retired || other.path_retired {
        return file.path_retired
            && other.path_retired
            && file.inode != 0
            && file.inode == other.inode;
    }
    file.path == other.path
        || matches!(file.fs_id, 3 | 6) && file.path.eq_ignore_ascii_case(&other.path)
}

/// Another description of the same file with appended data that is still only
/// in its buffer. The data, and the size of the file, count for everyone.
pub(super) fn unwritten_peer(state: &VfsState, slot: FileDescriptor) -> Option<FileDescriptor> {
    let file = state.open_files.get(slot as usize)?.as_ref()?;
    if !matches!(file.fs_id, 3 | 6) {
        return None;
    }
    state.pending_exfat.candidates().find(|&other| {
        other != slot as usize
            && state.open_files[other].as_ref()
                .is_some_and(|peer| !peer.append_buffer.is_empty() && same_file(file, peer))
    }).map(|other| other as FileDescriptor)
}

/// Lock a description with nothing left in the buffers of its file. Never
/// wait for a peer while holding the own writer: it may wait for this one.
pub(super) fn lock_settled(slot: FileDescriptor) -> Result<(super::SlotWriter, super::VfsLockGuard), FsError> {
    let mut attempts = 0;
    loop {
        let writer = super::slot_writer(slot)?;
        let vfs = super::lock_after_append(slot, &writer)?;
        // A peer that keeps appending must not hold up this one for ever.
        let peer = vfs.as_ref().filter(|_| attempts < 8).and_then(|state| unwritten_peer(state, slot));
        let Some(peer) = peer else { return Ok((writer, vfs)) };
        drop(vfs);
        drop(writer);
        attempts += 1;
        if super::flush_exfat_append_buffer(peer).is_err() {
            // The peer keeps its data and reports the error to its owner.
            attempts = 8;
        }
    }
}

/// A second, independent description of an open regular file. It never
/// allows more than the first one. None if the file has no name any more and
/// no content in memory, or is not a regular file.
#[cfg(target_arch = "x86_64")]
pub(crate) fn reopen(slot: FileDescriptor, flags: FileFlags) -> Option<Result<FileDescriptor, FsError>> {
    let (path, memory, mode, ram, pin, link) = {
        let vfs = vfs_lock();
        let file = vfs.as_ref()?.open_files.get(slot as usize)?.as_ref()?;
        if file.file_type != crate::fs::file::FileType::Regular {
            return None;
        }
        if flags.read && !file.flags.read || (flags.write || flags.truncate) && !file.flags.write {
            return Some(Err(FsError::PermissionDenied));
        }
        if file.shm.is_none() && (file.path_retired || !(matches!(file.fs_id, 3 | 6) || file.tmpfs.is_some())) {
            return None;
        }
        (file.path.clone(), file.shm.clone(), file.mode, file.tmpfs.is_some(), file.mount_pin.clone(), file.link.clone())
    };
    if let Some(memory) = memory {
        return Some(super::shm::reopen(memory, flags, mode));
    }
    // Truncate only after it is certain that this is the same file. A file on
    // a disk is known by its place there. The mounts of the caller may not
    // lead to it: it can come from another container, or be bound elsewhere.
    let flags_now = FileFlags { create: false, truncate: false, ..flags };
    let opened = if ram {
        super::open(&path, flags_now)
    } else {
        // What a restricted process may reach counts here as for any name.
        super::confined::open(&path, &flags)
            .and_then(|_| super::confinement::open(&path, flags.write || flags.truncate || flags.append))
            .and_then(|_| super::open_backing(&path, flags_now, None, 0))
    };
    let new = match opened {
        Ok(new) => new,
        Err(error) => return Some(Err(error)),
    };
    let same = {
        let mut vfs = vfs_lock();
        vfs.as_mut().is_some_and(|state| {
            let get = |id: FileDescriptor| state.open_files.get(id as usize).and_then(Option::as_ref);
            let same = matches!((get(slot), get(new)), (Some(a), Some(b)) if same_file(a, b));
            if let Some(file) = state.open_files.get_mut(new as usize).and_then(Option::as_mut).filter(|_| same && !ram) {
                file.mount_pin = pin;
                file.link = link;
            }
            same
        })
    };
    if !same {
        // Deleted or replaced in the meantime.
        super::decref(new);
        return None;
    }
    if flags.truncate {
        if let Err(error) = super::ftruncate_to(new, 0) {
            super::decref(new);
            return Some(Err(error));
        }
    }
    Some(Ok(new))
}

static OWNERS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

pub(crate) fn new_owner() -> u64 {
    OWNERS.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
}

/// The current process closes a descriptor of this file, which is still open.
pub(crate) fn closing(slot: FileDescriptor) {
    if OWNERS.load(core::sync::atomic::Ordering::Relaxed) == 1 {
        return; // no process has used such locks
    }
    let owner = crate::task::scheduler::current_lock_owner(false);
    if owner == 0 {
        return;
    }
    let mut vfs = vfs_lock();
    let Some(files) = vfs.as_mut().map(|state| &mut state.open_files) else { return };
    take_owned(files, slot as usize, owner);
}

/// The last thread of a process has closed its descriptor table.
pub(crate) fn release_owner(owner: u64) {
    if owner == 0 {
        return;
    }
    if let Some(state) = vfs_lock().as_mut() {
        for file in state.open_files.iter_mut().flatten() {
            file.ofd_locks.retain(|lock| lock.owner != owner);
        }
    }
}

/// Remove the locks of a process on this file from all open descriptions.
fn take_owned(files: &mut [Option<OpenFile>], index: usize, owner: u64) {
    for i in 0..files.len() {
        let (Some(file), Some(other)) = (files.get(index).and_then(Option::as_ref), &files[i]) else { continue };
        if other.ofd_locks.iter().any(|lock| lock.owner == owner) && same_file(file, other) {
            if let Some(other) = files[i].as_mut() {
                other.ofd_locks.retain(|lock| lock.owner != owner);
            }
        }
    }
}

// A lock conversion replaces only the covered bytes. Split both edges
// before coalescing adjacent ranges of equal type. Failure is atomic.
fn replace(locks: &mut Vec<Lock>, request: Lock, unlock: bool) -> Result<(), FsError> {
    let mut next = Vec::new();
    next.try_reserve_exact(locks.len() + 2)
        .map_err(|_| FsError::NoSpace)?;
    for &old in locks.iter() {
        if !request.overlaps(old) {
            next.push(old);
            continue;
        }
        if old.start < request.start {
            next.push(Lock {
                end: request.start,
                ..old
            });
        }
        if old.end > request.end {
            next.push(Lock {
                start: request.end,
                ..old
            });
        }
    }
    if !unlock {
        next.push(request);
    }
    next.sort_unstable_by_key(|r| r.start);
    next.dedup_by(|b, a| {
        if a.end == b.start && a.exclusive == b.exclusive {
            a.end = b.end;
            true
        } else {
            false
        }
    });
    if next.len() > MAX_LOCKS {
        return Err(FsError::NoSpace);
    }
    *locks = next;
    Ok(())
}

/// Return a conflicting lock if present. The caller waits outside the VFS
/// lock. The cookie prevents a pending call from locking a reused slot.
pub(crate) fn attempt(
    slot: FileDescriptor,
    op: Op,
    request: Lock,
    cookie: &mut u64,
) -> Result<Option<Lock>, FsError> {
    let mut vfs = vfs_lock();
    let files = &mut vfs.as_mut().ok_or(FsError::IoError)?.open_files;
    let index = slot as usize;
    let file = files
        .get(index)
        .and_then(Option::as_ref)
        .ok_or(FsError::BadFd)?;
    if file.refcount == 0 || (*cookie != 0 && *cookie != file.lock_cookie) {
        return Err(FsError::BadFd);
    }
    if op == Op::Set
        && if request.exclusive {
            !file.flags.write
        } else {
            !file.flags.read
        }
    {
        return Err(FsError::BadFd);
    }
    let mut conflict = None;
    if op != Op::Unlock {
        for (i, other) in files.iter().enumerate() {
            let Some(other) = other else { continue };
            if (i == index && file.ofd_locks.iter().all(|lock| lock.owner == request.owner))
                || other.refcount == 0
                || other.ofd_locks.is_empty()
                || !same_file(file, other)
            {
                continue;
            }
            if let Some(lock) = other
                .ofd_locks
                .iter()
                .find(|lock| {
                    let own = lock.owner == request.owner && (lock.owner != 0 || i == index);
                    !own && (lock.exclusive || request.exclusive) && lock.overlaps(request)
                })
            {
                if conflict.is_none_or(|old: Lock| lock.start < old.start) {
                    conflict = Some(*lock);
                }
            }
        }
    }
    if op == Op::Query {
        return Ok(conflict);
    }
    if conflict.is_some() {
        let file = files[index].as_mut().ok_or(FsError::BadFd)?;
        if file.lock_cookie == 0 {
            file.lock_cookie = NEXT_COOKIE.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        *cookie = file.lock_cookie;
    } else {
        // A process can have locked parts of the file through another
        // descriptor. Gather its locks in the one used last.
        let mut own = Vec::new();
        for (i, other) in files.iter().enumerate() {
            let Some(other) = other else { continue };
            if (request.owner == 0 && i != index)
                || other.ofd_locks.iter().all(|lock| lock.owner != request.owner)
                || !same_file(file, other)
            {
                continue;
            }
            own.try_reserve(other.ofd_locks.len()).map_err(|_| FsError::NoSpace)?;
            own.extend(other.ofd_locks.iter().filter(|lock| lock.owner == request.owner));
        }
        replace(&mut own, request, op == Op::Unlock)?;
        let foreign = file.ofd_locks.len();
        own.try_reserve(foreign).map_err(|_| FsError::NoSpace)?;
        if request.owner != 0 {
            take_owned(files, index, request.owner);
        }
        let file = files[index].as_mut().ok_or(FsError::BadFd)?;
        own.extend(file.ofd_locks.iter().filter(|lock| lock.owner != request.owner));
        file.ofd_locks = own;
    }
    Ok(conflict)
}
