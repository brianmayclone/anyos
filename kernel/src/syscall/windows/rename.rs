// SPDX-License-Identifier: MIT
//! SetFileInformationByHandle with FileRenameInfo: an open file gets another
//! name. Programs that save into a temporary file and put it in the place of
//! the old one do it this way, so that nobody else can exchange the file.
use super::{crt, files, sharing, WXE_DRIVE_C_ROOT, MAX_WXE_STRING};
use crate::fs::{file::{FileDescriptor, FileType}, vfs::{self, FsError}};
use crate::syscall::handlers::helpers;
use alloc::string::String;
use alloc::vec::Vec;

/// FILE_RENAME_INFO: BOOLEAN ReplaceIfExists, HANDLE RootDirectory, DWORD
/// FileNameLength in bytes, the name without a terminator.
fn request(data: u64, bytes: u32) -> Result<(bool, String), u32> {
    let (root, length) = if crt::is_pe32() { (4, 8) } else { (8, 16) };
    let name = length + 4;
    let bytes = bytes as usize;
    if bytes < name + 2 { return Err(24); } // ERROR_BAD_LENGTH
    // Read once: the program can change its memory at any time.
    let head = helpers::copy_user_bytes(data, name, name).ok_or(998u32)?;
    let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    if word(root) != 0 || (length - root == 8 && word(root + 4) != 0) {
        return Err(50); // a name relative to an open folder
    }
    let size = word(length) as usize;
    if size == 0 || size % 2 != 0 || size > bytes - name { return Err(87); }
    if size / 2 >= MAX_WXE_STRING { return Err(206); } // ERROR_FILENAME_EXCED_RANGE
    let text = helpers::copy_user_bytes(data + name as u64, size, size).ok_or(998u32)?;
    let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    if units.contains(&0) { return Err(123); }
    Ok((head[0] != 0, String::from_utf16(&units).map_err(|_| 123u32)?))
}

fn other_drive(name: &str) -> bool {
    let name = [r"\\?\", r"\??\", r"\\.\"].iter().find_map(|p| name.strip_prefix(p)).unwrap_or(name);
    matches!(name.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic() && !drive.eq_ignore_ascii_case(&b'C'))
}

/// The name that the file has now, whoever changed it.
fn present_name(id: FileDescriptor) -> Result<String, u32> {
    vfs::path_for_times(id, false).map_err(|e| if matches!(e, FsError::NotSupported) { 50u32 } else { 5 })
}

/// The rules of MoveFileExW hold for both names. The handle needs DELETE.
pub(super) fn by_handle(fd: u32, data: u64, bytes: u32) -> Result<u64, u32> {
    let (replace, name) = request(data, bytes)?;
    sharing::deletable(fd)?;
    if other_drive(&name) { return Err(17); } // ERROR_NOT_SAME_DEVICE
    let id = files::regular_file(fd).ok_or(50u32)?;
    // Somebody else can rename the file at the same time. The handle stands
    // for the file, not for its name, so this one is repeated.
    for _ in 0..16 {
        let old = present_name(id)?;
        match to(id, &old, &name, replace) {
            Err(2) if present_name(id)? != old => {}
            result => return result,
        }
    }
    Err(5)
}

fn to(id: FileDescriptor, old: &str, name: &str, replace: bool) -> Result<u64, u32> {
    files::may_edit(old, false)?;
    files::plain_file(old)?;
    let new = files::valid_path(name)?;
    if !new.starts_with(WXE_DRIVE_C_ROOT) { return Err(17); }
    files::may_edit(&new, true)?;
    if old == new { return Ok(1); }
    let same = old.eq_ignore_ascii_case(&new);
    // Nobody opens the new name before the handle has it.
    let _target = if same { None } else { Some(sharing::Reservation::deletion(&new)?) };
    if !same {
        match vfs::lstat(&new) {
            Ok(_) if !replace => return Err(183),
            Ok(st) if st.file_type == FileType::Directory => return Err(5),
            Ok(_) => files::plain_file(&new)?,
            Err(FsError::NotFound) => {}
            Err(e) => return Err(files::file_error(e)),
        }
        // As on Windows, an open file is not replaced, even if it shares deletion.
        if sharing::is_open(&new) { return Err(5); }
    }
    vfs::shm::rename_open(id, old, &new).map_err(files::file_error)?;
    sharing::renamed(old, &new);
    Ok(1)
}
