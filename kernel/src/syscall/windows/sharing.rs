//! Windows sharing policy belongs to WXE, not to the underlying POSIX file.
//! Reserve access before opening or truncating a file. Never hold the process
//! table lock across VFS operations, user copies or scheduler calls.
use super::*;
use crate::sync::mutex::Mutex;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
#[path = "sharing_ranges.rs"]
pub(super) mod ranges;

/// Serialize position changes on a Windows open file description.
/// This is a sleeping lock, acquired only after releasing WXE_PROCESSES.
pub(super) struct FileIo {
    pub(super) position: Arc<Mutex<()>>,
    pub(super) overlapped: bool,
    completion: Mutex<Option<[u64; 2]>>,
    list_directory: bool,
    pub(super) can_read: bool,
    pub(super) can_write: bool,
    pub(super) write_attributes: bool,
    range_count: Arc<AtomicUsize>,
    /// The open file description of the VFS.
    description: Option<u32>,
}

pub(super) fn io(fd: u32) -> Option<Arc<FileIo>> {
    let pd = current_process_pd()?;
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd)?;
    let file = process
        .open_files
        .iter()
        .flatten()
        .find(|f| f.fd == Some(fd) || f.aliases.contains(&fd))?;
    file.io.clone()
}

/// The runtime owns the port queue. Keep only the opaque port and key here,
/// alongside the open file description, so numeric descriptor reuse cannot
/// inherit another file's completion destination. Duplicates share the binding.
pub(super) fn completion(handle: u64, op: u64, ptr: u64) -> Result<(), u32> {
    let fd = u32::try_from(handle).map_err(|_| 50u32)?;
    let pipe = named_pipe::lookup(handle).filter(|e| e.overlapped);
    let file = || io(fd).filter(|s| s.overlapped).ok_or(50u32);
    match op {
        3 => {
            let port = read_user_u64(ptr).filter(|&p| p != 0).ok_or(87u32)?;
            let key = ptr.checked_add(8).and_then(read_user_u64).ok_or(998u32)?;
            if let Some(end) = pipe {
                return handles::pipe_completion(&end, Some([port, key])).map(|_| ());
            }
            let file = file()?;
            let mut slot = file.completion.lock();
            if slot.is_some() {
                return Err(87);
            }
            *slot = Some([port, key]);
        }
        4 => {
            let [port, key] = if let Some(end) = pipe {
                handles::pipe_completion(&end, None)?
            } else {
                (*file()?.completion.lock()).ok_or(1168u32)?
            };
            let out = ptr.checked_add(8).ok_or(998u32)?;
            if !write_user_u64(ptr, port) || !write_user_u64(out, key) {
                return Err(998);
            }
        }
        5 => {
            // A folder may also be watched by a call that blocks.
            let file = io(fd).ok_or(6u32)?;
            if !file.list_directory || !super::super::syscall_capability_allowed(super::super::SYS_READDIR) {
                return Err(5);
            }
            let id = files::regular_file(fd).ok_or(6u32)?;
            if !matches!(crate::fs::vfs::fstat_with_dos(id), Ok((crate::fs::file::FileType::Directory, ..))) {
                return Err(267);
            }
            let path = crate::fs::vfs::get_fd_path(id).map_err(|_| 6u32)?;
            if !io(fd).is_some_and(|f| Arc::ptr_eq(&file, &f)) {
                return Err(6);
            }
            let units = path.encode_utf16().count();
            if units == 0 || units >= 512 {
                return Err(206);
            }
            if crt::write_user_wide(ptr, &path, 512) != units {
                return Err(998);
            }
        }
        _ => return Err(87),
    }
    Ok(())
}

pub(super) const VIOLATION: u32 = 0xc000_0043;
const READ: u32 = 1;
const WRITE: u32 = 2;
const DELETE: u32 = 4;
const ALL: u32 = READ | WRITE | DELETE;

