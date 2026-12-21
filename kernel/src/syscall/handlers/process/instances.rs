//! Serialize bundle admission until the loader publishes its TID.
//! Dropping a reservation on a failed launch leaves no stale entry.
use crate::sync::mutex::{Mutex, MutexGuard};
use alloc::{string::String, vec::Vec};

// Retain the boundary in the identity. A root path may fold to the
// spelling of a case-sensitive submount without resolving to that mount.
#[derive(PartialEq, Eq, Debug)]
pub(super) struct Key(String, Option<usize>);

impl Key {
    pub(super) fn new(mut path: String, exfat_start: Option<usize>) -> Self {
        if let Some(start) = exfat_start {
            path[start..].make_ascii_lowercase();
        }
        Self(path, exfat_start)
    }
}

struct Entry {
    uid: u16,
    path: Key,
    tid: u32,
}

pub(super) struct Registry(Mutex<Vec<Entry>>);

pub(super) struct Reservation<'a> {
    entries: MutexGuard<'a, Vec<Entry>>,
    uid: u16,
    path: Key,
}

impl Registry {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub(super) fn reserve(
        &self,
        uid: u16,
        path: Key,
        mut live: impl FnMut(u32, u16) -> bool,
    ) -> Result<Reservation<'_>, u32> {
        let mut entries = self.0.lock();
        entries.retain(|entry| live(entry.tid, entry.uid));
        if let Some(entry) = entries.iter().find(|e| e.uid == uid && e.path == path) {
            return Err(entry.tid);
        }
        Ok(Reservation { entries, uid, path })
    }
}

impl Reservation<'_> {
    pub(super) fn publish(mut self, tid: u32) {
        self.entries.push(Entry {
            uid: self.uid,
            path: self.path,
            tid,
        });
    }
}
