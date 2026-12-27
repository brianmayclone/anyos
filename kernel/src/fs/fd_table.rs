//! Per-process file descriptor table.
//!
//! Each thread/process gets its own FdTable mapping local FD numbers (0..MAX_FDS-1)
//! to kernel resources: VFS global file slots, anonymous pipe endpoints, or nothing.
//! Small tables grow on demand. A fork clones only the allocated slots.

use alloc::vec::Vec;

/// File descriptors of a process that did not ask for more.
pub const MAX_FDS: usize = 1024;
/// A Linux program can raise its limit up to here, see `set_limits`.
pub const HARD_MAX_FDS: usize = 8192;
/// The same for Windows programs. Windows has no limit in this range, and
/// installers keep thousands of files open while they write them.
pub const MAX_WINDOWS_FDS: usize = HARD_MAX_FDS;
const INITIAL_FDS: usize = 16;

/// What kind of kernel resource a file descriptor points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FdKind {
    /// Empty slot — no file descriptor here.
    None,
    /// A VFS open file. `global_id` is the index into the global open_files table.
    File { global_id: u32 },
    /// Read end of an anonymous pipe.
    PipeRead { pipe_id: u32 },
    /// Write end of an anonymous pipe.
    PipeWrite { pipe_id: u32 },
    /// A named FIFO opened O_RDWR owns one reference to each end.
    PipeReadWrite { pipe_id: u32 },
    /// Terminal I/O — uses legacy stdout_pipe / stdin_pipe on the Thread.
    /// Reserves fd 0/1/2 so pipe()/open() start at fd 3.
    Tty,
    /// Pseudo-terminal slave endpoint backed by a terminal master pipe pair.
    PtySlave { pty_id: u32 },
    /// Read-only procfs node exposed by the lxe Linux ABI.
    LinuxProc {
        file: u16,
        pid: u32,
        position: u32,
        mount: u32,
    },
    /// Socket exposed by the lxe Linux ABI.
    LinuxSocket { socket_id: u32 },
    /// A descriptor-owned Unix98 terminal endpoint (including SCM_RIGHTS).
    UnixPty { end: crate::ipc::pty::Endpoint },
    /// Linux O_PATH descriptor retaining metadata only.
    LinuxPath { id: u32 },
    /// LXE eventfd counter or epoll interest list.
    LinuxEvent { id: u32 },
    /// Linux framebuffer compatibility device (/dev/fb0).
    LinuxFramebuffer { position: u32 },
}

/// Per-FD flags (POSIX).
#[derive(Debug, Clone, Copy)]
pub struct FdFlags {
    /// Close this FD on exec().
    pub cloexec: bool,
    /// Non-blocking I/O: read/write returns EAGAIN instead of blocking.
    pub nonblock: bool,
}

impl Default for FdFlags {
    fn default() -> Self {
        FdFlags {
            cloexec: false,
            nonblock: false,
        }
    }
}

/// A single entry in the per-process FD table.
#[derive(Debug, Clone, Copy)]
pub struct FdEntry {
    pub kind: FdKind,
    pub flags: FdFlags,
}

impl FdEntry {
    pub const EMPTY: FdEntry = FdEntry {
        kind: FdKind::None,
        flags: FdFlags {
            cloexec: false,
            nonblock: false,
        },
    };
}

/// Keep the table off the kernel stack, including during fork and exec.
#[derive(Clone)]
pub struct FdTable {
    pub entries: Vec<FdEntry>,
    /// Detect descriptors dropped while a child acquires non-VFS handles.
    /// A reused socket number alone cannot establish identity.
    pub(crate) non_file_epoch: u64,
    /// Names the process as owner of POSIX record locks. 0: never used.
    pub(crate) lock_owner: u64,
    /// Most entries that this table can have
    pub(crate) limit: usize,
    /// The program can raise `limit` up to here
    pub(crate) hard_limit: usize,
}

impl FdTable {
    pub fn new() -> Self {
        Self {
            entries: alloc::vec![FdEntry::EMPTY; INITIAL_FDS],
            non_file_epoch: 0,
            lock_owner: 0,
            limit: MAX_FDS,
            hard_limit: HARD_MAX_FDS,
        }
    }

    /// Change both limits. The upper one can only go down. Descriptors above a
    /// new limit stay open, as on Linux. False: not allowed.
    pub(crate) fn set_limits(&mut self, limit: usize, hard: usize) -> bool {
        if limit > hard || hard > self.hard_limit {
            return false;
        }
        (self.limit, self.hard_limit) = (limit, hard);
        true
    }

    /// The caller holds the table lock. A failed growth leaves the old
    /// entries and their references intact.
    pub(crate) fn ensure_slot(&mut self, index: usize) -> bool {
        if index >= self.limit {
            return false;
        }
        if index >= self.entries.len() {
            let count = (index + 1)
                .next_power_of_two()
                .max(INITIAL_FDS)
                .min(self.limit);
            if self
                .entries
                .try_reserve_exact(count - self.entries.len())
                .is_err()
            {
                return false;
            }
            self.entries.resize(count, FdEntry::EMPTY);
        }
        true
    }

