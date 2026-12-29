//! Metadata-only Linux descriptors. Keep the final symlink itself alive across
//! unlink and dup without opening its target or granting a data descriptor.
use super::*;
use crate::fs::vfs::tmpfs;
use crate::{fs::fd_table::FdKind, sync::spinlock::Spinlock, task::scheduler};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, Ordering};

pub(super) const O_PATH: u64 = 0o10000000;
const O_DIRECTORY: u64 = 0o200000;
const O_NOFOLLOW: u64 = 0o400000;

struct Entry {
    id: u32,
    refs: usize,
    file: Arc<PathFile>,
    path: String,
    linked: bool,
    times: crate::fs::timestamps::FileTimes,
    mode: Option<u16>,
    /// Open identity for directories and files whose name is gone.
    held: Option<Held>,
}

/// A reference to an open file of the VFS.
struct Held(u32);

impl Drop for Held {
    fn drop(&mut self) {
        crate::fs::vfs::decref(self.0);
    }
}

enum PathStat {
    Vfs(crate::fs::vfs::StatResult),
    Socket(Arc<SocketNode>),
    Fifo(crate::ipc::anon_pipe::FifoInfo),
}

impl PathStat {
    fn is_dir(&self) -> bool {
        matches!(self, Self::Vfs(st) if !st.is_symlink && st.file_type == crate::fs::file::FileType::Directory)
    }
}

struct PathFile {
    ram: Option<tmpfs::Pin>,
    flags: u64,
    stat: PathStat,
    target: Option<String>,
    identity: (u64, u64),
    /// Name of a device bound to another place, whose node is not there.
    alias: Option<String>,
}

impl PathFile {
    fn is_regular(&self) -> bool {
        matches!(&self.stat, PathStat::Vfs(st)
            if !st.is_symlink && st.file_type == crate::fs::file::FileType::Regular)
    }
}

static NEXT: AtomicU32 = AtomicU32::new(1);
static FILES: Spinlock<Vec<Entry>> = Spinlock::new(Vec::new());

fn get(id: u32) -> Option<Arc<PathFile>> {
    FILES
        .lock()
        .iter()
        .find(|f| f.id == id)
        .map(|f| f.file.clone())
}

pub(crate) fn path_incref(id: u32) {
    try_path_incref(id);
}

pub(crate) fn try_path_incref(id: u32) -> bool {
    let mut table = FILES.lock();
    let Some(handle) = table.iter_mut().find(|h| h.id == id) else { return false; };
    let Some(next) = handle.refs.checked_add(1) else { return false; };
    handle.refs = next;
    true
}

pub(crate) fn path_decref(id: u32) {
    let mut files = FILES.lock();
    if let Some(i) = files.iter().position(|f| f.id == id) {
        files[i].refs -= 1;
        if files[i].refs == 0 {
            let last = files.swap_remove(i);
            // Closing a held file may write to the disk.
            drop(files);
            drop(last);
        }
    }
}

pub(super) fn open(path: &str, flags: u64) -> Result<u32, i32> {
    open_as(path, flags, None)
}

pub(super) fn open_as(path: &str, flags: u64, alias: Option<String>) -> Result<u32, i32> {
    let path = linux_resolve_translated_path(path, flags & O_NOFOLLOW == 0, false)?;
    let pin = if flags & O_DIRECTORY != 0 && alias.is_none() && tmpfs::native_path(&path) {
        crate::fs::vfs::file_bind::pin(path.clone()).ok()
    } else {
        None
    };
    let (stat, times) = match (socket::unix::node(&path), fifo::metadata(&path)) {
        (Some(node), _) => (PathStat::Socket(node), Default::default()),
        (None, Some(info)) => (PathStat::Fifo(info), Default::default()),
        (None, None) => {
            let st = crate::fs::vfs::lstat(&path).map_err(fs_errno)?;
            let times = st.times;
            (PathStat::Vfs(st), times)
        }
    };
    if flags & O_DIRECTORY != 0 && !stat.is_dir() {
        return Err(ENOTDIR);
    }
    let target = if matches!(&stat, PathStat::Vfs(st) if st.is_symlink) {
        let target = crate::fs::vfs::readlink(&path).map_err(fs_errno)?;
        Some(linux_strip_rootfs(&target))
    } else {
        None
    };
    // A directory used as the base of a later constrained lookup needs
    // an open identity. A path alone may name a replacement by then.
    let directory = if pin.is_some() && stat.is_dir() {
        hold_directory(&path).ok()
    } else {
        None
    };
    publish(path, flags, alias, stat, times, target, directory)
}

