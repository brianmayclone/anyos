//! Network folders.
//!
//! Each has its own lock, and nobody waits for a server while holding the
//! lock of the VFS. A slow server only stops who asks it.
use super::*;
use crate::fs::smbfs::{Access, Node, Turn};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU32, Ordering};

pub(super) const ID: u32 = 5;

/// How long the free space may be known, in milliseconds
const SPACE_MS: u64 = 5000;

pub(super) struct Share {
    turn: Arc<Turn>,
    /// The only user who may see it
    owner: Option<u16>,
    /// Only with the turn
    client: UnsafeCell<SmbFs>,
    /// When it was asked, size and free space in bytes
    space: Mutex<Option<(u32, u64, u64)>>,
}

// SAFETY: `client` is only reached through `Using`, which has the turn.
unsafe impl Send for Share {}
unsafe impl Sync for Share {}

pub(super) type Drive = Arc<Share>;

/// The connection while it is one's turn
struct Using<'a>(&'a Share);

impl core::ops::Deref for Using<'_> {
    type Target = SmbFs;
    fn deref(&self) -> &SmbFs {
        unsafe { &*self.0.client.get() }
    }
}

impl core::ops::DerefMut for Using<'_> {
    fn deref_mut(&mut self) -> &mut SmbFs {
        unsafe { &mut *self.0.client.get() }
    }
}

impl Drop for Using<'_> {
    fn drop(&mut self) {
        self.0.turn.give();
    }
}

impl Share {
    fn using(&self) -> Using<'_> {
        let ended = self.turn.take();
        let mut client = Using(self);
        if ended {
            client.taken_over();
        }
        client
    }

    pub(super) fn visible_to(&self, uid: u16) -> bool {
        self.owner.is_none_or(|owner| owner == uid)
    }
}

/// Keeps a connection as it is while threads are ended, see `calm`.
pub(super) struct Still(Drive);

impl Still {
    pub(super) fn try_new(drive: &Drive) -> Option<Self> {
        drive.turn.try_stop().then(|| Self(drive.clone()))
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        self.0.turn.resume();
    }
}

pub(super) fn owner(drive: &Drive) -> Option<u32> {
    drive.turn.owner()
}

/// Most systems have no such volume. Then a file costs nothing here.
static MOUNTED: AtomicU32 = AtomicU32::new(0);

pub(super) fn mount(path: &str, mut client: SmbFs) -> Result<(), FsError> {
    let owner = client.owner();
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    if state.mount_points.iter().any(|mp| on_volume(&mp.path, path)) {
        drop(vfs);
        client.disconnect();
        return Err(FsError::AlreadyExists);
    }
    state.mount_points.push(MountPoint {
        path: path.into(),
        fs_type: FsType::Smb,
        device_id: 0,
        owner: owner.unwrap_or(0),
        way: Vec::new(),
    });
    let share = Share { turn: client.turn(), owner, client: UnsafeCell::new(client), space: Mutex::new(None) };
    state.shares.push((path.into(), Arc::new(share)));
    MOUNTED.store(state.shares.len() as u32, Ordering::Release);
    Ok(())
}

/// Take the share out of the list. The caller ends the connection with
/// `disconnect`, without the lock of the VFS.
pub(super) fn forget(state: &mut VfsState, mount: &str) -> Option<Drive> {
    let index = state.shares.iter().position(|(at, _)| at == mount)?;
    let (_, drive) = state.shares.remove(index);
    MOUNTED.store(state.shares.len() as u32, Ordering::Release);
    Some(drive)
}

pub(super) fn disconnect(drive: Drive) {
    drive.using().disconnect();
}

fn find(state: &VfsState, mount: &str) -> Option<Drive> {
    state.shares.iter().find(|(at, _)| at == mount).map(|(_, drive)| drive.clone())
}

