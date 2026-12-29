//! Ephemeral Linux FIFO names. A name holds no open pipe ends. Open file
//! descriptions own the transport, including across unlink and exec.
use super::*;
use crate::{
    fs::{
        fd_table::FdKind,
        vfs::{
            self,
            tmpfs::{Route, Volume},
        },
    },
    ipc::anon_pipe::{self, FifoError, FifoInfo},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{
    borrow::Cow,
    sync::{Arc, Weak},
};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const MAX_NAMES: usize = 256;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static NEXT_INO: AtomicU32 = AtomicU32::new(0x7000_0000);

pub(super) fn anonymous_info() -> Option<FifoInfo> {
    let ino = NEXT_INO.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |i| i.checked_add(1)).ok()?;
    Some(FifoInfo {
        ino,
        owner: Arc::new(Spinlock::new((current_linux_id(true), current_linux_id(false)))),
        mode: 0o600,
    })
}
static NAMES: Spinlock<Vec<Name>> = Spinlock::new(Vec::new());

struct Name {
    path: String,
    volume: Option<Weak<Volume>>,
    info: FifoInfo,
    pipe: u32,
}

struct Key<'a> {
    path: Cow<'a, str>,
    volume: Option<Weak<Volume>>,
}

impl<'a> Key<'a> {
    // Rebase through the caller's private mounts, with RAM names attached
    // to the actual volume rather than a reusable mount point.
    fn new(path: &'a str) -> Option<Self> {
        let (path, volume) = match mounts::private_mount(path) {
            Some(Route::Hidden) => return None,
            Some(Route::Ram(ram, local)) => (Cow::Owned(local), Some(Arc::downgrade(&ram))),
            Some(Route::Disk { backing: disk, .. }) => (Cow::Owned(disk), None),
            _ => (Cow::Borrowed(path), None),
        };
        Some(Self { path, volume })
    }

