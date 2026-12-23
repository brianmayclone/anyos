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
            files.swap_remove(i);
        }
    }
}

pub(super) fn open(path: &str, flags: u64) -> Result<u32, i32> {
    open_as(path, flags, None)
}

pub(super) fn open_as(path: &str, flags: u64, alias: Option<String>) -> Result<u32, i32> {
    let path = linux_resolve_translated_path(path, flags & O_NOFOLLOW == 0, false)?;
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
            file,
        });
    }
    let Some(fd) = scheduler::current_fd_alloc(FdKind::LinuxPath { id }) else {
        path_decref(id);
        return Err(24); // EMFILE
    };
    if flags & 0o2000000 != 0 {
        scheduler::current_fd_set_cloexec(fd, true);
    }
    Ok(fd)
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
        files.push(Entry { id, refs: 1, path: String::from(path), linked: true, times, mode: None, file });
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
        Some(target) => fs::linux_copy_readlink_target(target, buf, size),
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