pub(super) struct Open {
    path: String,
    access: u32,
    // The rights of the handle as NtQueryObject reports them.
    granted: u32,
    write_attributes: bool,
    /// Who wants the name to go with the last handle
    delete_pending: Option<doomed::Who>,
    share: u32,
    fd: Option<u32>,
    aliases: Vec<u32>,
    // Copies with fewer rights than the handle they were made from.
    reduced: Vec<(u32, u32)>,
    io: Option<Arc<FileIo>>,
    ranges: Vec<ranges::Range>,
    range_count: Arc<AtomicUsize>,
}

/// Lets the ordinary read and write skip the process table.
static REDUCED: AtomicUsize = AtomicUsize::new(0);

impl Open {
    fn doomed(&self) -> Option<doomed::Name> {
        self.delete_pending.map(|who| doomed::Name { path: self.path.clone(), who })
    }

    /// The handles of the program to this open file.
    pub(super) fn descriptors(&self) -> impl Iterator<Item = u32> + '_ {
        self.fd.into_iter().chain(self.aliases.iter().copied())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        if !self.reduced.is_empty() {
            REDUCED.fetch_sub(self.reduced.len(), Ordering::Release);
        }
        if !self.ranges.is_empty() {
            self.range_count.fetch_sub(self.ranges.len(), Ordering::Release);
        }
    }
}

impl Open {
    fn rights(&self, fd: u32) -> u32 {
        self.reduced.iter().find(|&&(n, _)| n == fd).map_or(self.granted, |&(_, rights)| rights)
    }
}

/// Whether DuplicateHandle left this copy without any of these rights.
pub(super) fn withheld(fd: u32, any: u32) -> bool {
    REDUCED.load(Ordering::Acquire) != 0
        && with_open(fd, |file| Ok(file.rights(fd) != file.granted && file.rights(fd) & any == 0)).unwrap_or(false)
}

impl FileIo {
    pub(super) fn has_ranges(&self) -> bool {
        self.range_count.load(Ordering::Acquire) != 0
    }
}

/// Pending and closing entries remain visible to competing open requests.
/// Slots are stable until release, even if a different descriptor is reused.
pub(super) struct Reservation {
    pd: u64,
    slot: usize,
}

/// How a request meets the other entries of the same file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meeting {
    Free,
    /// Only entries that have no handle yet, or no longer, are in the way.
    Undecided,
    Refused,
}

/// Whether two sharing modes exclude each other. A handle for attributes only
/// takes no part in sharing.
fn excludes(access: u32, share: u32, other_access: u32, other_share: u32) -> bool {
    access != 0 && other_access != 0 && (other_access & !share != 0 || access & !other_share != 0)
}

fn meeting(access: u32, share: u32, others: impl Iterator<Item = (u32, u32, bool)>) -> Meeting {
    let mut result = Meeting::Free;
    for (other_access, other_share, open) in others {
        if excludes(access, share, other_access, other_share) {
            if open {
                return Meeting::Refused;
            }
            result = Meeting::Undecided;
        }
    }
    result
}

/// How long a request waits for one that is not decided yet. A caller that
/// already holds a reservation could meet another one that waits for it, so
/// it gives up early.
const PATIENCE_MS: u32 = 5000;
const PATIENCE_HOLDING_MS: u32 = 200;

/// Whether a request names only sharing modes that exist.
pub(super) fn valid(share: u32) -> bool {
    share & !ALL == 0
}

impl Reservation {
    /// An open that fails has never existed for others. So a request that
    /// meets one without a handle waits until that one is decided.
    pub(super) fn acquire(path: &str, desired: u64, share: u32) -> Result<Self, u32> {
        Self::acquire_within(path, desired, share, PATIENCE_MS)
    }

    fn acquire_within(path: &str, desired: u64, share: u32, patience: u32) -> Result<Self, u32> {
        let start = crate::syscall::handlers::sys_uptime_ms();
        loop {
            match Self::try_acquire(path, desired, share)? {
                Some(reservation) => return Ok(reservation),
                // A program that is being ended does not wait for the rest.
                None if crate::syscall::handlers::sys_uptime_ms().wrapping_sub(start) >= patience
                    || crate::task::scheduler::user_retirement_requested() => return Err(VIOLATION),
                None => drop(crate::syscall::handlers::sys_sleep(1)),
            }
        }
    }

