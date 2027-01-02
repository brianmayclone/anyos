//! Filesystem operations — open, close, read, write, readdir, stat, mkdir, unlink.
//!
//! All path-based functions resolve relative paths (`.`, `./foo`, `foo/bar`)
//! against the process's current working directory via `getcwd`.

use crate::raw::*;

pub mod versions;
use core::sync::atomic::{AtomicBool, Ordering};

// Open flags (bit flags, match kernel/src/syscall/handlers.rs sys_open)
pub const O_WRITE: u32 = 1;
pub const O_APPEND: u32 = 2;
pub const O_CREATE: u32 = 4;
pub const O_TRUNC: u32 = 8;
pub const O_SYNC: u32 = 0x20;
/// Request an exclusive, nonblocking advisory lock on an existing file.
/// Released on last close. Cannot be combined with O_CREATE or O_TRUNC.
pub const O_EXLOCK: u32 = 0x40;

/// Translate kernel error codes to u32::MAX for backward compatibility.
/// Kernel returns (-errno) as u32 on error (top bit set). Convert to u32::MAX
/// so all existing Rust callers (`== u32::MAX`) keep working.
#[inline]
fn sys_err(v: u32) -> u32 {
    if (v as i32) < 0 {
        u32::MAX
    } else {
        v
    }
}

/// Longest path in bytes. The kernel accepts longer ones, programs of other
/// systems rarely have them.
pub const PATH_MAX: usize = 1023;
/// Room for a path and the null byte after it.
pub type PathBuffer = [u8; PATH_MAX + 1];
/// Stands for a path that is too long. The folder cannot exist, so every call
/// fails. A shortened path would name another file.
const NO_PATH: &[u8] = b"/\x01path too long/file";
const NO_FOLDER: &[u8] = b"/\x01no folder/";

/// Resolve a path into a null-terminated absolute path in `buf`.
/// Handles ".", "./relative", and bare relative paths by prepending CWD.
/// Returns the length of the resolved path (not including the null terminator).
pub fn prepare_path(path: &str, buf: &mut PathBuffer) -> usize {
    let mut cwd = [0u8; PATH_MAX + 1];
    let (folder, rest): (&[u8], &str) = if path.is_empty() || path.starts_with('/') {
        (b"", path)
    } else {
        let len = syscall2(SYS_GETCWD, cwd.as_mut_ptr() as u64, cwd.len() as u64) as i32;
        // Without its folder the name could mean a file in another one. A
        // full buffer may hold only the beginning.
        let folder: &[u8] = if len > 0 && (len as usize) < PATH_MAX { &cwd[..len as usize] } else { NO_FOLDER };
        (folder, if path == "." { "" } else { path.strip_prefix("./").unwrap_or(path) })
    };
    let between = !folder.is_empty() && !folder.ends_with(b"/") && path != ".";
    let parts = if folder.len() + between as usize + rest.len() > PATH_MAX {
        [NO_PATH, b"", b""]
    } else {
        [folder, if between { b"/" } else { b"" }, rest.as_bytes()]
    };
    let mut len = 0;
    for part in parts {
        buf[len..len + part.len()].copy_from_slice(part);
        len += part.len();
    }
    buf[len] = 0;
    len
}

pub fn write(fd: u32, buf: &[u8]) -> u32 {
    let written = syscall3(
        SYS_WRITE,
        fd as u64,
        buf.as_ptr() as u64,
        buf.len() as u64,
    );
    if fd == 1 && error::Error::from_syscall(written) == Err(error::Error::NoSpace) {
        OUTPUT_LOST.store(true, Ordering::Relaxed);
    }
    sys_err(written)
}

/// Output of this program did not fit on the disk. Most programs do not look
/// at each line they print, `process::exit` tells it at the end.
pub(crate) static OUTPUT_LOST: AtomicBool = AtomicBool::new(false);

pub fn read(fd: u32, buf: &mut [u8]) -> u32 {
    sys_err(syscall3(
        SYS_READ,
        fd as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ))
}

