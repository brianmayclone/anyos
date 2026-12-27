//! Files that only the kernel writes and trusts. Files in anyOS may be changed
//! by everyone unless their mode says otherwise, so these belong to root and
//! nobody else can open them.
use crate::fs::{file::{FileFlags, FileType}, vfs};
use alloc::vec::Vec;

/// Only the owner, root, may do anything.
const MODE: u16 = 0xf00;

fn protected(path: &str, kind: FileType) -> bool {
    let plain = vfs::lstat(path).is_ok_and(|s| !s.is_symlink && s.file_type == kind);
    plain && vfs::get_permissions(path).is_ok_and(|(uid, _, mode)| uid == 0 && mode & 0xff == 0)
}

pub fn read(folder: &str, path: &str) -> Option<Vec<u8>> {
    if !protected(folder, FileType::Directory) || !protected(path, FileType::Regular) {
        return None;
    }
    vfs::read_file_to_vec(path).ok()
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