    /// None if only undecided requests are in the way.
    fn try_acquire(path: &str, desired: u64, share: u32) -> Result<Option<Self>, u32> {
        if !valid(share) {
            return Err(STATUS_INVALID_PARAMETER);
        }
        let mut access = 0;
        // MAXIMUM_ALLOWED may always read.
        if desired & (0x8000_0000 | 0x0200_0000 | 1 | 0x20) != 0 {
            access |= READ;
        }
        if desired & (GENERIC_WRITE | FILE_WRITE_DATA | FILE_APPEND_DATA) != 0 {
            access |= WRITE;
        }
        if desired & 0x10000 != 0 {
            access |= DELETE;
        }
        if desired & 0x1000_0000 != 0 {
            access = ALL;
        }
        let pd = current_process_pd().ok_or(STATUS_INVALID_HANDLE)?;
        let mut entry = Open {
            path: path.to_string(),
            access,
            granted: granted(desired as u32),
            // FILE_WRITE_ATTRIBUTES is independent of permission to write data.
            write_attributes: desired & (GENERIC_WRITE | 0x1000_0000 | 0x100) != 0,
            delete_pending: None,
            share,
            fd: None,
            aliases: Vec::new(),
            reduced: Vec::new(),
            io: None,
            ranges: Vec::new(),
            range_count: Arc::new(AtomicUsize::new(0)),
        };
        let mut table = WXE_PROCESSES.lock();
        for other in table.iter().flat_map(|p| p.open_files.iter().flatten()) {
            if !other.path.eq_ignore_ascii_case(path) {
                continue;
            }
            entry.range_count = other.range_count.clone();
        }
        let same = table.iter().flat_map(|p| p.open_files.iter().flatten())
            .filter(|other| other.path.eq_ignore_ascii_case(path))
            .map(|other| (other.access, other.share, other.fd.is_some()));
        match meeting(access, share, same) {
            Meeting::Free => {}
            Meeting::Undecided => return Ok(None),
            Meeting::Refused => return Err(VIOLATION),
        }
        let files = &mut table
            .iter_mut()
            .find(|p| p.pd == pd)
            .ok_or(STATUS_INVALID_HANDLE)?
            .open_files;
        let slot = files
            .iter()
            .position(Option::is_none)
            .unwrap_or(files.len());
        if slot == files.len() {
            files.try_reserve(1).map_err(|_| STATUS_NO_MEMORY)?;
            files.push(None);
        }
        files[slot] = Some(entry);
        Ok(Some(Self { pd, slot }))
    }

    pub(super) fn deletion(path: &str) -> Result<Self, u32> {
        Self::acquire(path, 0x10000, ALL).map_err(|e| if e == VIOLATION { 32 } else { 8 })
    }

    /// The same for a caller that holds the reservation of another name.
    pub(super) fn further_deletion(path: &str) -> Result<Self, u32> {
        Self::acquire_within(path, 0x10000, ALL, PATIENCE_HOLDING_MS)
            .map_err(|e| if e == VIOLATION { 32 } else { 8 })
    }

    pub(super) fn attach(mut self, fd: u32, overlapped: bool) -> Result<u64, u32> {
        let description = super::files::regular_file(fd);
        let mut table = WXE_PROCESSES.lock();
        let process = table
            .iter_mut()
            .find(|p| p.pd == self.pd)
            .ok_or(STATUS_INVALID_HANDLE)?;
        let file = process
            .open_files
            .get_mut(self.slot)
            .and_then(Option::as_mut)
            .ok_or(STATUS_INVALID_HANDLE)?;
        file.fd = Some(fd);
        file.io = Some(Arc::new(FileIo {
            position: Arc::new(Mutex::new(())),
            completion: Mutex::new(None),
            list_directory: file.access & READ != 0,
            overlapped,
            can_read: file.access & READ != 0,
            can_write: file.access & WRITE != 0,
            write_attributes: file.write_attributes,
            range_count: file.range_count.clone(),
            description,
        }));
        self.slot = usize::MAX;
        Ok(fd as u64)
    }