/// Non-blocking read from an FD.
///
/// Returns the number of bytes read on success (≥ 0), or a negative value on
/// error:
/// - `-11` (EAGAIN / EWOULDBLOCK): O_NONBLOCK set and the pipe is empty.
/// - `-1`: other error (bad FD, EPIPE, etc.).
///
/// Callers must call [`set_fd_nonblock`] first to enable non-blocking mode.
pub fn read_nonblock(fd: u32, buf: &mut [u8]) -> i32 {
    let raw = syscall3(
        SYS_READ,
        fd as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    raw as i32 // EAGAIN sentinel (u32::MAX-10) becomes -11; other errors are negative; success ≥ 0
}

/// Set or clear O_NONBLOCK on a file descriptor.
///
/// When set, [`read_nonblock`] returns immediately with EAGAIN (-11) if no
/// data is available on an anonymous pipe, instead of blocking the thread.
pub fn set_fd_nonblock(fd: u32, nonblock: bool) {
    const F_SETFL: u32 = 4;
    const O_NONBLOCK: u32 = 0x800;
    syscall3(
        SYS_FCNTL_SC,
        fd as u64,
        F_SETFL as u64,
        if nonblock { O_NONBLOCK as u64 } else { 0 },
    );
}

pub fn open(path: &str, flags: u32) -> u32 {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut buf);
    sys_err(syscall3(SYS_OPEN, buf.as_ptr() as u64, flags as u64, 0))
}

pub fn close(fd: u32) -> u32 {
    if (fd as i32) < 0 || fd == u32::MAX {
        return 0;
    }
    sys_err(syscall1(SYS_CLOSE, fd as u64))
}

/// Read directory entries. Returns number of entries (or u32::MAX on error).
/// Each entry is 64 bytes: [type:u8, name_len:u8, pad:u16, size:u32, name:56bytes]
pub fn readdir(path: &str, buf: &mut [u8]) -> u32 {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    sys_err(syscall3(
        SYS_READDIR,
        path_buf.as_ptr() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ))
}

pub const READDIR_LONG_ENTRY_SIZE: usize = 264;

/// Read directory entries with full 256-byte names.
///
/// Each entry is 264 bytes:
/// [type:u8, flags:u8, name_len:u16, size:u32, name:256bytes].
pub fn readdir_long(path: &str, buf: &mut [u8]) -> u32 {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    sys_err(syscall3(
        SYS_READDIR_LONG,
        path_buf.as_ptr() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ))
}

/// Get file status (follows symlinks). Returns 0 on success.
/// Writes [type:u32, size:u32, flags:u32, uid:u32, gid:u32, mode:u32, mtime:u32] to buf.
/// flags: bit 0 = is_symlink
pub fn stat(path: &str, stat_buf: &mut [u32; 7]) -> u32 {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    sys_err(syscall2(
        SYS_STAT,
        path_buf.as_ptr() as u64,
        stat_buf.as_mut_ptr() as u64,
    ))
}

/// Get file status WITHOUT following final symlink. Returns 0 on success.
/// Writes [type:u32, size:u32, flags:u32, uid:u32, gid:u32, mode:u32, mtime:u32] to buf.
/// flags: bit 0 = is_symlink
pub fn lstat(path: &str, stat_buf: &mut [u32; 7]) -> u32 {
    lstat_result(path, stat_buf).unwrap_or(u32::MAX)
}

/// Like lstat, but distinguishes a missing path from an I/O failure.
pub fn lstat_result(path: &str, stat_buf: &mut [u32; 7]) -> error::Result<u32> {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    error::Error::from_syscall(syscall2(
        SYS_LSTAT,
        path_buf.as_ptr() as u64,
        stat_buf.as_mut_ptr() as u64,
    ))
}

/// The full size of a file. `short` is the size from `stat`, `lstat` or
/// `readdir`, which have only 32 bits and say `u32::MAX` for larger files.
pub fn full_size(path: &str, short: u32) -> u64 {
    if short != u32::MAX {
        return short as u64;
    }
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    file_size(path_buf.as_ptr() as u64, 0).unwrap_or(short as u64)
}

