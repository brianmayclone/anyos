//! Shared filesystem data structures used by the VFS and concrete filesystems.

use alloc::string::String;
use alloc::vec::Vec;

pub type FileDescriptor = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    Regular,
    Directory,
    Device,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeekFrom {
    Start(u32),
    Current(i32),
    End(i32),
}

#[derive(Debug, Clone, Copy)]
pub struct FileFlags {
    pub read: bool,
    pub write: bool,
    pub append: bool,
    pub create: bool,
    pub truncate: bool,
    /// Request durable writes: commit file metadata and flush caches eagerly.
    pub sync: bool,
}

impl FileFlags {
    pub const READ_ONLY: FileFlags = FileFlags {
        read: true,
        write: false,
        append: false,
        create: false,
        truncate: false,
        sync: false,
    };

    pub const READ_WRITE: FileFlags = FileFlags {
        read: true,
        write: true,
        append: false,
        create: false,
        truncate: false,
        sync: false,
    };

    pub const CREATE_WRITE: FileFlags = FileFlags {
        read: false,
        write: true,
        append: false,
        create: true,
        truncate: true,
        sync: false,
    };
}

/// Name, Linux type and, where it does not follow from the name, the inode.
pub(crate) type Listing = Vec<(String, u8, Option<u64>)>;

/// An open file description (global, shared via refcount across fork/dup).
/// The `fd` field is the global slot index in the VFS open_files table.
pub struct OpenFile {
    /// Native DOS read-only, hidden, system and archive bits, independent of DAC.
    pub dos_attrs: u8,
    pub fd: FileDescriptor,
    pub path: String,
    pub file_type: FileType,
    pub flags: FileFlags,
    pub position: u64,
    pub size: u64,
    /// Timestamps captured at open without another path walk, or zero when
    /// the backend has no timestamp in its lookup result.
    pub times: crate::fs::timestamps::FileTimes,
    /// Snapshot of the local mode for fstat, updated on chmod.
    pub(crate) mode: u16,
    /// Owner and group, None where the file system reports none at open.
    /// Updated on chown.
    pub(crate) owner: Option<(u16, u16)>,
    /// An unlink or replacing rename retired this path. Metadata operations
    /// on the old descriptor must never target a newly created namesake.
    pub(crate) path_retired: bool,
    /// The name of a hard link. `path` is then the shared object.
    pub(crate) link: Option<crate::fs::vfs::links::LinkName>,
    /// The LXE mount used for this open, if the path is a disk alias.
    pub(crate) mount_pin: Option<alloc::sync::Arc<()>>,
    pub(crate) tmpfs: Option<alloc::sync::Arc<crate::fs::vfs::tmpfs::Handle>>,
    pub fs_id: u32,          // Which filesystem this belongs to
    pub inode: u32,          // Filesystem-specific identifier (start cluster for FAT)
    pub parent_cluster: u32, // Parent directory cluster (0 = root)
    /// Reference count: how many per-process FD table entries point to this slot.
    /// Slot is freed when refcount drops to 0.
    pub refcount: u32,
    /// BSD whole-file lock held by this open file description. Dup and
    /// fork share the slot. Closing its final reference releases the lock.
    pub advisory_lock: Option<bool>, // Some(true) = exclusive
    /// Assigned on contention so a waiting caller can detect slot reuse.
    pub lock_cookie: u64,
    /// OFD byte-range locks follow the open description through dup and fork.
    pub(crate) ofd_locks: Vec<crate::fs::vfs::ofd::Lock>,
    /// The entries of an open directory since it was last read from the start.
    pub(crate) listing: Option<alloc::sync::Arc<Listing>>,
    #[cfg(target_arch = "x86_64")]
    pub(crate) shm: Option<alloc::sync::Arc<crate::fs::vfs::shm::Anonymous>>,
    /// FAT chain seek cache: (byte_offset, cluster) — avoids re-walking
    /// the FAT chain from the start on sequential reads. Updated on every read.
    pub seek_cache_offset: u64,
    pub seek_cache_cluster: u32,
    /// exFAT: directory entry needs a deferred size/cluster commit.
    pub entry_dirty: bool,
    /// Overwritten in place: only the time in the directory entry is old.
    pub touched: bool,
    /// exFAT: small sequential append buffer.  This lets 4 KiB writers reach
    /// the filesystem as larger contiguous writes without changing userspace's
    /// visible file offset or size.
    pub append_buffer_offset: u64,
    pub append_buffer: Vec<u8>,
    /// Sequential read-ahead state for files whose backend can cheaply build
    /// sector plans outside the VFS lock.
    pub readahead: ReadAheadState,
}

/// Per-open-file read-ahead state.
///
/// This belongs to the open file description, not the inode, so duplicated file
/// descriptors share a sequential stream while independent opens do not poison
/// each other's prediction state.
#[derive(Debug, Clone, Copy)]
pub struct ReadAheadState {
    /// Offset expected for the next sequential read.
    pub next_offset: u64,
    /// Current adaptive window in bytes.
    pub window_bytes: u32,
    /// Highest file offset already scheduled for prefetch.
    pub prefetched_until: u64,
}

impl ReadAheadState {
    pub const fn new(position: u64) -> Self {
        Self {
            next_offset: position,
            window_bytes: 0,
            prefetched_until: position,
        }
    }

    pub fn reset(&mut self, position: u64) {
        *self = Self::new(position);
    }
}

#[derive(Debug, Clone)]
pub struct DirEntry {
    /// Native DOS read-only, hidden, system and archive bits, independent of DAC.
    pub dos_attrs: u8,
    /// Last access in Unix seconds, 0 if the file system does not list it.
    pub atime: u32,
    /// Last write in Unix seconds, 0 if the file system does not list it.
    pub mtime: u32,
    /// The part of a second that belongs to it.
    pub mtime_nsec: u32,
    pub name: String,
    pub file_type: FileType,
    pub size: u64,
    /// True if this entry is a symbolic link.
    pub is_symlink: bool,
    /// Owner user ID.
    pub uid: u16,
    /// Owner group ID.
    pub gid: u16,
    /// Permission mode (12-bit: owner[8-11] | group[4-7] | others[0-3]).
    pub mode: u16,
}