    fn closing(fd: u32) -> Option<Self> {
        let pd = current_process_pd()?;
        let mut table = WXE_PROCESSES.lock();
        let files = &mut table.iter_mut().find(|p| p.pd == pd)?.open_files;
        let slot = files.iter().position(|f| {
            f.as_ref().is_some_and(|f| f.fd == Some(fd) || f.aliases.contains(&fd))
        })?;
        let file = files[slot].as_mut()?;
        if let Some(i) = file.reduced.iter().position(|&(n, _)| n == fd) {
            file.reduced.swap_remove(i);
            REDUCED.fetch_sub(1, Ordering::Release);
        }
        if let Some(i) = file.aliases.iter().position(|&n| n == fd) {
            file.aliases.swap_remove(i);
            return None;
        }
        file.fd = file.aliases.pop();
        if file.fd.is_some() {
            return None;
        }
        Some(Self { pd, slot })
    }

    /// The name to remove together with the last handle.
    fn doomed(&self) -> Option<doomed::Name> {
        let table = WXE_PROCESSES.lock();
        let file = table.iter().find(|p| p.pd == self.pd)?.open_files.get(self.slot)?.as_ref()?;
        file.doomed()
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if self.slot == usize::MAX {
            return;
        }
        let mut table = WXE_PROCESSES.lock();
        if let Some(slot) = table
            .iter_mut()
            .find(|p| p.pd == self.pd)
            .and_then(|p| p.open_files.get_mut(self.slot))
        {
            *slot = None;
        }
    }
}

/// Duplicate only a registered local file, retaining both the native open
/// description and WXE's I/O serialization. Never acquire a new share grant.
pub(super) fn duplicable(fd: u32) -> bool {
    // A file inherited from the parent has no sharing record in this process.
    // Its description is shared all the same, so a copy is as good as a pipe's.
    use crate::fs::fd_table::FdKind::{File, PipeRead, PipeWrite, PtySlave, Tty};
    io(fd).is_some() || crate::task::scheduler::current_fd_get(fd)
        .is_some_and(|entry| matches!(entry.kind, File { .. } | PipeRead { .. } | PipeWrite { .. }
            | PtySlave { .. } | Tty))
}

pub(super) fn duplicate_file(fd: u32, inherit: bool, desired: Option<u32>) -> Result<u32, u32> {
    use crate::task::scheduler::{current_fd_duplicate, DupTarget};

    // None keeps the rights. A copy never gains any.
    let rights = match desired {
        // A pipe end cannot lose rights. Its copy has those of the direction.
        Some(desired) if super::pipe_handles::grants(fd, desired).is_some() => {
            if super::pipe_handles::grants(fd, desired) == Some(false) {
                return Err(5);
            }
            None
        }
        // The rights stay with this process, not with an inherited descriptor.
        Some(_) if inherit || io(fd).is_none() => return Err(50),
        Some(desired) => {
            let wanted = granted(desired);
            let present = with_open(fd, |file| Ok(file.rights(fd)))?;
            if wanted & !present != 0 {
                return Err(5);
            }
            Some(wanted)
        }
        None if REDUCED.load(Ordering::Acquire) != 0 && io(fd).is_some() => {
            let reduced = with_open(fd, |file| Ok(file.rights(fd) != file.granted))?;
            if reduced && inherit {
                return Err(50);
            }
            if reduced { Some(with_open(fd, |file| Ok(file.rights(fd)))?) } else { None }
        }
        None => None,
    };

    let Some(state) = io(fd) else {
        // Pipes, terminals and inherited files have no share mode, position or range locks here.
        return current_fd_duplicate(fd, DupTarget::AtLeast(3), !inherit).map_err(|_| 4u32);
    };
    let _guard = state.position.lock();
    let pd = current_process_pd().ok_or(6u32)?;
    if !io(fd).is_some_and(|s| Arc::ptr_eq(&s, &state)) {
        return Err(6);
    }
    let copy = current_fd_duplicate(fd, DupTarget::AtLeast(3), !inherit).map_err(|_| 4u32)?;
    {
        let mut table = WXE_PROCESSES.lock();
        // Keep one share reservation and one set of byte-range locks
        // until the last handle to the description closes.
        if let Some(entry) = table.iter_mut().find(|p| p.pd == pd)
            .and_then(|p| p.open_files.iter_mut().flatten()
                .find(|f| f.io.as_ref().is_some_and(|s| Arc::ptr_eq(s, &state))))
        {
            if entry.aliases.try_reserve(1).is_ok() && entry.reduced.try_reserve(1).is_ok() {
                entry.aliases.push(copy);
                if let Some(rights) = rights.filter(|&r| r != entry.granted) {
                    entry.reduced.push((copy, rights));
                    REDUCED.fetch_add(1, Ordering::Release);
                }
                return Ok(copy);
            }
        }
    }
    crate::syscall::handlers::sys_close(copy);
    Err(6)
}

