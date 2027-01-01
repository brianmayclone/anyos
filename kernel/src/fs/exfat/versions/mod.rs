//! Earlier contents of files. Design: `docs/filesystem-versions.md`.
use super::*;
use alloc::collections::VecDeque;

mod copy;
mod hand_over;
pub(crate) mod index;
mod pending;
mod policy;
mod reading;
mod recent;
mod replaced;
mod space;
mod store;
mod thinning;
mod update;
#[cfg(test)]
mod test;

pub(super) use hand_over::{mark_of, set_mark, Mark};
pub(crate) use index::Id;
pub(crate) use reading::{path_of, Usage, ROOT};
pub(crate) use update::kept_path;

pub(crate) const STORE: &str = ".anyos-versions";
const FOLDERS: usize = 16;
/// Part of the number of every history. No cluster has such a number, and
/// `recover_links` reads the same bytes of a half stored name as a cluster.
const HISTORY: u32 = 1 << 31;

#[derive(Clone, Copy)]
pub(crate) struct Settings {
    /// Changes so shortly after the last version belong to the same edit.
    pub(crate) merge_seconds: u32,
    pub(crate) largest_file: u64,
}

/// The file that a restored version replaces. It must still be the one whose
/// rights were checked.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Must {
    pub(crate) history: u32,
    /// User and group
    pub(crate) owner: (u16, u16),
    pub(crate) mode: u16,
}

/// The most versions. All of them are in memory.
struct Limits {
    file: usize,
    user: usize,
    volume: usize,
}

pub(super) struct Versions {
    enabled: bool,
    /// The caller wants a version of what the present operation replaces.
    keep: bool,
    /// The present rename has to make a version, or fail.
    pub(super) must: Option<Must>,
    /// The same for the next rename of a thread
    restoring: BTreeMap<u32, Must>,
    busy: bool,
    /// Settle what waits at the next chance, and when that was done last
    hurry: bool,
    settled: u64,
    settings: Settings,
    limits: Limits,
    folders: Vec<u32>,
    records: Option<pending::Records>,
    /// Places in there that still have to be cleared. Until then no change
    /// makes a version: its number could be the one in such a record.
    stale: Vec<usize>,
    index: index::Index,
    /// The next new history, and the first that is not reserved on the medium
    histories: (u32, u32),
    /// In the order of their passes
    waiting: VecDeque<hand_over::Waiting>,
    /// Objects of `.anyos-links` by their number
    moved: BTreeMap<u32, replaced::Moved>,
    rounds: thinning::Rounds,
    recent: Vec<recent::Renamed>,
    /// Histories of deleted files
    doomed: Vec<u32>,
    /// A history that ends when the present rename succeeds
    pub(super) replaced: Option<u32>,
    /// What `update_entry` writes together with the next change
    pub(super) assign: Option<Mark>,
}

impl Versions {
    pub(super) fn new() -> Self {
        Self {
            enabled: false,
            keep: false,
            must: None,
            restoring: BTreeMap::new(),
            busy: false,
            hurry: false,
            settled: 0,
            settings: Settings { merge_seconds: 60, largest_file: 1 << 30 },
            limits: Limits { file: 100, user: 50_000, volume: 100_000 },
            folders: Vec::new(),
            records: None,
            stale: Vec::new(),
            index: Default::default(),
            histories: (0, 0),
            waiting: VecDeque::new(),
            moved: BTreeMap::new(),
            rounds: Default::default(),
            recent: Vec::new(),
            doomed: Vec::new(),
            replaced: None,
            assign: None,
        }
    }

    pub(super) fn clusters(&self) -> u64 {
        self.index.clusters()
    }
}

impl ExFatFs {
    /// Do something that can replace the content of a file. The VFS knows the
    /// path and decides whether that content is worth keeping.
    pub(crate) fn keeping<T>(&mut self, keep: bool, change: impl FnOnce(&mut Self) -> T) -> T {
        if keep {
            self.room_for_records();
        }
        self.keeping_now(keep, change)
    }

    /// The same in the middle of a change
    fn keeping_now<T>(&mut self, keep: bool, change: impl FnOnce(&mut Self) -> T) -> T {
        self.versions.keep = keep;
        let result = change(self);
        self.versions.keep = false;
        result
    }

    /// Programs see versions as free space.
    pub(super) fn show_free(&self) {
        self.free_clusters_shared.store(self.free_or_versions(), AtomicOrdering::Relaxed);
    }

    pub(super) fn free_or_versions(&self) -> u64 {
        u64::from(self.free_clusters) + self.versions.clusters()
    }
}