fn hold_directory(path: &str) -> Result<Held, i32> {
    use crate::fs::{file::FileFlags, vfs};
    if mounts::current().is_some() || !tmpfs::native_path(path)
        || crate::fs::exfat::has_alternate_spelling(path)
    {
        return Err(ENOSYS);
    }
    let flags = FileFlags { read: false, ..FileFlags::READ_ONLY };
    let held = Held(vfs::open_posix(path, flags, None).map_err(fs_errno)?);
    if !vfs::path_for_metadata(held.0, true, true).is_ok_and(|p| p == path) {
        return Err(ENOSYS);
    }
    Ok(held)
}

fn publish(
    path: String, flags: u64, alias: Option<String>, stat: PathStat,
    times: crate::fs::timestamps::FileTimes, target: Option<String>, held: Option<Held>,
) -> Result<u32, i32> {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = Arc::new(PathFile {
        ram: tmpfs::Pin::for_path(&path),
        identity: linux_stat_identity(&path),
        stat,
        target,
        flags: flags & (O_PATH | O_DIRECTORY | O_NOFOLLOW),
        alias,
    });
    {
        let mut files = FILES.lock();
        if files.len() >= 4096 || files.iter().any(|f| f.id == id) {
            return Err(23);
        } // ENFILE
        files.push(Entry {
            id,
            refs: 1,
            path,
            linked: true,
            times,
            mode: None,
            held,
            file,
        });
    }
    let fd_flags = crate::fs::fd_table::FdFlags { cloexec: flags & 0o2000000 != 0, nonblock: false };
    let Some(fd) = scheduler::current_fd_alloc_flags(FdKind::LinuxPath { id }, fd_flags) else {
        path_decref(id);
        return Err(24); // EMFILE
    };
    Ok(fd)
}

/// Keep the same open directory across lookup, even if another thread
/// closes its local descriptor. Pin the name only while resolving the child.
pub(super) fn child_directory(fd: u32, name: &str, flags: u64) -> Result<u32, i32> {
    use crate::fs::vfs;
    let kind = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind;
    let slot = match kind {
        FdKind::File { global_id } => global_id,
        FdKind::LinuxPath { id } => {
            let entries = FILES.lock();
            let entry = entries.iter().find(|f| f.id == id).ok_or(EBADF)?;
            if !entry.linked { return Err(ENOENT); }
            if !entry.file.stat.is_dir() { return Err(ENOTDIR); }
            entry.held.as_ref().ok_or(ENOSYS)?.0
        }
        _ => return Err(ENOTDIR),
    };
    if !vfs::try_incref(slot) { return Err(EBADF); }
    let _parent = Held(slot);
    if scheduler::current_fd_get(fd).map(|e| e.kind) != Some(kind) {
        return Err(EBADF);
    }
    let base = vfs::path_for_metadata(slot, true, true).map_err(fs_errno)?;
    let root = current_linux_rootfs();
    if root.is_empty() || !linux_path_under_rootfs(&root, &base) || mounts::current().is_some() {
        return Err(ENOSYS);
    }
    let mut path = linux_join_path(&base, "");
    let (start, name) = (path.len(), visible_to_native(&root, name));
    case_names::push(case_names::of(&root).as_deref(), &root, &mut path, &name, case_names::marked(&base));
    // Never another folder whose name differs in letter case. An error shows below.
    let _ = case_names::exactly(&mut path, start, &name);
    // The disk spelling alone cannot represent a redirected Linux folder.
    let visible = linux_strip_rootfs(&path);
    if linux_translate_absolute_path(&visible) != path || !tmpfs::native_path(&path) {
        return Err(ENOSYS);
    }
    if crate::task::confinement::hides(&visible) {
        return Err(EACCES);
    }
    let _pin = vfs::file_bind::pin(path.clone()).map_err(|_| EAGAIN)?;
    if !vfs::path_for_metadata(slot, true, true).is_ok_and(|p| p == base) {
        return Err(EAGAIN);
    }
    if let FdKind::LinuxPath { id } = kind {
        if attached_path(id, true)? != base { return Err(EAGAIN); }
    }
    let parent = vfs::lstat(&base).map_err(fs_errno)?;
    if parent.is_symlink || linux_check_access(&parent, 1) != 0 { return Err(EACCES); }
    let st = vfs::lstat(&path).map_err(fs_errno)?;
    let times = st.times;
    let stat = PathStat::Vfs(st);
    if !stat.is_dir() { return Err(ENOTDIR); }
    let child = hold_directory(&path)?;
    publish(path, flags, None, stat, times, None, Some(child))
}