/// Publish a synchronous regular file to a verified Win64 child, with the
/// rights of the handle or only the desired ones.
/// Pin the existing VFS description rather than reopening by path. Serialize
/// its shared offset across processes, but keep lock ownership process-local.
#[cfg(target_arch = "x86_64")]
pub(super) fn send_file(
    fd: u32,
    move_source: bool,
    desired: Option<u32>,
    child_pd: u64,
    token: &Arc<super::handles::Life>,
    files: &crate::sync::spinlock::Spinlock<crate::fs::fd_table::FdTable>,
) -> Result<u32, u32> {
    use crate::fs::{fd_table::FdKind, file::FileType, vfs};
    let pd = current_process_pd().ok_or(6u32)?;
    let io = io(fd).ok_or(6u32)?;
    if io.overlapped {
        return Err(50);
    }
    let _position = io.position.lock();
    let id = files::regular_file(fd).ok_or(6u32)?;
    if !vfs::try_incref(id) {
        return Err(6);
    }
    let install = || -> Result<u32, u32> {
        if files::regular_file(fd) != Some(id)
            || !matches!(vfs::fstat(id), Ok((FileType::Regular, ..)))
            || !vfs::get_fd_flags(id).is_ok_and(|flags|
                flags.write || !io.can_write)
        {
            return Err(5);
        }
        let mut table = WXE_PROCESSES.lock();
        let src = table.iter().find(|p| p.pd == pd)
            .and_then(|p| p.open_files.iter().flatten().find(|f|
                (f.fd == Some(fd) || f.aliases.contains(&fd))
                && f.io.as_ref().is_some_and(|s| Arc::ptr_eq(s, &io)))).ok_or(6u32)?;
        // The name is deleted with the last handle of one process only.
        if src.access & DELETE != 0 {
            return Err(5);
        }
        // The copy gets the rights of this handle, not those of the open file.
        let present = src.rights(fd);
        let rights = desired.map_or(present, granted);
        if rights & !present != 0 {
            return Err(5);
        }
        let full = rights == src.granted;
        let mut entry = Open {
            path: src.path.clone(),
            access: src.access,
            granted: rights,
            write_attributes: src.write_attributes && (full || rights & 0x100 != 0),
            delete_pending: None,
            share: src.share,
            fd: None,
            aliases: Vec::new(),
            reduced: Vec::new(),
            io: Some(Arc::new(FileIo {
                position: io.position.clone(),
                completion: Mutex::new(None),
                list_directory: false,
                overlapped: false,
                can_read: io.can_read && (full || rights & 1 != 0),
                can_write: io.can_write && (full || rights & 6 != 0),
                write_attributes: io.write_attributes && (full || rights & 0x100 != 0),
                range_count: src.range_count.clone(),
                description: io.description,
            })),
            ranges: Vec::new(),
            range_count: src.range_count.clone(),
        };
        let dst = table.iter_mut().find(|p| p.pd == child_pd
            && Arc::ptr_eq(&p.handles.status, token)).ok_or(5u32)?;
        let slot = dst.open_files.iter().position(Option::is_none).unwrap_or(dst.open_files.len());
        if slot == dst.open_files.len() {
            dst.open_files.try_reserve(1).map_err(|_| 8u32)?;
            dst.open_files.push(None);
        }
        // The child's exit path drains the descriptor array. Never regrow
        // a detached table and never expose an fd without its sharing grant.
        let mut fds = files.lock();
        if fds.entries.is_empty() {
            return Err(5);
        }
        let copy = fds.alloc_above(3, FdKind::File { global_id: id }).ok_or(4u32)?;
        fds.set_cloexec(copy, true);
        entry.fd = Some(copy);
        dst.open_files[slot] = Some(entry);
        Ok(copy)
    };
    let result = install();
    if result.is_err() {
        vfs::decref(id);
    } else if move_source {
        let _reservation = Reservation::closing(fd);
        crate::syscall::handlers::sys_close(fd);
    }
    result
}