/// `full_size` for an open file and the size from `fstat`.
pub fn full_size_fd(fd: u32, short: u32) -> u64 {
    if short != u32::MAX {
        return short as u64;
    }
    file_size(fd as u64, 2).unwrap_or(short as u64)
}

fn file_size(target: u64, how: u64) -> Option<u64> {
    let mut size = 0u64;
    let status = syscall3(SYS_FILE_SIZE, target, how, &mut size as *mut u64 as u64);
    (status == 0).then_some(size)
}

/// Create a symbolic link. Returns 0 on success, u32::MAX on error.
/// `target` is the path the symlink points to.
/// `link_path` is where the symlink will be created.
pub fn symlink(target: &str, link_path: &str) -> u32 {
    let mut target_buf = [0u8; PATH_MAX + 1];
    let tlen = target.len();
    if tlen > PATH_MAX {
        return u32::MAX;
    }
    target_buf[..tlen].copy_from_slice(&target.as_bytes()[..tlen]);
    target_buf[tlen] = 0;

    let mut link_buf = [0u8; PATH_MAX + 1];
    prepare_path(link_path, &mut link_buf);

    sys_err(syscall2(
        SYS_SYMLINK,
        target_buf.as_ptr() as u64,
        link_buf.as_ptr() as u64,
    ))
}

/// Read the target of a symbolic link. Returns bytes written, or u32::MAX on error.
pub fn readlink(path: &str, buf: &mut [u8]) -> u32 {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    sys_err(syscall3(
        SYS_READLINK,
        path_buf.as_ptr() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ))
}

/// Create a directory. Returns 0 on success, u32::MAX on error.
pub fn mkdir(path: &str) -> u32 {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut buf);
    sys_err(syscall1(SYS_MKDIR, buf.as_ptr() as u64))
}

/// Like `mkdir`, but says what is wrong.
pub fn create_folder(path: &str) -> error::Result<()> {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut buf);
    match syscall1(SYS_MKDIR, buf.as_ptr() as u64) {
        // The rights of the folder around it.
        u32::MAX => Err(error::Error::PermissionDenied),
        result => error::Error::from_syscall(result).map(|_| ()),
    }
}

/// Delete a file. Returns 0 on success, u32::MAX on error.
pub fn unlink(path: &str) -> u32 {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut buf);
    sys_err(syscall1(SYS_UNLINK, buf.as_ptr() as u64))
}

/// Deletes a file, or a folder with everything in it. Links are deleted, not
/// followed. Goes on after an error and returns false if something is left.
pub fn remove_tree(path: &str) -> bool {
    let mut stat = [0u32; 7];
    if lstat(path, &mut stat) != 0 {
        return false;
    }
    if stat[0] == 1 && stat[2] & 1 == 0 {
        let Ok(entries) = read_dir(path) else {
            return false;
        };
        for entry in entries {
            if entry.name != "." && entry.name != ".." {
                remove_tree(&alloc::format!("{}/{}", path.trim_end_matches('/'), entry.name));
            }
        }
    }
    unlink(path) == 0
}

/// Rename (move) a file or directory. Returns 0 on success, u32::MAX on error.
pub fn rename(old_path: &str, new_path: &str) -> u32 {
    let mut old_buf = [0u8; PATH_MAX + 1];
    let mut new_buf = [0u8; PATH_MAX + 1];
    prepare_path(old_path, &mut old_buf);
    prepare_path(new_path, &mut new_buf);
    sys_err(syscall2(
        SYS_RENAME,
        old_buf.as_ptr() as u64,
        new_buf.as_ptr() as u64,
    ))
}