    fn same_volume(&self, n: &Name) -> bool {
        match (&self.volume, &n.volume) {
            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    fn matches(&self, n: &Name) -> bool {
        n.path == self.path && self.same_volume(n)
    }
}

fn lookup(path: &str) -> Option<Key<'_>> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    Key::new(path)
}

pub(super) fn metadata(path: &str) -> Option<FifoInfo> {
    let key = lookup(path)?;
    NAMES.lock().iter().find(|n| key.matches(n)).map(|n| n.info.clone())
}

/// Metadata is attached to the inode, including while unlinked. Acquire
/// the owner lock only after all scheduler and namespace lookups.
pub(super) fn chown(info: FifoInfo, uid: u32, gid: u32) -> u64 {
    use crate::task::{linux_identity::CAP_CHOWN, scheduler};
    if [uid, gid].iter().any(|&v| v != u32::MAX && v > u16::MAX as u32) {
        return linux_err(EINVAL);
    }
    let identity = scheduler::current_linux_identity();
    if identity.scope.is_some() { return linux_err(EPERM); }
    let caller = current_linux_id(true);
    let group = current_linux_id(false);
    let privileged = caller == 0 && identity.root_effective & CAP_CHOWN != 0;
    if !process::may_use_admin(&[uid], true) || !process::may_use_admin(&[gid], false) { return linux_err(EPERM); }
    let mut ids = info.owner.lock();
    let owner = if uid == u32::MAX { ids.0 } else { uid };
    let next_group = if gid == u32::MAX { ids.1 } else { gid };
    if !privileged && (caller != ids.0 || owner != caller || (next_group != ids.1 && next_group != group)) {
        return linux_err(EPERM);
    }
    *ids = (owner, next_group);
    0
}

/// FIFO names are held outside the backing VFS. Enumerate only direct
/// children of this mounted directory, using the same key as open/stat.
pub(super) fn children(path: &str) -> Vec<(String, u32)> {
    let Some(key) = lookup(path) else { return Vec::new(); };
    let parent = key.path.trim_end_matches('/');
    NAMES.lock().iter().filter_map(|n| {
        if !key.same_volume(n) { return None; }
        let name = n.path.strip_prefix(parent)?.strip_prefix('/')?;
        if name.is_empty() || name.contains('/') { return None; }
        Some((String::from(name), n.info.ino))
    }).collect()
}

/// Reserve conflicting names while the backing VFS does I/O. Never hold
/// the FIFO lock during a disk operation. A create reserves its name
/// before checking the parent, so a concurrent move cannot orphan it.
pub(super) struct Change {
    old: Key<'static>,
    new: Option<Key<'static>>,
}

static CHANGES: Spinlock<Vec<Weak<Change>>> = Spinlock::new(Vec::new());

impl Key<'_> {
    fn owned(path: &str) -> Result<Key<'static>, i32> {
        let key = Key::new(path).ok_or(ENOENT)?;
        Ok(Key { path: Cow::Owned(key.path.into_owned()), volume: key.volume })
    }

    fn same_mount(&self, other: &Key<'_>) -> bool {
        match (&self.volume, &other.volume) {
            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    fn overlaps(&self, other: &Key<'_>) -> bool {
        self.same_mount(other) && (linux_path_under_rootfs(&self.path, &other.path)
            || linux_path_under_rootfs(&other.path, &self.path))
    }
}

impl Change {
    fn touches(&self, key: &Key<'_>) -> bool {
        self.old.overlaps(key) || self.new.as_ref().is_some_and(|new| new.overlaps(key))
    }

    /// Changes of the same names take turns, as with the directory locks of
    /// Linux: replacing a file must not fail because another program replaces
    /// it too. A caller holds one change at most and never waits with it, so
    /// two of them cannot wait for each other. The limit is for a change whose
    /// thread was ended and never comes back.
    fn reserve(old: Key<'static>, new: Option<Key<'static>>) -> Result<Arc<Self>, i32> {
        use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
        const MOST_SECONDS: u64 = 30;
        let change = Arc::new(Self { old, new });
        let start = timer_current_ticks();
        loop {
            {
                let mut table = CHANGES.lock();
                table.retain(|c| c.strong_count() != 0);
                if !table.iter().filter_map(Weak::upgrade).any(|c| {
                    c.touches(&change.old) || change.new.as_ref().is_some_and(|p| c.touches(p))
                }) {
                    table.push(Arc::downgrade(&change));
                    return Ok(change);
                }
            }
            let now = timer_current_ticks();
            if now.wrapping_sub(start) as u64 >= MOST_SECONDS * timer_frequency_hz() as u64 {
                return Err(EBUSY);
            }
            scheduler::sleep_until(now.wrapping_add(1));
        }
    }

    pub(super) fn commit(&self) {
        let Some(new) = &self.new else { return; };
        for name in NAMES.lock().iter_mut() {
            if self.old.same_volume(name) && linux_path_under_rootfs(&self.old.path, &name.path) {
                name.path.replace_range(..self.old.path.len(), &new.path);
            }
        }
    }
}

pub(super) fn prepare_move(old: &str, new: &str) -> Result<Arc<Change>, i32> {
    let old = Key::owned(old)?;
    let new = Key::owned(new)?;
    if !old.same_mount(&new) { return Err(18); } // EXDEV
    let change = Change::reserve(old, Some(new))?;
    let new = change.new.as_ref().unwrap();
    // Only directories containing FIFOs move through the backing VFS.
    // Never replace a live named pipe or another nonempty directory.
    if NAMES.lock().iter().any(|n| change.old.matches(n)
        || (new.same_volume(n) && linux_path_under_rootfs(&new.path, &n.path))) {
        return Err(EBUSY);
    }
    Ok(change)
}

pub(super) fn busy(path: &str) -> bool {
    let Some(key) = lookup(path) else {
        return false;
    };
    NAMES
        .lock()
        .iter()
        .any(|n| key.same_volume(n) && linux_path_under_rootfs(&key.path, &n.path))
}

fn allowed(info: &FifoInfo, uid: u32, gid: u32, required: u32) -> bool {
    let (owner, group) = *info.owner.lock();
    let shift = if uid == owner {
        6
    } else if gid == group || crate::task::scheduler::linux_group_member(group).unwrap_or(false) {
        3
    } else {
        0
    };
    (info.mode >> shift) & required == required
        || crate::task::scheduler::linux_capable(crate::task::linux_identity::CAP_DAC_OVERRIDE)
}

pub(super) fn access(path: &str, mode: u64) -> Option<u64> {
    let info = metadata(path)?;
    let ok = allowed(
        &info,
        current_linux_id(true),
        current_linux_id(false),
        mode as u32,
    );
    Some(if ok { 0 } else { linux_err(EACCES) })
}

pub(super) fn stat(info: FifoInfo, ptr: u64, extended: bool) {
    let (uid, gid) = *info.owner.lock();
    if extended {
        write_linux_statx(
            ptr,
            0,
            info.ino as u64,
            4,
            0,
            uid,
            gid,
            info.mode,
            0,
        );
    } else {
        write_linux_stat(
            ptr,
            0,
            info.ino as u64,
            4,
            0,
            uid,
            gid,
            info.mode,
            0,
        );
    }
}

fn create(dirfd: i32, ptr: u64, mode: u64) -> Result<(), i32> {
    if mode & 0o170000 != 0o010000 {
        return Err(EOPNOTSUPP);
    }
    let raw = linux_translate_at_path(dirfd, ptr)?;
    let path = linux_resolve_translated_path(&raw, false, true)?;
    if mounts::readonly(&path) { return Err(30); }
    match vfs::lstat(&path) {
        Ok(_) => return Err(EEXIST),
        Err(vfs::FsError::NotFound) => (),
        Err(e) => return Err(fs_errno(e)),
    }
    if socket::unix::metadata(&path).is_some() {
        return Err(EEXIST);
    }
    let change = Change::reserve(Key::owned(&path)?, None)?;
    let key = &change.old;
    let parent = vfs::stat(&linux_parent_path(&path)).map_err(fs_errno)?;
    if parent.file_type != crate::fs::file::FileType::Directory {
        return Err(ENOTDIR);
    }
    if linux_check_access(&parent, 3) != 0 {
        return Err(EACCES);
    }
    vfs::foreign::create(&path).map_err(fs_errno)?;
    let uid = current_linux_id(true);
    let gid = current_linux_id(false);
    let mask = scheduler::current_linux_identity().umask();
    let _names = NameChange::creating(&[&raw, &path])?;
    let mut names = NAMES.lock();
    names.retain(|n| n.volume.as_ref().is_none_or(|v| v.strong_count() != 0));
    if names.iter().any(|n| key.matches(n)) {
        return Err(EEXIST);
    }
    if names.len() >= MAX_NAMES {
        return Err(28);
    } // ENOSPC
    let ino = NEXT_INO
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |i| i.checked_add(1))
        .map_err(|_| 28)?;
    let info = FifoInfo {
        ino,
        owner: Arc::new(Spinlock::new((uid, gid))),
        mode: (mode as u32 & 0o777) & !(mask as u32),
    };
    names.push(Name {
        path: String::from(key.path.as_ref()),
        volume: key.volume.clone(),
        info,
        pipe: 0,
    });
    ACTIVE.store(true, Ordering::Release);
    drop(names);
    linux_resolve_cache_invalidate_path(&path);
    if raw != path {
        linux_resolve_cache_invalidate_path(&raw);
    }
    inotify::notify(&path, inotify::CREATE);
    Ok(())
}

