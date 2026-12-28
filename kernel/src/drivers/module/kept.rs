//! Files that only the kernel writes and trusts. Files in anyOS may be changed
//! by everyone unless their mode says otherwise, so these belong to root and
//! nobody else can open them.
use crate::fs::{file::{FileFlags, FileType}, vfs::{self, FsError}};
use alloc::vec::Vec;

/// Only the owner, root, may do anything.
const MODE: u16 = 0xf00;

fn protected(path: &str, kind: FileType) -> bool {
    let plain = vfs::lstat(path).is_ok_and(|s| !s.is_symlink && s.file_type == kind);
    plain && vfs::get_permissions(path).is_ok_and(|(uid, _, mode)| uid == 0 && mode & 0xff == 0)
}

/// It is there, but it cannot be read, or others could have changed it.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

/// None if it does not exist. Who writes the file anew has to know the
/// difference, or loses what is in it.
pub fn find(folder: &str, path: &str) -> Result<Option<Vec<u8>>, Unreadable> {
    // Also while it runs a call of a user who cannot enter the folder.
    let _internal = vfs::enter::Internal::begin();
    match vfs::lstat(path) {
        Err(FsError::NotFound) => return Ok(None),
        Err(_) => return Err(Unreadable),
        Ok(_) => {}
    }
    if !protected(folder, FileType::Directory) || !protected(path, FileType::Regular) {
        return Err(Unreadable);
    }
    vfs::read_file_to_vec(path).map(Some).map_err(|_| Unreadable)
}
pub fn read(folder: &str, path: &str) -> Option<Vec<u8>> {
    find(folder, path).ok().flatten()
}

/// True once it is on the disk.
pub fn write(folder: &str, path: &str, data: &[u8]) -> bool {
    let _internal = vfs::enter::Internal::begin();
    if vfs::lstat(folder).is_err() {
        let made = vfs::mkdir(folder).is_ok() && vfs::set_owner(folder, 0, 0).is_ok();
        if !made || vfs::set_mode(folder, MODE).is_err() {
            return false;
        }
    }
    if !protected(folder, FileType::Directory) {
        return false;
    }
    let Ok(fd) = vfs::open(path, FileFlags::CREATE_WRITE) else { return false };
    let mut rest = data;
    while !rest.is_empty() {
        match vfs::write(fd, rest) {
            Ok(n) if n > 0 => rest = &rest[n.min(rest.len())..],
            _ => break,
        }
    }
    let closed = vfs::close(fd).is_ok();
    let owned = vfs::set_owner(path, 0, 0).is_ok() && vfs::set_mode(path, MODE).is_ok();
    if !rest.is_empty() || !closed || !owned {
        return false;
    }
    vfs::sync_all();
    read(folder, path).is_some_and(|found| found == data)
}

/// Persist a one-boot selection before touching the device.
pub fn save(folder: &str, path: &str, bytes: &[u8]) -> bool {
    use crate::fs::{file::FileFlags, vfs};
    if !write(folder, path, bytes) {
        return false;
    }
    // Readback can hit the block cache. Require the error-reporting file
    // barrier, including the exFAT directory and the hardware write cache.
    let _internal = vfs::enter::Internal::begin();
    let Ok(fd) = vfs::open(path, FileFlags::READ_WRITE) else {
        return false;
    };
    let synced = vfs::fsync(fd).is_ok();
    vfs::close(fd).is_ok() && synced
}