/// The share of a path and the path on it
pub(super) fn volume(path: &str) -> Option<(Drive, &str)> {
    if MOUNTED.load(Ordering::Acquire) == 0 {
        return None;
    }
    let vfs = vfs_lock();
    let state = vfs.as_ref()?;
    let (mount, rest, kind) = enter_submount(path, &state.mount_points)?;
    if kind != FsType::Smb { return None; }
    Some((find(state, mount)?, rest))
}

/// An open file on a share
struct Open {
    drive: Drive,
    number: u32,
    flags: FileFlags,
}

/// Look at an open file, or change it.
fn slot<T>(id: FileDescriptor, look: impl FnOnce(&mut OpenFile) -> T) -> Result<T, FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    state.open_files.get_mut(id as usize).and_then(Option::as_mut).map(look).ok_or(FsError::BadFd)
}

/// `None` if the file is not on a share
fn opened(id: FileDescriptor) -> Option<Result<Open, FsError>> {
    if MOUNTED.load(Ordering::Acquire) == 0 {
        return None;
    }
    let vfs = vfs_lock();
    let state = vfs.as_ref()?;
    let file = state.open_files.get(id as usize)?.as_ref()?;
    if file.fs_id != ID { return None; }
    Some(of(state, file))
}

fn of(state: &VfsState, file: &OpenFile) -> Result<Open, FsError> {
    let (mount, _, _) = find_submount(&file.path, &state.mount_points).ok_or(FsError::IoError)?;
    if file.file_type == FileType::Directory {
        return Err(FsError::IsADirectory);
    }
    let drive = find(state, mount).ok_or(FsError::IoError)?;
    Ok(Open { drive, number: file.inode, flags: file.flags })
}

/// The server decides who may do what. It does not tell in advance.
const MODE: u16 = 0xFFF;

fn kind_of(node: &Node) -> FileType {
    if node.directory { FileType::Directory } else { FileType::Regular }
}

pub(super) fn open(drive: &Drive, path: &str, rest: &str, flags: FileFlags) -> Result<FileDescriptor, FsError> {
    let access = Access { read: flags.read, write: flags.write, create: flags.create, truncate: flags.truncate };
    let (number, node) = drive.using().open(rest, access)?;
    let slot = insert_detached_open(DetachedOpenResult {
        owner: None,
        dos_attrs: node.dos,
        swap_reservation: 0,
        mode: MODE,
        times: node.modified.into(),
        path: path.into(),
        file_type: kind_of(&node),
        flags,
        size: node.size,
        fs_id: ID,
        inode: number,
        parent_cluster: 0,
    });
    if slot.is_err() && number != 0 {
        let _ = drive.using().close(number);
    }
    slot
}

/// What has to be closed on the server with the last descriptor
pub(super) struct Closing(Open);

pub(super) fn closing(state: &VfsState, file: &OpenFile) -> Option<Closing> {
    if file.fs_id != ID { return None; }
    of(state, file).ok().map(Closing)
}

/// Returns what has gone wrong with the file since the last call.
pub(super) fn close(closing: Closing) -> Result<(), FsError> {
    closing.0.drive.using().close(closing.0.number)
}

/// Read at `offset`, or at the position of the file and move that.
pub(super) fn read(id: FileDescriptor, offset: Option<u64>, buf: &mut [u8]) -> Option<Result<usize, FsError>> {
    Some(opened(id)?.and_then(|file| {
        // The turn also keeps two threads from using the same position.
        let mut client = file.drive.using();
        let at = match offset {
            Some(offset) => offset,
            None => slot(id, |file| file.position)?,
        };
        let n = client.read(file.number, at, buf)?;
        slot(id, |file| moved(file, offset, at, n))?;
        Ok(n)
    }))
}

pub(super) fn write(id: FileDescriptor, offset: Option<u64>, buf: &[u8]) -> Option<Result<usize, FsError>> {
    Some(opened(id)?.and_then(|file| {
        if !file.flags.write { return Err(FsError::PermissionDenied); }
        protected::descriptor(id)?;
        let mut client = file.drive.using();
        let at = match offset {
            Some(offset) => offset,
            // Others may have written meanwhile, also on another computer.
            None if file.flags.append => client.size(file.number)?,
            None => slot(id, |file| file.position)?,
        };
        let n = client.write(file.number, at, buf)?;
        slot(id, |file| moved(file, offset, at, n))?;
        Ok(n)
    }))
}