/// Hold a symlink named by a native path for a WXE reparse-point handle.
/// No LXE root translation applies. Return the local descriptor.
pub(crate) fn open_symlink(path: &str, stat: crate::fs::vfs::StatResult) -> Option<u32> {
    let target = crate::fs::vfs::readlink(path).ok()?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let times = stat.times;
    let file = Arc::new(PathFile {
        ram: tmpfs::Pin::for_path(path),
        identity: linux_stat_identity(path),
        stat: PathStat::Vfs(stat),
        target: Some(target),
        flags: O_PATH | O_NOFOLLOW,
        alias: None,
    });
    {
        let mut files = FILES.lock();
        if files.len() >= 4096 || files.iter().any(|f| f.id == id) {
            return None;
        }
        files.push(Entry { id, refs: 1, path: String::from(path), linked: true, times, mode: None, held: None, file });
    }
    let fd = scheduler::current_fd_alloc(FdKind::LinuxPath { id });
    if fd.is_none() {
        path_decref(id);
    }
    fd
}

/// Metadata and raw target of a held symlink, or None for other objects.
pub(crate) fn symlink_info(id: u32) -> Option<(crate::fs::vfs::StatResult, String)> {
    let file = get(id)?;
    let PathStat::Vfs(stat) = &file.stat else { return None };
    Some((stat.clone(), file.target.clone()?))
}

pub(super) fn flags(id: u32) -> u64 {
    get(id).map_or_else(|| linux_err(EBADF), |f| f.flags)
}

pub(super) fn path(id: u32) -> Option<String> {
    FILES
        .lock()
        .iter()
        .find(|f| f.id == id)
        .map(|f| f.path.clone())
}

/// The name that /proc shows for the descriptor.
pub(super) fn shown(id: u32) -> Option<String> {
    get(id)?.alias.clone().or_else(|| path(id).map(|p| linux_strip_rootfs(&p)))
}

pub(super) fn attached_path(id: u32, directory: bool) -> Result<String, i32> {
    let files = FILES.lock();
    let f = files.iter().find(|f| f.id == id).ok_or(EBADF)?;
    if !f.linked {
        return Err(ENOENT);
    }
    if directory && !f.file.stat.is_dir() {
        return Err(ENOTDIR);
    }
    let path = f.path.clone();
    let file = f.file.clone();
    drop(files);
    if let PathStat::Fifo(info) = &file.stat {
        return fifo::metadata(&path).filter(|live| live.ino == info.ino)
            .map(|_| path).ok_or(ENOENT);
    }
    if let PathStat::Socket(node) = &file.stat {
        return socket::unix::node(&path)
            .filter(|visible| Arc::ptr_eq(visible, node))
            .map(|_| path)
            .ok_or(ENOENT);
    }
    match &file.ram {
        Some(pin) if !tmpfs::node(&path).is_some_and(|node| Arc::ptr_eq(pin, &node)) => {
            mounts::stacked_name(&path, pin).ok_or(ENOENT)
        }
        None if tmpfs::volume(&path).is_some() => Err(ENOENT),
        _ => Ok(path),
    }
}

/// Keep the originally opened socket pinned across UNIX connect. Reuse of
/// its filename cannot redirect an existing handle to a different listener.
pub(super) fn live_socket(id: u32) -> Result<Arc<SocketNode>, i32> {
    let file = get(id).ok_or(ENOENT)?;
    let PathStat::Socket(node) = &file.stat else { return Err(ECONNREFUSED) };
    attached_path(id, false)?;
    Ok(node.clone())
}

pub(super) fn fifo_info(id: u32) -> Option<crate::ipc::anon_pipe::FifoInfo> {
    match &get(id)?.stat {
        PathStat::Fifo(info) => Some(info.clone()),
        _ => None,
    }
}