/// Move a file, folder or link to a name that is still free. Nothing is ever
/// replaced, and no link is followed, also none on the way. The error is a
/// number of Linux: 17 the name is taken, 18 the caller has to copy, because
/// the names are on different volumes or differ in their protection.
pub fn rename_new(old_path: &str, new_path: &str) -> Result<(), i32> {
    let mut old_buf = [0u8; PATH_MAX + 1];
    let mut new_buf = [0u8; PATH_MAX + 1];
    prepare_path(old_path, &mut old_buf);
    prepare_path(new_path, &mut new_buf);
    match syscall2(SYS_RENAME_NEW, old_buf.as_ptr() as u64, new_buf.as_ptr() as u64) as i32 {
        0 => Ok(()),
        error => Err(-error),
    }
}

/// Truncate a file to zero length. Returns 0 on success, u32::MAX on error.
pub fn truncate(path: &str) -> u32 {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut buf);
    sys_err(syscall1(SYS_TRUNCATE, buf.as_ptr() as u64))
}

// Seek whence constants
pub const SEEK_SET: u32 = 0;
pub const SEEK_CUR: u32 = 1;
pub const SEEK_END: u32 = 2;

/// Seek within an open file. Returns the full 64-bit position, or None on error.
pub fn lseek64(fd: u32, offset: i64, whence: u32) -> Option<u64> {
    let mut position = 0u64;
    let status = syscall4(
        SYS_LSEEK64,
        fd as u64,
        offset as u64,
        whence as u64,
        &mut position as *mut u64 as u64,
    );
    (status == 0).then_some(position)
}

/// Seek using the legacy signed 32-bit offset interface.
pub fn lseek(fd: u32, offset: i32, whence: u32) -> u32 {
    sys_err(syscall3(
        SYS_LSEEK,
        fd as u64,
        offset as i64 as u64,
        whence as u64,
    ))
}

/// Get file information by fd. Returns 0 on success.
/// Writes [type:u32, size:u32, position:u32, mtime:u32] to stat_buf.
pub fn fstat(fd: u32, stat_buf: &mut [u32; 4]) -> u32 {
    sys_err(syscall2(SYS_FSTAT, fd as u64, stat_buf.as_mut_ptr() as u64))
}

/// Resize an open file to `length` bytes. Returns 0 on success.
pub fn ftruncate(fd: u32, length: u32) -> u32 {
    sys_err(syscall2(SYS_FTRUNCATE, fd as u64, length as u64))
}

/// Get current working directory. Returns length or u32::MAX on error.
pub fn getcwd(buf: &mut [u8]) -> u32 {
    sys_err(syscall2(
        SYS_GETCWD,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ))
}

/// Change current working directory. Returns 0 on success, u32::MAX on error.
pub fn chdir(path: &str) -> u32 {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut buf);
    sys_err(syscall1(SYS_CHDIR, buf.as_ptr() as u64))
}

/// Check if fd refers to a terminal. Returns 1 for tty, 0 otherwise.
pub fn isatty(fd: u32) -> u32 {
    syscall1(SYS_ISATTY, fd as u64)
}

/// Mount an ISO file, for the current user and only to read. `target` is a new
/// name in /Volumes. Returns the POSIX error number if that is not possible.
pub fn mount_image(target: &str, file: &str) -> Result<(), u32> {
    let (mut target_buf, mut file_buf) = ([0u8; PATH_MAX + 1], [0u8; PATH_MAX + 1]);
    // A shortened path would name another file.
    if target.len() > PATH_MAX || !file.starts_with('/') || file.len() > PATH_MAX {
        return Err(22);
    }
    target_buf[..target.len()].copy_from_slice(target.as_bytes());
    file_buf[..file.len()].copy_from_slice(file.as_bytes());
    match syscall3(SYS_MOUNT, target_buf.as_ptr() as u64, file_buf.as_ptr() as u64, 1) as i32 {
        error if error < 0 => Err(error.unsigned_abs()),
        _ => Ok(()),
    }
}

