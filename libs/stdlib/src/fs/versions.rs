//! Earlier contents of files, which the system keeps when a file is changed.
//! Every function takes the path of the file: whoever may not read it gets no
//! versions either. Design: `docs/filesystem-versions.md`.
use super::*;
use crate::{error, vec, Vec};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    /// Names this version in the other functions
    pub id: u64,
    pub size: u64,
    /// When this content was written, in seconds since 1970 (UTC)
    pub modified: u64,
    /// When something else took its place
    pub saved: u64,
}

/// What versions take on a volume, in bytes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Free again as soon as somebody needs the space. Free space contains it.
    pub reclaimable: u64,
    /// In use, for example by programs that read them
    pub fixed: u64,
    pub versions: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    /// Changes so shortly after the last version belong to the same edit.
    pub merge_seconds: u32,
    /// Larger files have no versions.
    pub largest_file: u64,
}

fn call(op: u64, path: &str, b: u64, c: u64) -> error::Result<u32> {
    let mut buf = [0u8; PATH_MAX + 1];
    prepare_path(path, &mut buf);
    error::Error::from_syscall(syscall4(SYS_FILE_VERSIONS, op, buf.as_ptr() as u64, b, c))
}

fn word(data: &[u8], index: usize) -> u64 {
    let mut word = [0; 8];
    word.copy_from_slice(&data[index * 8..][..8]);
    u64::from_le_bytes(word)
}

/// All versions of a file, the newest first. Empty if it has none.
pub fn list(path: &str) -> error::Result<Vec<Version>> {
    let mut room = 32;
    loop {
        let mut data = vec![0u8; room * RECORD];
        let count = call(LIST, path, data.as_mut_ptr() as u64, data.len() as u64)? as usize;
        if count > room {
            room = count + 8;
            continue;
        }
        return Ok(data.chunks_exact(RECORD).take(count).map(|record| Version {
            id: word(record, 0), size: word(record, 1), modified: word(record, 2), saved: word(record, 3),
        }).collect());
    }
}

/// Open a version for reading. It stays while it is open.
pub fn open(path: &str, id: u64) -> error::Result<File> {
    call(OPEN, path, &id as *const u64 as u64, 0).map(|fd| File { fd })
}

/// Write a version to a new file, for programs that need a path.
pub fn copy_to(path: &str, id: u64, target: &str) -> error::Result<()> {
    let (mut from, mut to) = (open(path, id)?, File::create(target)?);
    let mut data = vec![0u8; 256 * 1024];
    loop {
        match from.read(&mut data)? {
            0 => break,
            n => to.write_all(&data[..n])?,
        }
    }
    if !fsync(to.fd() as i32) {
        return Err(error::Error::from_errno(5));
    }
    to.finish()
}

/// Give the file the content of a version. What it has now becomes a version
/// first. Nothing has changed after an error. Only for the owner and root.
pub fn restore(path: &str, id: u64) -> error::Result<()> {
    crate::file_ops::replace_by(path, |part| copy_to(path, id, part), |part| {
        let mut buf = [0u8; PATH_MAX + 1];
        prepare_path(part, &mut buf);
        call(RESTORE, path, buf.as_ptr() as u64, 0).map(|_| ())
    }).unwrap_or(Err(error::Error::from_errno(13)))
}

/// Remove a version, or all of them.
pub fn delete(path: &str, id: Option<u64>) -> error::Result<()> {
    let pointer = id.as_ref().map_or(0, |id| id as *const u64 as u64);
    call(DELETE, path, pointer, 0).map(|_| ())
}

/// For the volume of this path
pub fn usage(path: &str) -> error::Result<Usage> {
    let mut data = [0u8; 24];
    call(USAGE, path, data.as_mut_ptr() as u64, 0)?;
    Ok(Usage { reclaimable: word(&data, 0), fixed: word(&data, 1), versions: word(&data, 2) })
}

/// For the system volume, only for root
pub fn configure(settings: &Settings) -> error::Result<()> {
    let mut data = [0u8; 16];
    data[..4].copy_from_slice(&u32::from(settings.enabled).to_le_bytes());
    data[4..8].copy_from_slice(&settings.merge_seconds.to_le_bytes());
    data[8..].copy_from_slice(&settings.largest_file.to_le_bytes());
    let result = syscall4(SYS_FILE_VERSIONS, SETTINGS, data.as_ptr() as u64, data.len() as u64, 0);
    error::Error::from_syscall(result).map(|_| ())
}

/// Move a system file into the copy `group` of an update, as number `index`.
/// It is on the disk when this returns, and repeating it does nothing. After
/// an interruption repeat it for all files before `drop_group`. The three
/// functions are for the update only, which runs as root.
pub fn keep(path: &str, group: u32, index: u32) -> error::Result<()> {
    call(KEEP, path, group.into(), index.into()).map(|_| ())
}

/// Move it back over what is at `path` now. `NotFound` if the copy does not
/// have it, which is so as well when it is back already.
pub fn put_back(path: &str, group: u32, index: u32) -> error::Result<()> {
    call(PUT_BACK, path, group.into(), index.into()).map(|_| ())
}

/// Remove the whole copy on the volume of `path`. Fine if there is none.
pub fn drop_group(path: &str, group: u32) -> error::Result<()> {
    call(DROP, path, group.into(), 0).map(|_| ())
}