/// Reopen only this named FIFO. A metadata descriptor must never act
/// as a reader, writer, or reference to a later object at the same name.
pub(super) fn reopen_fifo(id: u32, flags: u64) -> Option<u64> {
    let info = fifo_info(id)?;
    let result = fifo::reopen(&info, flags);
    if result as i64 >= 0 && inotify::active() {
        // A watch on a different file under the old path must not fire.
        if let Ok(path) = attached_path(id, false) {
            inotify::notify(&path, inotify::OPEN);
        }
    }
    Some(result)
}

pub(super) fn ram(id: u32) -> Option<(Arc<tmpfs::Node>, bool)> {
    get(id)?
        .ram
        .as_ref()
        .map(|pin| (Arc::clone(pin), pin.readonly()))
}

pub(super) fn directory(id: u32) -> Result<String, i32> {
    attached_path(id, true)
}

pub(super) fn update_times(path: &str, times: crate::fs::timestamps::FileTimes) {
    for f in FILES.lock().iter_mut() {
        if f.linked && f.path == path {
            f.times = times;
        }
    }
}

pub(super) fn update_mode(path: &str, mode: u16) {
    let identity = linux_stat_identity(path);
    for entry in FILES.lock().iter_mut() {
        if entry.linked
            && entry.file.ram.is_none()
            && entry.path == path
            && entry.file.identity == identity
        {
            entry.mode = Some(mode);
        }
    }
}

pub(super) fn chmod(id: u32, mode: u64) -> u64 {
    use crate::fs::vfs;
    let Some(file) = get(id) else {
        return linux_err(ENOENT);
    };
    if file.target.is_some() {
        return linux_err(EOPNOTSUPP);
    }
    let path = match attached_path(id, false) {
        Ok(path) if linux_path_under_rootfs(&current_linux_rootfs(), &path) => path,
        Ok(_) => return linux_err(EACCES),
        Err(errno) => return linux_err(errno),
    };
    if mounts::readonly(&path) {
        return linux_err(30);
    }
    if let Some(pin) = &file.ram {
        if pin.readonly() {
            return linux_err(30);
        }
        let bits = tmpfs::encode_mode(mode as u16, file.stat.is_dir());
        return pin.chmod(bits).map_or_else(linux_fs_err, |_| 0);
    }
    if let PathStat::Socket(node) = &file.stat {
        return node.chmod(mode as u32);
    }
    // Reserve the current disk name and its ancestors across validation
    // and mutation. Neither a replaced path nor a symlink is a valid alias.
    let backing = match mounts::private_mount(&path) {
        Some(tmpfs::Route::Disk { backing, .. }) => backing,
        None => path.clone(),
        _ => return linux_err(ENOENT),
    };
    let _guard = match vfs::file_bind::pin(backing) {
        Ok(pin) => pin,
        Err(err) => return linux_fs_err(err),
    };
    if attached_path(id, false).as_ref() != Ok(&path)
        || linux_stat_identity(&path) != file.identity
        || !vfs::lstat(&path).is_ok_and(|st| !st.is_symlink)
    {
        return linux_err(ENOENT);
    }
    fs::linux_change_mode(&path, mode)
}

/// Files that O_PATH handles still need when their name goes. The handles have
/// no open file of their own, so one is opened just before the change.
pub(super) struct Leaving(Vec<(u32, Held)>);

impl Leaving {
    pub(super) fn before(path: &str) -> Self {
        let dev = tmpfs::volume(path).map(|(vol, _)| vol.quota.dev);
        let handles: Vec<u32> = FILES.lock().iter()
            .filter(|f| f.linked && f.path == path && f.file.is_regular()
                && f.file.ram.as_ref().map(|pin| pin.quota.dev) == dev)
            .map(|f| f.id)
            .collect();
        Self(handles.into_iter().filter_map(|id| {
            crate::fs::vfs::open(path, crate::fs::file::FileFlags::READ_ONLY)
                .ok().map(|file| (id, Held(file)))
        }).collect())
    }

    /// The name is gone. Call it before `moved`. Without this call the files
    /// are closed again.
    pub(super) fn keep(self) {
        for (id, file) in self.0 {
            let mut files = FILES.lock();
            let unused = match files.iter_mut().find(|f| f.id == id) {
                Some(entry) => entry.held.replace(file),
                None => Some(file),
            };
            drop(files);
            drop(unused);
        }
    }
}