/// Mount a filesystem.
/// `mount_path`: where to mount (e.g. "/mnt/cdrom0")
/// `device`: device path (e.g. "/dev/cdrom0")
/// `fs_type`: filesystem type (0=fat, 1=iso9660)
/// Returns 0 on success, u32::MAX on error.
pub fn mount(mount_path: &str, device: &str, fs_type: u32) -> u32 {
    let mut mp_buf = [0u8; PATH_MAX + 1];
    prepare_path(mount_path, &mut mp_buf);

    // Device string is NOT a file path — do not resolve relative to CWD.
    // It can be a numeric device ID ("3") or a network path ("//server/share").
    let mut dev_buf = [0u8; 257];
    let dev_len = device.len().min(256);
    dev_buf[..dev_len].copy_from_slice(&device.as_bytes()[..dev_len]);
    dev_buf[dev_len] = 0;

    sys_err(syscall3(
        SYS_MOUNT,
        mp_buf.as_ptr() as u64,
        dev_buf.as_ptr() as u64,
        fs_type as u64,
    ))
}

/// Unmount a filesystem.
/// `mount_path`: the mount point to unmount (e.g. "/mnt/cdrom0")
/// Returns 0 on success, u32::MAX on error.
pub fn umount(mount_path: &str) -> u32 {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(mount_path, &mut buf);
    sys_err(syscall1(SYS_UMOUNT, buf.as_ptr() as u64))
}

/// Flush all filesystem metadata and storage write caches to disk.
pub fn sync() {
    syscall0(SYS_SYNC);
}

/// Flush deferred metadata for a specific open file to disk.
/// Similar to POSIX fsync() — ensures all data and metadata for the file
/// referenced by `fd` is written to persistent storage.
pub fn fsync(fd: i32) -> bool {
    syscall1(SYS_FSYNC, fd as u64) == 0
}

/// List all mount points. Writes tab-separated "path\tfstype\tdev_id\n" entries
/// to `buf`. `dev_id` is the decimal block-device ID (same space as
/// `sys::disk_list`) or `0` for pseudo-mounts (smb, fuse, devfs).
/// Returns bytes written, or u32::MAX on error.
pub fn list_mounts(buf: &mut [u8]) -> u32 {
    sys_err(syscall2(
        SYS_LIST_MOUNTS,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ))
}

/// Filesystem statistics returned by [`statfs`].
pub struct StatFs {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
}

/// Get filesystem statistics for a mount point (e.g. "/", "/mnt/cdrom0").
/// Returns `None` if the path is not a valid mount point.
pub fn statfs(path: &str) -> Option<StatFs> {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    let mut out = [0u8; 24];
    let ret = syscall3(
        SYS_STATFS,
        path_buf.as_ptr() as u64,
        path.len() as u64,
        out.as_mut_ptr() as u64,
    );
    if ret == u32::MAX {
        return None;
    }
    Some(StatFs {
        total_bytes: u64::from_le_bytes(out[0..8].try_into().unwrap()),
        used_bytes: u64::from_le_bytes(out[8..16].try_into().unwrap()),
        free_bytes: u64::from_le_bytes(out[16..24].try_into().unwrap()),
    })
}

/// Change file permissions with Unix bits such as `0o600`. Returns 0 on success.
pub fn chmod_unix(path: &str, bits: u16) -> u32 {
    let mut info = [0u32; 7];
    if stat(path, &mut info) != 0 {
        return u32::MAX;
    }
    chmod(path, crate::posix::encode(bits, info[0] == 1))
}

/// Change file permissions with a stored mode: native bits (`0xF11`) or the
/// result of `posix::encode`. For Unix bits use [`chmod_unix`].
/// Returns 0 on success.
pub fn chmod(path: &str, mode: u16) -> u32 {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    sys_err(syscall2(SYS_CHMOD, path_buf.as_ptr() as u64, mode as u64))
}

/// Set when a file was last changed, in seconds since 1970 (UTC). 0 means now.
/// Only the owner and root may do it. A symbolic link is not followed.
/// Returns 0 on success.
pub fn set_modified(path: &str, seconds: u32) -> u32 {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    sys_err(syscall2(SYS_SET_FILE_TIME, path_buf.as_ptr() as u64, seconds as u64))
}