pub(super) fn close(fd: u32) -> u32 {
    let state = io(fd);
    let _guard = state.as_ref().map(|s| s.position.lock());
    let reservation = Reservation::closing(fd);
    let doomed = reservation.as_ref().and_then(Reservation::doomed);
    super::files::end_listing(fd);
    let result = crate::syscall::handlers::sys_close_deferred(fd);
    if let Some(name) = doomed {
        name.delete();
    }
    result
}

fn with_open<T>(fd: u32, f: impl FnOnce(&mut Open) -> Result<T, u32>) -> Result<T, u32> {
    let pd = current_process_pd().ok_or(6u32)?;
    let mut table = WXE_PROCESSES.lock();
    let file = table.iter_mut().find(|p| p.pd == pd)
        .and_then(|p| p.open_files.iter_mut().flatten()
            .find(|f| f.fd == Some(fd) || f.aliases.contains(&fd)))
        .ok_or(6u32)?;
    f(file)
}

/// Specific file rights for the generic ones. Opening a file always adds
/// SYNCHRONIZE and FILE_READ_ATTRIBUTES.
pub(super) fn granted(desired: u32) -> u32 {
    const FILE_ALL: u32 = 0x1f_01ff;
    let generic = [(1 << 31, 0x12_0089), (1 << 30, 0x12_0116), (1 << 29, 0x12_00a0), (1 << 28, FILE_ALL)];
    generic.iter().filter(|(bit, _)| desired & bit != 0)
        .fold(desired & FILE_ALL | 0x10_0080, |all, (_, rights)| all | rights)
}

/// The rights that CreatePipe gives to the end of an anonymous pipe.
pub(super) fn pipe_rights(fd: u32) -> Option<u32> {
    use crate::fs::fd_table::FdKind;
    match crate::task::scheduler::current_fd_get(fd)?.kind {
        FdKind::PipeRead { .. } => Some(0x12_0189), // reading and FILE_WRITE_ATTRIBUTES
        FdKind::PipeWrite { .. } => Some(0x12_0196), // writing and FILE_READ_ATTRIBUTES
        _ => None,
    }
}

/// The granted rights of an open file, or the number of handles to it in all
/// Windows processes.
#[cfg(target_arch = "x86_64")]
pub(super) fn object_info(fd: u32, count: bool) -> Result<u32, u32> {
    if !count {
        return with_open(fd, |file| Ok(file.rights(fd))).or_else(|error| pipe_rights(fd).ok_or(error));
    }
    let io = io(fd).ok_or(6u32)?;
    let handles = WXE_PROCESSES.lock().iter().flat_map(|p| p.open_files.iter().flatten())
        .filter(|f| f.fd.is_some() && f.io.as_ref().is_some_and(|s| Arc::ptr_eq(&s.position, &io.position)))
        .map(|f| 1 + f.aliases.len() as u32).sum();
    Ok(handles)
}