/// Open the regular file of a handle for execution. The caller owns the
/// returned reference. A new file at the old name is never used.
pub(super) fn open_image(id: u32) -> Result<u32, i32> {
    use crate::fs::vfs;
    let file = get(id).ok_or(EBADF)?;
    if file.target.is_some() {
        return Err(ELOOP);
    }
    if !file.is_regular() {
        return Err(EACCES);
    }
    for _ in 0..4 {
        {
            let files = FILES.lock();
            let entry = files.iter().find(|f| f.id == id).ok_or(EBADF)?;
            if !entry.linked {
                // The lock is a spinlock, so only the number is taken here.
                // The caller's descriptor keeps the entry and its file.
                let held = entry.held.as_ref().map(|held| held.0);
                drop(files);
                return held.filter(|&fd| vfs::try_incref(fd)).ok_or(ENOENT);
            }
        }
        let path = match attached_path(id, false) {
            Ok(path) => path,
            Err(ENOENT) => continue, // Removed in the meantime.
            Err(errno) => return Err(errno),
        };
        let fd = match vfs::open(&path, crate::fs::file::FileFlags::READ_ONLY) {
            Ok(fd) => fd,
            Err(vfs::FsError::NotFound) => continue,
            Err(error) => return Err(fs_errno(error)),
        };
        // A rename between both steps could have put another file there.
        if attached_path(id, false).as_ref() == Ok(&path) {
            return Ok(fd);
        }
        vfs::decref(fd);
    }
    Err(ENOENT)
}

/// Preserve fstat on detached O_PATH handles. An empty-path update must
/// never be redirected to a later file at the same name.
pub(super) fn moved(old: &str, new: Option<&str>) {
    if new == Some(old) {
        return;
    }
    let dev = tmpfs::volume(old).map(|(vol, _)| vol.quota.dev);
    for f in FILES.lock().iter_mut().filter(|f| f.linked) {
        if f.file.ram.as_ref().map(|pin| pin.quota.dev) != dev {
            continue;
        }
        if Some(f.path.as_str()) == new {
            f.linked = false;
        } else if f.path == old
            || f.path
                .strip_prefix(old)
                .is_some_and(|suffix| suffix.starts_with('/'))
        {
            if let Some(target) = new {
                f.path.replace_range(..old.len(), target);
            } else {
                f.linked = false;
            }
        }
    }
}

pub(super) fn readlink(fd: u32, buf: u64, size: u64) -> u64 {
    let Some(entry) = scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };
    let FdKind::LinuxPath { id } = entry.kind else {
        return linux_err(ENOENT);
    };
    let Some(f) = get(id) else {
        return linux_err(EBADF);
    };
    match &f.target {
        Some(target) => linux_copy_readlink_target(target, buf, size),
        None => linux_err(ENOENT),
    }
}

pub(super) fn stat(id: u32, ptr: u64, extended: bool) -> u64 {
    let (file, times, mode) = {
        let files = FILES.lock();
        let Some(entry) = files.iter().find(|entry| entry.id == id) else {
            return linux_err(EBADF);
        };
        (entry.file.clone(), entry.times, entry.mode)
    };
    let (dev, ino) = file.identity;
    if file.ram.as_ref().is_some_and(|pin| fs::tmpfs_stat(pin, ptr, extended)) { return 0; }
    let live = file.ram.as_ref().map(|pin| pin.stat());
    let times = live.as_ref().map_or(times, |st| st.times);
    let stat = match &file.stat {
        PathStat::Vfs(stat) => stat,
        PathStat::Fifo(info) => {
            fifo::stat(info.clone(), ptr, extended);
            return 0;
        }
        PathStat::Socket(node) => {
            let (ino, uid, gid, mode) = node.metadata();
            let write = if extended {
                write_linux_statx
            } else {
                write_linux_stat
            };
            write(ptr, 0, ino as u64, 5, 0, uid, gid, mode, times);
            return 0;
        }
    };
    let st = live.as_ref().unwrap_or(stat);
    let ty = if st.is_symlink {
        3
    } else {
        anyos_file_type(st.file_type)
    };
    let uid = visible_owner(st.uid);
    let size = file.target.as_ref().map_or(st.size, |s| s.len() as u64);
    let write = if extended {
        write_linux_statx
    } else {
        write_linux_stat
    };
    write(
        ptr,
        dev,
        ino,
        ty,
        size,
        uid,
        st.gid as u32,
        fs::linux_visible_mode(ty, mode.unwrap_or(st.mode) as u32),
        times,
    );
    0
}
