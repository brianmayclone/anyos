//! All versions of a volume in memory: whose they are, how old, how large.
//! Knows nothing of the disk.
use super::policy::{Policy, Thinning};
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};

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

/// A version that a program has open. It counts for nobody and stays.
#[derive(Default)]
struct Pin {
    /// Calls that are just opening it
    opening: u32,
    /// Goes up with every one of them
    state: u64,
    /// To be removed once it is closed
    gone: bool,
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
    pins: BTreeMap<Id, Pin>,
    /// How many each user has, with the open ones
    numbers: BTreeMap<u16, usize>,
    clusters: u64,
}

impl Index {
    pub(crate) fn add(&mut self, id: Id, version: Version) {
        self.remove(id);
        self.count(id, &version);
        if let Some(old) = self.versions.insert(id, version) {
            self.one_less(old.uid);
        }
        *self.numbers.entry(version.uid).or_default() += 1;
    }

    fn one_less(&mut self, user: u16) {
        if let Some(number) = self.numbers.get_mut(&user) {
            *number -= 1;
            if *number == 0 { self.numbers.remove(&user); }
        }
    }

    fn count(&mut self, id: Id, version: &Version) {
        let owner = self.owners.entry(version.uid).or_default();
        owner.clusters += u64::from(version.clusters);
        owner.by_age.insert((version.saved, id));
        self.clusters += u64::from(version.clusters);
    }

    /// None if it is open. Then `unpin` tells when to do it again.
    pub(crate) fn remove(&mut self, id: Id) -> Option<Version> {
        if let Some(pin) = self.pins.get_mut(&id) {
            pin.gone = true;
            return None;
        }
        let version = self.versions.remove(&id)?;
        self.uncount(id, &version);
        self.one_less(version.uid);
        Some(version)
    }

    fn uncount(&mut self, id: Id, version: &Version) {
        self.clusters -= u64::from(version.clusters);
        if let Some(owner) = self.owners.get_mut(&version.uid) {
            owner.clusters -= u64::from(version.clusters);
            owner.by_age.remove(&(version.saved, id));
            if owner.by_age.is_empty() {
                self.owners.remove(&version.uid);
            }
        }
    }

    pub(crate) fn pin(&mut self, id: Id) {
        let Some(version) = self.versions.get(&id).copied() else { return };
        if !self.pins.contains_key(&id) {
            self.uncount(id, &version);
        }
        let pin = self.pins.entry(id).or_default();
        pin.opening += 1;
        pin.state += 1;
    }

    /// Nobody can remove it until the next mount.
    pub(crate) fn fix(&mut self, id: Id) {
        self.pin(id);
    }

    pub(crate) fn opened(&mut self, id: Id) {
        if let Some(pin) = self.pins.get_mut(&id) {
            pin.opening -= 1;
        }
    }

    pub(crate) fn pinned(&self) -> Vec<(Id, u64)> {
        self.pins.iter().filter(|(_, pin)| pin.opening == 0).map(|(&id, pin)| (id, pin.state)).collect()
    }

    /// Nobody has it open, if it was not opened since `state`. Returns whether
    /// it has to be removed now.
    pub(crate) fn unpin(&mut self, id: Id, state: u64) -> bool {
        if !self.pins.get(&id).is_some_and(|pin| pin.opening == 0 && pin.state == state) {
            return false;
        }
        let gone = self.pins.remove(&id).is_some_and(|pin| pin.gone);
        if let Some(version) = self.versions.get(&id).copied() {
            self.count(id, &version);
        }
        gone
    }

    pub(crate) fn is_pinned(&self, id: Id) -> bool {
        self.pins.contains_key(&id)
    }

    pub(crate) fn is_gone(&self, id: Id) -> bool {
        self.pins.get(&id).is_some_and(|pin| pin.gone)
    }

    pub(crate) fn pinned_clusters(&self) -> u64 {
        self.pins.keys().filter_map(|id| self.versions.get(id)).map(|version| u64::from(version.clusters)).sum()
    }

    /// The next one to remove of a file that is gone. None if only open ones
    /// are left, which then go when they are closed.
    pub(crate) fn removable(&mut self, history: u32) -> Option<u32> {
        for (_, pin) in self.pins.range_mut((history, 0)..=(history, u32::MAX)) {
            pin.gone = true;
        }
        let number = self.of(history).map(|(number, _)| number).find(|&number| !self.is_pinned((history, number)));
        number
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

    /// When the last version was made
    pub(crate) fn latest(&self) -> u64 {
        self.versions.values().map(|version| version.saved.into()).max().unwrap_or(0)
    }

    /// What `policy` does not keep, with its time
    pub(crate) fn superfluous(&self, now: u64, policy: Policy) -> Vec<(u32, Id)> {
        let (mut found, mut file) = (Vec::new(), Vec::new());
        let mut all = self.versions.iter().rev().peekable();
        while let Some((&id, version)) = all.next() {
            file.push((version.saved, id));
            if all.peek().is_some_and(|(next, _)| next.0 == id.0) {
                continue;
            }
            // By time, as the clock can have been set back
            file.sort_unstable_by(|a, b| b.cmp(a));
            let mut thinning = Thinning::new(now, policy);
            found.extend(file.drain(..).filter(|&(saved, id)| !thinning.keep(saved.into()) && !self.is_pinned(id)));
        }
        found
    }

    /// The oldest version of a file that can be removed
    pub(crate) fn oldest_of(&self, history: u32) -> Option<Id> {
        self.of(history).map(|(number, _)| (history, number)).find(|&id| !self.is_pinned(id))
    }

    /// Without those that are open
    pub(crate) fn oldest_by(&self, user: u16) -> Option<Id> {
        self.owners.get(&user)?.by_age.first().map(|&(_, id)| id)
    }

    pub(crate) fn count_by(&self, user: u16) -> usize {
        self.numbers.get(&user).copied().unwrap_or(0)
    }

    /// Clusters of all versions
    pub(crate) fn clusters(&self) -> u64 {
        self.clusters
    }

    pub(crate) fn len(&self) -> usize {
        self.versions.len()
    }
}