fn character_device(dirfd: i32, ptr: u64, mode: u64, dev: u32) -> Result<(), i32> {
    let identity = scheduler::current_linux_identity();
    if identity.scope.is_some() || current_linux_id(true) != 0
        || identity.root_effective & crate::task::linux_identity::CAP_MKNOD == 0
    {
        return Err(EPERM);
    }
    if !matches!(dev, 0x103 | 0x105 | 0x107 | 0x108 | 0x109 | 0x500) {
        return Err(EOPNOTSUPP);
    }
    let raw = linux_translate_at_path(dirfd, ptr)?;
    let path = linux_resolve_translated_path(&raw, false, true)?;
    if mounts::readonly(&path) { return Err(30); }
    let (volume, rel) = vfs::tmpfs::volume(&path).ok_or(EOPNOTSUPP)?;
    if !volume.quota.char_devices { return Err(EPERM); }
    if socket::unix::metadata(&path).is_some() || metadata(&path).is_some() { return Err(EEXIST); }
    let _names = NameChange::creating(&[&path])?;
    volume.mknod(&rel, &path, mode as u16 & 0o777 & !identity.umask(), dev).map_err(fs_errno)?;
    linux_resolve_cache_invalidate_path(&path);
    inotify::notify(&path, inotify::CREATE);
    Ok(())
}