/// Change file owner (root only). Returns 0 on success.
pub fn chown(path: &str, uid: u16, gid: u16) -> u32 {
    let mut path_buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut path_buf);
    sys_err(syscall3(
        SYS_CHOWN,
        path_buf.as_ptr() as u64,
        uid as u64,
        gid as u64,
    ))
}

// =========================================================================
// High-level types — Read/Write traits, File, DirEntry, ReadDir
// =========================================================================

use crate::error;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const READ_TO_END_CHUNK: usize = 128 * 1024;

/// Trait for types that can read bytes.
pub trait Read {
    /// Read some bytes into `buf`. Returns the number of bytes read (0 = EOF).
    fn read(&mut self, buf: &mut [u8]) -> error::Result<usize>;

    /// Read all bytes until EOF into a `Vec<u8>`.
    fn read_to_end(&mut self, out: &mut Vec<u8>) -> error::Result<usize> {
        let mut total = 0;
        loop {
            let start = out.len();
            out.resize(start + READ_TO_END_CHUNK, 0);
            let n = match self.read(&mut out[start..]) {
                Ok(n) => n,
                Err(e) => {
                    out.truncate(start);
                    return Err(e);
                }
            };
            out.truncate(start + n);
            if n == 0 {
                break;
            }
            total += n;
        }
        Ok(total)
    }

    /// Read all bytes until EOF into a `String`.
    fn read_to_string(&mut self, out: &mut String) -> error::Result<usize> {
        let mut bytes = Vec::new();
        let n = self.read_to_end(&mut bytes)?;
        // Best-effort UTF-8 — replace invalid sequences
        let s = String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(&e.into_bytes()).into_owned());
        out.push_str(&s);
        Ok(n)
    }
}

/// Trait for types that can write bytes.
pub trait Write {
    /// Write some bytes from `buf`. Returns the number of bytes written.
    fn write(&mut self, buf: &[u8]) -> error::Result<usize>;

    /// Write all bytes from `buf`, retrying until complete.
    fn write_all(&mut self, mut buf: &[u8]) -> error::Result<()> {
        while !buf.is_empty() {
            let n = self.write(buf)?;
            if n == 0 {
                return Err(error::Error::BrokenPipe);
            }
            buf = &buf[n..];
        }
        Ok(())
    }

    /// Flush any buffered data. Default is a no-op.
    fn flush(&mut self) -> error::Result<()> {
        Ok(())
    }
}

/// An open file handle with RAII (auto-close on drop).
pub struct File {
    fd: u32,
}

impl File {
    /// Open an existing file for reading.
    pub fn open(path: &str) -> error::Result<File> {
        let fd = open(path, 0);
        if fd == u32::MAX {
            // Re-do the syscall to get the actual errno
            let mut buf = [0u8; PATH_MAX + 1];
            prepare_path(path, &mut buf);
            let raw = syscall3(SYS_OPEN, buf.as_ptr() as u64, 0, 0);
            return Err(error::Error::from_errno(-(raw as i32) as u32));
        }
        Ok(File { fd })
    }

    /// Create a new file (or truncate existing) for writing.
    pub fn create(path: &str) -> error::Result<File> {
        let flags = O_WRITE | O_CREATE | O_TRUNC;
        let fd = open(path, flags);
        if fd == u32::MAX {
            let mut buf = [0u8; PATH_MAX + 1];
            prepare_path(path, &mut buf);
            let raw = syscall3(SYS_OPEN, buf.as_ptr() as u64, flags as u64, 0);
            return Err(error::Error::from_errno(-(raw as i32) as u32));
        }
        Ok(File { fd })
    }

    /// Open a file with explicit flags.
    pub fn open_with(path: &str, flags: u32) -> error::Result<File> {
        let fd = open(path, flags);
        if fd == u32::MAX {
            let mut buf = [0u8; PATH_MAX + 1];
            prepare_path(path, &mut buf);
            let raw = syscall3(SYS_OPEN, buf.as_ptr() as u64, flags as u64, 0);
            // It may work the second time, for example when a lock got free.
            if raw as i32 >= 0 {
                return Ok(File { fd: raw as u32 });
            }
            return Err(error::Error::from_errno(-(raw as i32) as u32));
        }
        Ok(File { fd })
    }

