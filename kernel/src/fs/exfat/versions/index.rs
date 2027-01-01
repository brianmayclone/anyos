//! All versions of a volume in memory: whose they are, how old, how large.
//! Knows nothing of the disk.
use alloc::collections::{BTreeMap, BTreeSet};

/// The history of a file and the number of a version in it
pub(crate) type Id = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Version {
    pub(crate) first: u32,
    pub(crate) contiguous: bool,
    pub(crate) size: u64,
    pub(crate) clusters: u32,
    /// When the content was written, and when it became a version
    pub(crate) modified: u32,
    pub(crate) saved: u32,
    pub(crate) uid: u16,
    pub(crate) gid: u16,
    pub(crate) mode: u16,
}

#[derive(Default)]
struct Owner {
    clusters: u64,
    by_age: BTreeSet<(u32, Id)>,
}

#[derive(Default)]
pub(crate) struct Index {
    versions: BTreeMap<Id, Version>,
    owners: BTreeMap<u16, Owner>,
    clusters: u64,
}

impl Index {
    pub(crate) fn add(&mut self, id: Id, version: Version) {
        self.remove(id);
        let owner = self.owners.entry(version.uid).or_default();
        owner.clusters += u64::from(version.clusters);
        owner.by_age.insert((version.saved, id));
        self.clusters += u64::from(version.clusters);
        self.versions.insert(id, version);
    }

    pub(crate) fn remove(&mut self, id: Id) -> Option<Version> {
        let version = self.versions.remove(&id)?;
        self.clusters -= u64::from(version.clusters);
        if let Some(owner) = self.owners.get_mut(&version.uid) {
            owner.clusters -= u64::from(version.clusters);
            owner.by_age.remove(&(version.saved, id));
            if owner.by_age.is_empty() {
                self.owners.remove(&version.uid);
            }
        }
        Some(version)
    }

    pub(crate) fn get(&self, id: Id) -> Option<&Version> {
        self.versions.get(&id)
    }

    /// The versions of a file, the oldest first
    pub(crate) fn of(&self, history: u32) -> impl DoubleEndedIterator<Item = (u32, &Version)> {
        self.versions.range((history, 0)..=(history, u32::MAX)).map(|(&(_, number), version)| (number, version))
    }

    pub(crate) fn newest(&self, history: u32) -> Option<(u32, &Version)> {
        self.of(history).next_back()
    }

    /// The oldest version of the user whose versions take the most, so that
    /// nobody pushes out those of others
    pub(crate) fn oldest(&self) -> Option<Id> {
        let owner = self.owners.values().max_by_key(|owner| owner.clusters)?;
        owner.by_age.first().map(|&(_, id)| id)
    }

    /// Clusters of all versions
    pub(crate) fn clusters(&self) -> u64 {
        self.clusters
    }

    pub(crate) fn len(&self) -> usize {
        self.versions.len()
    }
}