    pub fn alloc(&mut self, kind: FdKind) -> Option<u32> {
        self.alloc_above(0, kind)
    }

    /// Allocate the lowest free slot at or above the requested minimum.
    pub fn alloc_above(&mut self, min_fd: u32, kind: FdKind) -> Option<u32> {
        let start = min_fd as usize;
        let index = (start..self.entries.len())
            .find(|&i| matches!(self.entries[i].kind, FdKind::None))
            .unwrap_or_else(|| start.max(self.entries.len()));
        self.alloc_at(index as u32, kind).then_some(index as u32)
    }

    /// Place a resource at a specific FD slot. Returns true on success.
    /// If the slot is already occupied, the caller must close it first.
    pub fn alloc_at(&mut self, fd: u32, kind: FdKind) -> bool {
        if !self.ensure_slot(fd as usize) {
            return false;
        }
        if !matches!(self.entries[fd as usize].kind, FdKind::None | FdKind::File { .. }) {
            self.non_file_epoch = self.non_file_epoch.wrapping_add(1);
        }
        self.entries[fd as usize].kind = kind;
        self.entries[fd as usize].flags = FdFlags::default();
        true
    }

    /// Close an FD slot. Returns the old FdKind for cleanup (decref etc.),
    /// or None if the slot was already empty or out of range.
    pub fn close(&mut self, fd: u32) -> Option<FdKind> {
        if (fd as usize) >= self.entries.len() {
            return None;
        }
        let old = self.entries[fd as usize].kind;
        if matches!(old, FdKind::None) {
            return None;
        }
        if !matches!(old, FdKind::File { .. }) {
            self.non_file_epoch = self.non_file_epoch.wrapping_add(1);
        }
        self.entries[fd as usize] = FdEntry::EMPTY;
        Some(old)
    }

    /// Get the entry for a given FD. Returns None if empty or out of range.
    pub fn get(&self, fd: u32) -> Option<&FdEntry> {
        if (fd as usize) >= self.entries.len() {
            return None;
        }
        let entry = &self.entries[fd as usize];
        if matches!(entry.kind, FdKind::None) {
            None
        } else {
            Some(entry)
        }
    }

    /// Set or clear the CLOEXEC flag on an FD.
    pub fn set_cloexec(&mut self, fd: u32, cloexec: bool) {
        if (fd as usize) < self.entries.len() {
            self.entries[fd as usize].flags.cloexec = cloexec;
        }
    }

    /// Set or clear the O_NONBLOCK flag on an FD.
    pub fn set_nonblock(&mut self, fd: u32, nonblock: bool) {
        if (fd as usize) < self.entries.len() {
            self.entries[fd as usize].flags.nonblock = nonblock;
        }
    }

    /// Update the read cursor for a lxe Linux proc pseudo-file.
    pub fn set_linux_proc_position(&mut self, fd: u32, position: u32) -> bool {
        if (fd as usize) >= self.entries.len() {
            return false;
        }
        match &mut self.entries[fd as usize].kind {
            FdKind::LinuxProc { position: pos, .. } => {
                *pos = position;
                true
            }
            _ => false,
        }
    }

    /// Update the read/write cursor for the lxe /dev/fb0 pseudo-device.
    pub fn set_linux_fb_position(&mut self, fd: u32, position: u32) -> bool {
        if (fd as usize) >= self.entries.len() {
            return false;
        }
        match &mut self.entries[fd as usize].kind {
            FdKind::LinuxFramebuffer { position: pos } => {
                *pos = position;
                true
            }
            _ => false,
        }
    }

    /// The caller releases returned references after dropping the table lock.
    pub fn close_cloexec(&mut self) -> Vec<FdKind> {
        let mut closed = Vec::new();
        for entry in &mut self.entries {
            if entry.flags.cloexec && !matches!(entry.kind, FdKind::None) {
                if !matches!(entry.kind, FdKind::File { .. }) {
                    self.non_file_epoch = self.non_file_epoch.wrapping_add(1);
                }
                closed.push(entry.kind);
                *entry = FdEntry::EMPTY;
            }
        }
        closed
    }

    /// Detach the backing storage without allocating on the exit path.
    pub fn close_all(&mut self) -> Vec<FdEntry> {
        self.non_file_epoch = self.non_file_epoch.wrapping_add(1);
        core::mem::take(&mut self.entries)
    }

    /// Iterate all non-empty entries (for fork refcount incrementing).
    pub fn iter_open(&self) -> impl Iterator<Item = &FdEntry> {
        self.entries
            .iter()
            .filter(|e| !matches!(e.kind, FdKind::None))
    }
}