    /// Get the raw file descriptor.
    pub fn fd(&self) -> u32 {
        self.fd
    }

    /// Close the file. Tells if written data has not arrived, which some file
    /// systems only know now. Dropping the file does not.
    pub fn finish(self) -> error::Result<()> {
        let closed = syscall1(SYS_CLOSE, self.fd as u64);
        core::mem::forget(self);
        error::Error::from_syscall(closed).map(|_| ())
    }

    pub(crate) fn put(&self, buf: &[u8]) -> error::Result<usize> {
        let written = syscall3(SYS_WRITE, self.fd as u64, buf.as_ptr() as u64, buf.len() as u64);
        error::Error::from_syscall(written).map(|n| n as usize)
    }

    /// Get file metadata via fstat.
    /// Returns `[type, size, position, mtime]`.
    pub fn metadata(&self) -> error::Result<[u32; 4]> {
        let mut stat_buf = [0u32; 4];
        let ret = fstat(self.fd, &mut stat_buf);
        if ret == u32::MAX {
            return Err(error::Error::NotFound);
        }
        Ok(stat_buf)
    }
}

impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> error::Result<usize> {
        let ret = read(self.fd, buf);
        if ret == u32::MAX {
            return Err(error::Error::NotFound);
        }
        Ok(ret as usize)
    }
}

impl Write for File {
    fn write(&mut self, buf: &[u8]) -> error::Result<usize> {
        self.put(buf)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        close(self.fd);
    }
}

/// Read an entire file into a `String`.
pub fn read_to_string(path: &str) -> error::Result<String> {
    // Replaces invalid sequences like `Read::read_to_string`
    Ok(String::from_utf8(read_to_vec(path)?)
        .unwrap_or_else(|e| String::from_utf8_lossy(&e.into_bytes()).into_owned()))
}

/// Read an entire file into a `Vec<u8>`.
/// The memory for a file of known size is right from the start. Filling it in
/// steps is faster than in one piece, because each step stays in the cache.
pub fn read_to_vec(path: &str) -> error::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let size = file.metadata().map_or(0, |meta| meta[1] as usize); // [type, size, position, ...]
    let mut v = Vec::new();
    if size > 0 {
        // The additional byte shows whether the file has grown meanwhile.
        let wanted = size + 1;
        v.reserve_exact(wanted);
        while v.len() < wanted {
            let start = v.len();
            v.resize(wanted.min(start + READ_TO_END_CHUNK), 0);
            let n = file.read(&mut v[start..])?;
            v.truncate(start + n);
            if n == 0 {
                return Ok(v);
            }
        }
    }
    // Files of the kernel do not state their size.
    file.read_to_end(&mut v)?;
    Ok(v)
}

/// Write bytes to a file, which may exist. If this fails, for example because
/// the disk is full, the file is as it was before.
pub fn write_bytes(path: &str, data: &[u8]) -> error::Result<()> {
    crate::file_ops::save(path, |path| {
        let mut file = File::create(path)?;
        file.write_all(data)?;
        file.finish()
    })
}

// =========================================================================
// Directory iteration
// =========================================================================

/// A single directory entry.
pub struct DirEntry {
    /// Entry name.
    pub name: String,
    /// Entry type: 0 = file, 1 = directory, 2 = symlink.
    pub file_type: u8,
    /// Whether this entry is a symbolic link.
    pub is_symlink: bool,
    /// File size in bytes.
    pub size: u64,
}

impl DirEntry {
    /// Returns true if this entry is a directory.
    pub fn is_dir(&self) -> bool {
        self.file_type == 1
    }

    /// Returns true if this entry is a regular file.
    pub fn is_file(&self) -> bool {
        self.file_type == 0
    }
}