/// Whether any Windows process holds a file or directory below this one.
pub(super) fn open_below(directory: &str) -> bool {
    let table = WXE_PROCESSES.lock();
    let found = table.iter().flat_map(|p| p.open_files.iter().flatten()).any(|f| {
        f.path.get(..directory.len()).is_some_and(|p| p.eq_ignore_ascii_case(directory))
            && f.path.as_bytes().get(directory.len()) == Some(&b'/')
    });
    found
}

/// The path of a file or link whose handle was opened with DELETE access.
pub(super) fn deletable(fd: u32) -> Result<String, u32> {
    with_open(fd, |file| if file.access & DELETE != 0 { Ok(file.path.clone()) } else { Err(5) })
}

/// Whether a Windows program has a handle to this file.
pub(super) fn is_open(path: &str) -> bool {
    WXE_PROCESSES.lock().iter().flat_map(|p| p.open_files.iter().flatten())
        .any(|file| file.fd.is_some() && file.path.eq_ignore_ascii_case(path))
}

/// What `path` has after `folder`, "" for the folder itself. None elsewhere.
fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.get(folder.len()..).filter(|_| path.as_bytes()[..folder.len()].eq_ignore_ascii_case(folder.as_bytes()))?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

/// All handles to a renamed file follow it, also those to files in a renamed
/// folder. One with the old name can belong to another file by now, so the VFS
/// is asked which name each of them has.
pub(super) fn renamed(old: &str, new: &str) {
    let open: Vec<Arc<FileIo>> = WXE_PROCESSES.lock().iter()
        .flat_map(|p| p.open_files.iter().flatten())
        .filter(|file| below(&file.path, old).is_some())
        .filter_map(|file| file.io.clone())
        .collect();
    let moved: Vec<(Arc<FileIo>, String)> = open.into_iter().filter_map(|io| {
        let name = crate::fs::vfs::path_for_times(io.description?, false).ok()?;
        below(&name, new)?;
        Some((io, name.to_string()))
    }).collect();
    let mut table = WXE_PROCESSES.lock();
    for file in table.iter_mut().flat_map(|p| p.open_files.iter_mut().flatten()) {
        let Some(io) = &file.io else { continue };
        if let Some((_, name)) = moved.iter().find(|(other, _)| Arc::ptr_eq(other, io)) {
            file.path = name.clone();
        }
    }
}

pub(super) fn set_delete_pending(fd: u32, pending: bool) -> Result<(), u32> {
    let who = if pending { Some(doomed::Who::asks(&with_open(fd, |file| Ok(file.path.clone()))?)?) } else { None };
    with_open(fd, |file| {
        file.delete_pending = who;
        Ok(())
    })
}

/// FILE_FLAG_DELETE_ON_CLOSE. Devices and pipes have no name to remove.
/// False closes the handle again, the caller may not delete the file.
pub(super) fn delete_on_close(handle: u64) -> bool {
    let refused = map_fd_handle(handle).is_some_and(|fd| {
        with_open(fd, |_| Ok(())).is_ok() && set_delete_pending(fd, true).is_err()
    });
    if refused {
        super::nt_close(handle);
    }
    !refused
}

/// What the end of a program removes that it did not close before.
pub(super) fn names_to_delete(files: &[Option<Open>]) -> Vec<doomed::Name> {
    files.iter().flatten().filter_map(Open::doomed).collect()
}

