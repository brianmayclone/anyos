//! Pipes as files: `\\.\pipe\` is a directory with one entry per pipe name.
//! Programs look there to learn whether a server is up.
use super::{files, handles::{self, Object}, named_pipe, Spinlock};
use crate::fs::file::{DirEntry, FileType};
use alloc::{sync::Arc, vec::Vec};

const DIRECTORY: u32 = 0x10;
const NORMAL: u32 = 0x80;

fn entries() -> Vec<DirEntry> {
    let mut list: Vec<DirEntry> = Vec::new();
    for name in named_pipe::names() {
        // The size of an entry is the number of its instances.
        if let Some(entry) = list.iter_mut().find(|e| e.name.eq_ignore_ascii_case(&name)) {
            entry.size += 1;
            continue;
        }
        list.push(DirEntry {
            atime: 0,
            mtime_nsec: 0,
            dos_attrs: 0,
            mtime: 0,
            name,
            file_type: FileType::Regular,
            size: 1,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0xfff,
        });
    }
    list
}

fn normal(entry: &DirEntry) -> [u8; 36] {
    let mut data = [0u8; 36];
    data[..4].copy_from_slice(&NORMAL.to_le_bytes());
    data[32..].copy_from_slice(&(entry.size as u32).to_le_bytes());
    data
}

/// The start of WIN32_FIND_DATAW for `path`, or None if it is no pipe path.
/// Unlike an open, the query leaves a waiting instance to its client.
pub(super) fn attributes(path: &str) -> Option<Result<[u8; 36], u32>> {
    if !named_pipe::local(path) {
        return None;
    }
    let title = &path[9..];
    if title.is_empty() {
        let mut data = [0u8; 36];
        data[..4].copy_from_slice(&DIRECTORY.to_le_bytes());
        return Some(Ok(data));
    }
    let found = entries().into_iter().find(|e| e.name.eq_ignore_ascii_case(title));
    Some(found.map(|e| normal(&e)).ok_or(2))
}

/// The pipes that match the last part of `path`, or None if it is no pipe path.
pub(super) fn search(path: &str) -> Option<Result<files::CrtSearch, u32>> {
    if !named_pipe::local(path) {
        return None;
    }
    let mut list = entries();
    list.retain(|e| files::matches_name(&path[9..], &e.name));
    Some(if list.is_empty() { Err(2) } else { Ok(list.into_iter()) })
}

/// The place of a directory handle in the list, None before the first query
pub(super) type Listing = Spinlock<Option<files::CrtSearch>>;

/// Open the directory itself, or None if `path` names something in it.
pub(super) fn open(path: &str, creation: u64) -> Option<Result<u64, u32>> {
    if !named_pipe::local(path) || path.len() > 9 {
        return None;
    }
    if creation != super::OPEN_EXISTING {
        return Some(Err(5));
    }
    let object = Object::PipeDirectory(Arc::new(Spinlock::new(None)));
    Some(match handles::open_slot(object, Some(false)) {
        0 => Err(4),
        handle => Ok(handle),
    })
}

pub(super) fn listing(handle: u64) -> Option<Arc<Listing>> {
    if !handles::is_object_handle(handle) {
        return None;
    }
    match handles::lookup(handle)? {
        Object::PipeDirectory(listing) => Some(listing),
        _ => None,
    }
}

/// The modes of files::list_directory. Mode 2 yields no entry.
pub(super) fn next(listing: &Listing, mode: u64, pattern: Option<&str>) -> Result<Option<DirEntry>, u32> {
    if mode == 2 {
        listing.lock().as_mut().and_then(|l| l.next());
        return Ok(None);
    }
    let known = listing.lock().is_some();
    if mode == 1 || !known {
        let mut list = entries();
        if let Some(pattern) = pattern {
            list.retain(|e| files::in_expression(pattern, &e.name));
        }
        *listing.lock() = Some(list.into_iter());
    }
    let entry = listing.lock().as_ref().and_then(|l| l.as_slice().first().cloned());
    entry.map(Some).ok_or(18)
}