pub(super) fn mknodat(dirfd: i32, ptr: u64, mode: u64, dev: u64) -> u64 {
    let kind = mode & 0o170000;
    if matches!(kind, 0o020000 | 0o060000) {
        let dev = dev as u32;
        let major = (dev >> 8) & 0xfff;
        let minor = (dev & 255) | ((dev >> 12) & 0xfff00);
        if !devices::allowed(kind == 0o060000, major, minor, 4) {
            return linux_err(EPERM);
        }
        if kind == 0o020000 {
            return character_device(dirfd, ptr, mode, dev).map_or_else(linux_err, |_| 0);
        }
    }
    create(dirfd, ptr, mode).map_or_else(linux_err, |_| 0)
}

pub(super) fn unlink(path: &str, directory: bool) -> Option<u64> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    let resolved = linux_resolve_translated_path(path, false, false).ok()?;
    let key = lookup(&resolved)?;
    let uid = current_linux_id(true);
    let mut names = NAMES.lock();
    let i = names.iter().position(|n| key.matches(n))?;
    if directory {
        return Some(linux_err(ENOTDIR));
    }
    if uid != 0 && uid != names[i].info.owner.lock().0 {
        return Some(linux_err(EPERM));
    }
    names.swap_remove(i);
    ACTIVE.store(!names.is_empty(), Ordering::Release);
    drop(names);
    linux_resolve_cache_invalidate_path(path);
    if path != resolved {
        linux_resolve_cache_invalidate_path(&resolved);
    }
    inotify::notify(&resolved, inotify::DELETE);
    Some(0)
}

pub(super) fn open(path: &str, flags: u64) -> Option<u64> {
    let key = lookup(path)?;
    open_inner(Some(path), flags, |n| key.matches(n))
}

/// An inherited O_PATH handle may still refer to a FIFO outside the
/// caller's new mount tree. Do not resolve the old path or grant access
/// to its parent. Require the exact live inode and its shared ownership
/// record, then check current credentials like an ordinary FIFO open.
pub(super) fn reopen(info: &FifoInfo, flags: u64) -> u64 {
    open_inner(None, flags, |n| {
        n.info.ino == info.ino && Arc::ptr_eq(&n.info.owner, &info.owner)
            && n.volume.as_ref().is_none_or(|v| v.strong_count() != 0)
    }).unwrap_or_else(|| linux_err(ENOENT))
}

fn open_inner(path: Option<&str>, flags: u64, matches: impl Fn(&Name) -> bool) -> Option<u64> {
    let uid = current_linux_id(true);
    let gid = current_linux_id(false);
    let mut names = NAMES.lock();
    let name = names.iter_mut().find(|n| matches(n))?;
    if flags & 0o300 == 0o300 {
        return Some(linux_err(EEXIST));
    } // O_CREAT|O_EXCL
    if flags & 0o200000 != 0 {
        return Some(linux_err(ENOTDIR));
    }
    let (read, write, required) = match flags & 3 {
        0 => (true, false, 4),
        1 => (false, true, 2),
        2 => (true, true, 6),
        _ => return Some(linux_err(EOPNOTSUPP)),
    };
    if !allowed(&name.info, uid, gid, required) {
        return Some(linux_err(EACCES));
    }
    let nonblock = flags & 0o4000 != 0;
    let (pipe_id, wait) = match anon_pipe::open_fifo(name.pipe, name.info.clone(), read, write, nonblock) {
        Ok(opened) => opened,
        Err(FifoError::NoReader) => return Some(linux_err(6)), // ENXIO
        Err(FifoError::Full) => return Some(linux_err(23)),    // ENFILE
    };
    name.pipe = pipe_id;
    drop(names);
    let kind = if read && write {
        FdKind::PipeReadWrite { pipe_id }
    } else if read {
        FdKind::PipeRead { pipe_id }
    } else {
        FdKind::PipeWrite { pipe_id }
    };
    let Some(fd) = scheduler::current_fd_alloc(kind) else {
        if read {
            anon_pipe::decref_read(pipe_id);
        }
        if write {
            anon_pipe::decref_write(pipe_id);
        }
        return Some(linux_err(24)); // EMFILE
    };
    if flags & 0o2000000 != 0 {
        scheduler::current_fd_set_cloexec(fd, true);
    }
    if nonblock {
        scheduler::current_fd_set_nonblock(fd, true);
    }
    if let Some(epoch) = wait {
        if !anon_pipe::wait_fifo_peer(pipe_id, read, epoch) {
            handlers::sys_close(fd);
            return Some(linux_err(ERESTARTSYS));
        }
    }
    if let Some(path) = path { inotify::notify(path, inotify::OPEN); }
    Some(fd as u64)
}
