// SPDX-License-Identifier: MIT
//! The file an OBJECT_ATTRIBUTES structure names: by a full path, or by a path
//! below the directory that `RootDirectory` holds open.

use super::{crt, files, map_fd_handle, read_unicode_string, read_user_u16, read_user_u64};
use super::{STATUS_INVALID_HANDLE, STATUS_INVALID_PARAMETER, STATUS_OBJECT_NAME_NOT_FOUND};
use alloc::string::String;

const STATUS_OBJECT_TYPE_MISMATCH: u32 = 0xC000_0024;
const STATUS_OBJECT_PATH_SYNTAX_BAD: u32 = 0xC000_003B;

pub(super) fn read(attributes: u64) -> Result<String, u32> {
    let field = |offset: u64| attributes.checked_add(offset).and_then(read_user_u64);
    if attributes == 0 {
        return Err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    let root = field(8).ok_or(STATUS_INVALID_PARAMETER)?;
    let name = field(16).ok_or(STATUS_INVALID_PARAMETER)?;
    if root == 0 {
        return read_unicode_string(name).ok_or(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    let mut path = directory(root)?;
    // An empty name opens the directory itself again.
    if name == 0 || read_user_u16(name) == Some(0) {
        return Ok(path);
    }
    let relative = read_unicode_string(name).ok_or(STATUS_OBJECT_NAME_NOT_FOUND)?;
    if relative.starts_with('\\') {
        return Err(STATUS_OBJECT_PATH_SYNTAX_BAD);
    }
    if !path.ends_with('\\') {
        path.push('\\');
    }
    path.push_str(&relative);
    Ok(path)
}

fn directory(handle: u64) -> Result<String, u32> {
    use crate::fs::{file::FileType, vfs};
    let slot = map_fd_handle(handle).and_then(files::regular_file).ok_or(STATUS_INVALID_HANDLE)?;
    match vfs::fstat(slot) {
        Ok((FileType::Directory, ..)) => {}
        Ok(_) => return Err(STATUS_OBJECT_TYPE_MISMATCH),
        Err(_) => return Err(STATUS_INVALID_HANDLE),
    }
    let native = vfs::get_fd_path(slot).map_err(|_| STATUS_INVALID_HANDLE)?;
    Ok(crt::native_to_dos_path(&native))
}