/// Resolve a Restart Manager file set against this user's live WXE opens.
/// The session and its resources belong to the PE runtime. Copy user data
/// before locking WXE_PROCESSES and release it before returning any result.
pub(super) fn restart_list(count: u64, paths: u64, out: u64, sizes: u64) -> Result<(), u32> {
    const STRIDE: u64 = 260 * 2;
    const INFO_BYTES: usize = 668; // RM_PROCESS_INFO for both Windows ABIs
    if count > 1024 || (count != 0 && paths == 0) {
        return Err(160); // ERROR_BAD_ARGUMENTS
    }
    let capacity = read_user_u32(sizes).ok_or(160u32)? as usize;
    let mut resources = Vec::new();
    resources.try_reserve_exact(count as usize).map_err(|_| 14u32)?;
    for index in 0..count {
        let ptr = paths.checked_add(index * STRIDE).ok_or(160u32)?;
        let name = read_user_utf16_z(ptr, 260).ok_or(160u32)?;
        if !matches!(name.as_bytes(), [b'C' | b'c', b':', b'/' | b'\\', ..]) {
            return Err(160);
        }
        let mut path = dos_path_to_native(&name).ok_or(160u32)?;
        if crate::fs::vfs::stat(&path).is_ok_and(|s| s.file_type == crate::fs::file::FileType::Directory) {
            return Err(5); // RmGetList cannot list holders of a directory.
        }
        path.make_ascii_lowercase();
        resources.push(path);
    }
    resources.sort_unstable();
    resources.dedup();
    let matches = |path: &str| {
        resources.binary_search_by(|name| {
            name.bytes().cmp(path.bytes().map(|b| b.to_ascii_lowercase()))
        }).is_ok()
    };
    let uid = crate::syscall::handlers::sys_getuid() as u16;
    let mut owners = Vec::new();
    let maximum = WXE_PROCESSES.lock().len();
    owners.try_reserve_exact(maximum).map_err(|_| 14u32)?;
    {
        let table = WXE_PROCESSES.lock();
        for process in table.iter() {
            let Some((pid, owner)) = process.identity else { continue };
            if !process.open_files.iter().flatten().any(|f| f.fd.is_some() && matches(&f.path)) {
                continue;
            }
            if uid != owner {
                return Err(5);
            }
            if owners.len() == maximum {
                return Err(1237); // ERROR_RETRY, process table grew during the snapshot
            }
            let mut info = [0u8; INFO_BYTES];
            info[..4].copy_from_slice(&pid.to_le_bytes());
            info[4..12].copy_from_slice(&process.created_filetime.to_le_bytes());
            let name = process.image_path.rsplit(['/', '\\']).next().unwrap_or_default();
            for (dst, unit) in info[12..522].chunks_exact_mut(2).zip(name.encode_utf16()) {
                dst.copy_from_slice(&unit.to_le_bytes());
            }
            info[656..660].copy_from_slice(&1u32.to_le_bytes()); // RmStatusRunning
            owners.push(info);
        }
    }
    let needed = owners.len();
    if !write_user_u32(sizes, needed as u32) {
        return Err(160);
    }
    if needed > capacity || (needed != 0 && out == 0) {
        return Err(234); // ERROR_MORE_DATA
    }
    for (index, record) in owners.iter().enumerate() {
        let ptr = out.checked_add((index * INFO_BYTES) as u64).ok_or(160u32)?;
        if !crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, record, INFO_BYTES) {
            return Err(160);
        }
    }
    Ok(())
}

#[cfg(feature = "kunit")]
pub(crate) mod check {
    use super::*;

    pub(crate) fn run() -> Result<(), &'static str> {
        let meets = |access, share, others: &[(u32, u32, bool)]| meeting(access, share, others.iter().copied());
        let reader = |open| (READ, READ, open);
        let expect = |right: bool, what| if right { Ok(()) } else { Err(what) };
        expect(meets(WRITE, 0, &[]) == Meeting::Free, "nobody has the file open")?;
        expect(meets(READ, READ, &[reader(true), reader(false)]) == Meeting::Free, "readers share")?;
        expect(meets(WRITE, 0, &[reader(true)]) == Meeting::Refused, "an open file refuses a writer")?;
        expect(meets(WRITE, 0, &[reader(false)]) == Meeting::Undecided, "an open without a handle is waited for")?;
        expect(meets(WRITE, 0, &[reader(false), reader(true)]) == Meeting::Refused, "an open file decides at once")?;
        expect(meets(0, 0, &[reader(true)]) == Meeting::Free, "attributes take no part")
    }
}
