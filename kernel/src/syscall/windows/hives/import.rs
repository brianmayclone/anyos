//! Takes over the registry of older versions, which was a folder for each key
//! and a file for each value. The folders stay as they are. Interrupted, it
//! begins again: the new file counts only when it is complete.
use super::disk::Disk;
use crate::fs::file::FileType;
use crate::fs::vfs::{self, FsError};
use alloc::{format, string::String, vec, vec::Vec};
use libregstore::PART;

/// Seconds since 1970 as a time of Windows
fn filetime(seconds: u32) -> u64 { (u64::from(seconds) + 11_644_473_600) * 10_000_000 }

/// Copies the hives in `folder` for which `ours` holds. Returns how many keys
/// and values that were, and how many entries had to stay behind.
pub(super) fn import(disk: &Disk, folder: &str, ours: impl Fn(&str) -> bool) -> Result<[u32; 3], u32> {
    let mut count = [0; 3];
    let list = |path: &str| match vfs::read_dir(path) {
        Ok(entries) => Ok(entries),
        Err(FsError::NotFound) => Ok(Vec::new()),
        Err(_) => Err(1016u32),
    };
    // Folder and key
    let mut open: Vec<(String, String)> = vec![];
    for hive in list(folder)? {
        if hive.file_type == FileType::Directory && ours(&hive.name) {
            open.push((format!("{folder}/{}", hive.name), format!("K{}", hive.name)));
        }
    }
    let make = |key: &str, time: u32| match disk.change(0, || disk.commit(), |h| h.make(key.as_bytes(), filetime(time))) {
        Ok(()) | Err(183) => Ok(()),
        Err(e) => Err(e),
    };
    for (_, key) in &open {
        make(key, 0)?;
    }
    while let Some((folder, key)) = open.pop() {
        for entry in list(&folder)? {
            let (path, name) = (format!("{folder}/{}", entry.name), format!("{key}\\{}", entry.name));
            let kind = entry.name.as_bytes().first().copied();
            let directory = entry.file_type == FileType::Directory;
            let result = match kind {
                _ if entry.name.len() > PART || entry.is_symlink => Err(123),
                Some(b'K') if directory => make(&name, entry.mtime).map(|_| {
                    count[0] += 1;
                    open.push((path, name));
                }),
                Some(b'V' | b'S') if !directory => {
                    let bytes = vfs::read_file_to_vec(&path).map_err(|_| 1016u32)?;
                    let time = filetime(entry.mtime);
                    disk.change(bytes.len(), || disk.commit(), |h| h.put(name.as_bytes(), [&bytes, &[]], false, time))
                        .map(|_| count[1] += 1)
                }
                _ => Err(123),
            };
            match result {
                Ok(()) => {}
                // Not an entry of the registry, or none that it can hold
                Err(123 | 87) => {
                    count[2] += 1;
                    crate::serial_println!("wxe registry: '{}/{}' stays behind", folder_name(&key), entry.name);
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok(count)
}
/// How many keys and values below `folder` changed after `time`. That happens
/// when somebody went back to an older version of the system for a while.
pub(super) fn later(folder: String, time: u64) -> u32 {
    let (mut open, mut count) = (vec![folder], 0);
    while let Some(folder) = open.pop() {
        for entry in vfs::read_dir(&folder).unwrap_or_default() {
            count += u32::from(filetime(entry.mtime) > time);
            if entry.file_type == FileType::Directory && !entry.is_symlink {
                open.push(format!("{folder}/{}", entry.name));
            }
        }
    }
    count
}
fn folder_name(key: &str) -> &str { key.rsplit('\\').next().unwrap_or(key) }
