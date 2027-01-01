//! SYS_FILE_VERSIONS: earlier contents of files. The checks are in
//! `fs::vfs::versions`, the operations in `docs/filesystem-versions.md`.
use super::helpers::*;
use crate::fs::exfat::versions::{Id, Settings};
use crate::fs::vfs::{self, versions, FsError};

const LIST: u64 = 1;
const OPEN: u64 = 2;
const RESTORE: u64 = 3;
const DELETE: u64 = 4;
const SETTINGS: u64 = 5;
const USAGE: u64 = 6;
const KEEP: u64 = 7;
const PUT_BACK: u64 = 8;
const DROP: u64 = 9;
const RECORD: usize = 32;

pub fn sys_file_versions(op: u64, a: u64, b: u64, c: u64) -> u32 {
    let result = match op {
        LIST => list(a, b, c),
        OPEN => open(a, b),
        RESTORE => path(b).and_then(|new| {
            let path = path(a)?;
            versions::restore(&path, &new)?;
            crate::syscall::linux::invalidate_native_paths(&[&path, &new]);
            Ok(0)
        }),
        DELETE => path(a).and_then(|path| versions::delete(&path, if b == 0 { None } else { Some(id(b)?) })).map(|()| 0),
        SETTINGS => configure(a, b),
        USAGE => usage(a, b),
        KEEP | PUT_BACK => keep(a, b, c, op == PUT_BACK),
        DROP => drop_group(a, b),
        _ => Err(FsError::NotSupported),
    };
    result.unwrap_or_else(fs_err)
}

fn path(ptr: u64) -> Result<alloc::string::String, FsError> {
    read_user_str_safe(ptr).filter(|path| !path.is_empty()).map(resolve_path).ok_or(FsError::InvalidPath)
}

fn id(ptr: u64) -> Result<Id, FsError> {
    let id = u64::from_le_bytes(read_user_array(ptr).ok_or(FsError::InvalidPath)?);
    Ok(((id >> 32) as u32, id as u32))
}

/// Returns how many there are, also if not all fit.
fn list(name: u64, out: u64, bytes: u64) -> Result<u32, FsError> {
    let all = versions::list(&path(name)?)?;
    let mut data = alloc::vec::Vec::new();
    for ((history, number), version) in all.iter().take(bytes as usize / RECORD) {
        let id = u64::from(*history) << 32 | u64::from(*number);
        for value in [id, version.size, version.modified.into(), version.saved.into()] {
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    if !data.is_empty() && !copy_to_user_bytes(out, &data, data.len()) {
        return Err(FsError::InvalidPath);
    }
    Ok(all.len() as u32)
}

fn open(name: u64, version: u64) -> Result<u32, FsError> {
    let global_id = versions::open(&path(name)?, id(version)?)?;
    let kind = crate::fs::fd_table::FdKind::File { global_id };
    crate::task::scheduler::current_fd_alloc(kind).ok_or_else(|| {
        vfs::decref(global_id);
        FsError::TooManyOpenFiles
    })
}

/// For the system itself: root without a restriction, and not from Linux
fn system_only() -> Result<(), FsError> {
    let (uid, _, restriction) = crate::task::scheduler::current_thread_credentials();
    if uid != 0 || !restriction.is_none() || crate::task::scheduler::current_thread_abi().is_linux() {
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

fn number(value: u64) -> Result<u32, FsError> {
    u32::try_from(value).map_err(|_| FsError::InvalidPath)
}

fn keep(name: u64, group: u64, index: u64, back: bool) -> Result<u32, FsError> {
    system_only()?;
    let path = path(name)?;
    versions::update::keep(&path, number(group)?, number(index)?, back)?;
    crate::syscall::linux::invalidate_native_paths(&[&path]);
    Ok(0)
}

fn drop_group(name: u64, group: u64) -> Result<u32, FsError> {
    system_only()?;
    versions::update::drop_group(&path(name)?, number(group)?)?;
    Ok(0)
}

fn configure(ptr: u64, bytes: u64) -> Result<u32, FsError> {
    system_only()?;
    let data: [u8; 16] = read_user_array(ptr).filter(|_| bytes >= 16).ok_or(FsError::InvalidPath)?;
    let word = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    versions::configure(word(0) != 0, Settings {
        merge_seconds: word(4),
        largest_file: u64::from(word(8)) | u64::from(word(12)) << 32,
    })?;
    Ok(0)
}

fn usage(name: u64, out: u64) -> Result<u32, FsError> {
    let usage = versions::usage(&path(name)?)?;
    let mut data = [0; 24];
    for (place, value) in data.chunks_exact_mut(8).zip([usage.reclaimable, usage.fixed, usage.versions]) {
        place.copy_from_slice(&value.to_le_bytes());
    }
    if copy_to_user_bytes(out, &data, data.len()) { Ok(0) } else { Err(FsError::InvalidPath) }
}