/// Iterator over directory entries.
pub struct ReadDir {
    entries: Vec<DirEntry>,
    index: usize,
}

impl Iterator for ReadDir {
    type Item = DirEntry;

    fn next(&mut self) -> Option<DirEntry> {
        if self.index < self.entries.len() {
            let i = self.index;
            self.index += 1;
            // Move out of the vec by swapping with a dummy
            Some(core::mem::replace(
                &mut self.entries[i],
                DirEntry {
                    name: String::new(),
                    file_type: 0,
                    is_symlink: false,
                    size: 0,
                },
            ))
        } else {
            None
        }
    }
}

/// Read directory entries and return an iterator.
pub fn read_dir(path: &str) -> error::Result<ReadDir> {
    let mut empty = [];
    let expected = readdir_long(path, &mut empty);
    if expected == u32::MAX {
        return Err(error::Error::NotFound);
    }
    // Files can be added in between. A full buffer may have left some out.
    let mut room = expected as usize + 8;
    let (buf, count) = loop {
        let mut buf = vec![0u8; READDIR_LONG_ENTRY_SIZE * room];
        let count = readdir_long(path, &mut buf);
        if count == u32::MAX {
            return Err(error::Error::NotFound);
        }
        if (count as usize) < room {
            break (buf, count as usize);
        }
        room *= 2;
    };
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let base = i * READDIR_LONG_ENTRY_SIZE;
        if base + READDIR_LONG_ENTRY_SIZE > buf.len() {
            break;
        }
        let entry_type = buf[base];
        let flags = buf[base + 1];
        let name_len = u16::from_le_bytes([buf[base + 2], buf[base + 3]]) as usize;
        let size = u32::from_le_bytes([buf[base + 4], buf[base + 5], buf[base + 6], buf[base + 7]]);
        let name_start = base + 8;
        let name_end = (name_start + name_len).min(base + READDIR_LONG_ENTRY_SIZE);
        let name: String = core::str::from_utf8(&buf[name_start..name_end])
            .unwrap_or("")
            .into();
        let size = if size == u32::MAX && entry_type == 0 {
            full_size(&alloc::format!("{}/{}", path.trim_end_matches('/'), name), size)
        } else {
            size as u64
        };
        entries.push(DirEntry {
            name,
            file_type: entry_type,
            is_symlink: flags & 1 != 0,
            size,
        });
    }
    Ok(ReadDir { entries, index: 0 })
}

/// Private signed SMB mount (723). The caller must wipe the packed request
/// after the call. Header: 8-byte LE nonce, 4 IPv4 bytes. Body: NUL-separated
/// host, share, account and password (no trailing NUL).
pub fn mount_private_smb(request: &[u8]) -> u32 {
    sys_err(syscall2(SYS_SMB_MOUNT_PRIVATE, request.as_ptr() as u64, request.len() as u64))
}

/// As mount_private_smb, with an additional NUL followed by the folder
/// suffix (e.g. /link/team). Zero means mounted. A nonzero byte count
/// returns a signed DFS referral without a mount. Errors return None.
pub fn mount_private_smb_folder(request: &[u8], reply: &mut [u8]) -> Option<usize> {
    let n = syscall4(
        SYS_SMB_MOUNT_PRIVATE,
        request.as_ptr() as u64,
        request.len() as u64,
        reply.as_mut_ptr() as u64,
        reply.len() as u64,
    ) as usize;
    (n == 0 || (8..=reply.len().min(65536)).contains(&n)).then_some(n)
}

/// Enumerate SMB shares using a private IPC session. The request uses the
/// private SMB header, four credential fields, and a final NUL + @shares.
/// Returns the UTF-8 newline-separated reply size including its NUL terminator.
pub fn smb_shares(request:&[u8],reply:&mut[u8])->Option<usize>{
 let n=syscall4(SYS_SMB_MOUNT_PRIVATE,request.as_ptr()as u64,request.len()as u64,reply.as_mut_ptr()as u64,reply.len()as u64)as usize;
 (n>0&&n<=reply.len()).then_some(n)
}
