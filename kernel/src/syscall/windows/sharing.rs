//! Windows sharing policy belongs to WXE, not to the underlying POSIX file.
//! Reserve access before opening or truncating a file. Never hold the process
//! table lock across VFS operations, user copies or scheduler calls.
use super::*;
use crate::sync::mutex::Mutex;
use alloc::sync::Arc;

/// Serialize position changes on a Windows open file description.
/// This is a sleeping lock, acquired only after releasing WXE_PROCESSES.
pub(super) struct FileIo {
    pub(super) position: Mutex<()>,
    pub(super) overlapped: bool,
    pub(super) can_write: bool,
}

pub(super) fn io(fd: u32) -> Option<Arc<FileIo>> {
    let pd = current_process_pd()?;
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd)?;
    let file = process
        .open_files
        .iter()
        .flatten()
        .find(|f| f.fd == Some(fd))?;
    file.io.clone()
}

pub(super) const VIOLATION: u32 = 0xc000_0043;
const READ: u32 = 1;
const WRITE: u32 = 2;
const DELETE: u32 = 4;
const ALL: u32 = READ | WRITE | DELETE;

pub(super) struct Open {
    path: String,
    access: u32,
    share: u32,
    fd: Option<u32>,
    io: Option<Arc<FileIo>>,
}

/// Pending and closing entries remain visible to competing open requests.
/// Slots are stable until release, even if a different descriptor is reused.
pub(super) struct Reservation {
    pd: u64,
    slot: usize,
}

impl Reservation {
    pub(super) fn acquire(path: &str, desired: u64, share: u32) -> Result<Self, u32> {
        if share & !ALL != 0 {
            return Err(STATUS_INVALID_PARAMETER);
        }
        let mut access = 0;
        if desired & (0x8000_0000 | 1 | 0x20) != 0 {
            access |= READ;
        }
        if desired & (GENERIC_WRITE | FILE_WRITE_DATA | 4) != 0 {
            access |= WRITE;
        }
        if desired & 0x10000 != 0 {
            access |= DELETE;
        }
        if desired & 0x1000_0000 != 0 {
            access = ALL;
        }
        let pd = current_process_pd().ok_or(STATUS_INVALID_HANDLE)?;
        let entry = Open {
            path: path.to_string(),
            access,
            share,
            fd: None,
            io: None,
        };
        let mut table = WXE_PROCESSES.lock();
        for other in table.iter().flat_map(|p| p.open_files.iter().flatten()) {
            if (other.access & !share != 0 || access & !other.share != 0)
                && other.path.eq_ignore_ascii_case(path)
            {
                return Err(VIOLATION);
            }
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
        Ok(Self { pd, slot })
    }

    pub(super) fn deletion(path: &str) -> Result<Self, u32> {
        Self::acquire(path, 0x10000, ALL).map_err(|e| if e == VIOLATION { 32 } else { 8 })
    }

    pub(super) fn attach(mut self, fd: u32, overlapped: bool) -> Result<u64, u32> {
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
            position: Mutex::new(()),
            overlapped,
            can_write: file.access & WRITE != 0,
        }));
        self.slot = usize::MAX;
        Ok(fd as u64)
    }

    fn closing(fd: u32) -> Option<Self> {
        let pd = current_process_pd()?;
        let mut table = WXE_PROCESSES.lock();
        let files = &mut table.iter_mut().find(|p| p.pd == pd)?.open_files;
        let slot = files
            .iter()
            .position(|f| f.as_ref().is_some_and(|f| f.fd == Some(fd)))?;
        files[slot].as_mut()?.fd = None;
        Some(Self { pd, slot })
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

pub(super) fn close(fd: u32) -> u32 {
    let state = io(fd);
    let _guard = state.as_ref().map(|s| s.position.lock());
    let _reservation = Reservation::closing(fd);
    crate::syscall::handlers::sys_close(fd)
}