fn moved(file: &mut OpenFile, offset: Option<u64>, at: u64, n: usize) {
    let end = at + n as u64;
    if offset.is_none() { file.position = end; }
    if n > 0 { file.size = file.size.max(end); }
}

pub(super) fn flush(id: FileDescriptor) -> Option<Result<(), FsError>> {
    Some(opened(id)?.and_then(|file| file.drive.using().flush(file.number)))
}

pub(super) fn stat(drive: &Drive, rest: &str) -> Result<StatResult, FsError> {
    let node = drive.using().stat(rest)?;
    Ok(StatResult {
        dos_attrs: node.dos,
        file_type: kind_of(&node),
        size: if node.directory { 0 } else { node.size },
        is_symlink: false,
        uid: 0,
        gid: 0,
        mode: MODE,
        times: node.modified.into(),
    })
}

pub(super) fn read_dir(drive: &Drive, rest: &str) -> Result<Vec<DirEntry>, FsError> {
    let mut entries = drive.using().read_dir(rest)?;
    for entry in &mut entries {
        entry.mode = MODE;
    }
    Ok(entries)
}

pub(super) fn read_all(drive: &Drive, rest: &str) -> Result<Vec<u8>, FsError> {
    drive.using().read_all(rest)
}

pub(super) fn mkdir(drive: &Drive, rest: &str) -> Result<(), FsError> {
    drive.using().mkdir(rest)
}

pub(super) fn delete(drive: &Drive, rest: &str) -> Result<(), FsError> {
    drive.using().delete(rest)
}

pub(super) fn truncate(drive: &Drive, path: &str, rest: &str, size: u64) -> Result<(), FsError> {
    drive.using().truncate(rest, size)?;
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    for file in state.open_files.iter_mut().flatten() {
        if file.fs_id == ID && file.path == path {
            file.size = size;
        }
    }
    Ok(())
}

/// `None` if neither path is on a share. A file can only be moved within one,
/// programs copy it if they get `NotSupported`.
pub(super) fn rename(old: &str, new: &str) -> Option<Result<(), FsError>> {
    let (from, to) = match (volume(old), volume(new)) {
        (None, None) => return None,
        (Some(from), Some(to)) if Arc::ptr_eq(&from.0, &to.0) => (from, to),
        _ => return Some(Err(FsError::NotSupported)),
    };
    let result = from.0.using().rename(from.1, to.1);
    Some(result.map(|()| {
        if let Some(state) = vfs_lock().as_mut() {
            for file in state.open_files.iter_mut().flatten().filter(|file| file.fs_id == ID) {
                if on_volume(&file.path, old) {
                    file.path = alloc::format!("{new}{}", &file.path[old.len()..]);
                }
            }
        }
    }))
}

/// The last known space if the server is busy or gone
pub(super) fn space(drive: &Drive) -> Option<StatFs> {
    if !drive.visible_to(crate::task::scheduler::current_thread_uid()) {
        return None;
    }
    let now = crate::arch::hal::timer_current_ticks();
    let fresh = (SPACE_MS * crate::arch::hal::timer_frequency_hz() / 1000) as u32;
    let known = drive.space.lock().is_some_and(|(since, ..)| now.wrapping_sub(since) <= fresh);
    if !known && drive.turn.try_take() {
        let found = Using(drive).space();
        if let Ok((total, free)) = found {
            *drive.space.lock() = Some((now, total, free));
        }
    }
    let (_, total_bytes, free_bytes) = (*drive.space.lock())?;
    Some(StatFs { total_bytes, free_bytes, used_bytes: total_bytes.saturating_sub(free_bytes) })
}
