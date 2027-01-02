//! Large files that somebody has open while another one takes their place.
//! `move_to_store` made them objects without a name of their own. They become
//! versions after the last close. This is only known in memory: after a loss
//! of power meanwhile, that one version is missing.
use super::{hand_over::{is_complete, owner_of, Ticket}, *};

pub(super) struct Moved {
    mark: Mark,
    owner: u16,
    /// What it becomes, once another file has taken its place
    version: Option<Id>,
}

impl ExFatFs {
    /// The file with this entry set is an object now.
    pub(in crate::fs::exfat) fn history_moved(&mut self, object: u32, set: &[u8]) {
        if self.versions.enabled && is_complete(set) {
            let owner = owner_of(set);
            self.versions.moved.insert(object, Moved { mark: mark_of(set), owner, version: None });
        }
    }

    /// Like `take_over_history`, for a name that leads to an object.
    pub(super) fn take_over_object(&mut self, object: u32, set: &mut [u8]) {
        let only = self.link_count(object).is_ok_and(|names| names == 1);
        let Some(&Moved { mark, owner, .. }) = self.versions.moved.get(&object).filter(|_| only) else { return };
        let own = mark_of(set);
        let plain = ATTR_DIRECTORY | ATTR_SYMLINK | links::ATTR_LINK;
        if set[6..8] != owner.to_le_bytes() || u16::from_le_bytes([set[4], set[5]]) & plain != 0 {
            self.versions.replaced = (mark.0 != 0).then_some(mark.0);
            return;
        }
        let size = self.object(object).map_or(0, |file| file.data_length);
        let next = self.next_version(mark, owner, size, false);
        if let Some(instead) = next.and_then(|(_, instead)| instead) {
            self.remove_version(instead);
        }
        let version = next.map(|(id, _)| id);
        let mark = version.map_or(mark, |id| (id.0, id.1 as u16));
        if let Some(moved) = self.versions.moved.get_mut(&object) {
            moved.version = version;
        }
        self.inherit(set, mark, own);
    }

    /// The last name of an object is gone.
    pub(in crate::fs::exfat) fn object_deleted(&mut self, object: u32) {
        if self.link_count(object).is_ok_and(|names| names == 1) {
            if let Some(moved) = self.versions.moved.remove(&object) {
                self.forget_history(moved.mark.0);
            }
        }
    }

    /// The entry of the object is about to be removed, and nobody has it open.
    pub(in crate::fs::exfat) fn begin_object_version(&mut self, object: u32) -> Option<Ticket> {
        let id = self.versions.moved.remove(&object)?.version?;
        let place = self.place(self.shard(object).ok()?, &links::object_name(object)).ok()?;
        let found = place.found;
        let set = place.set().to_vec();
        if !is_complete(&set) || self.is_partly_valid(found.first_cluster) {
            return None;
        }
        self.record_version(id, &set, (found.first_cluster, found.contiguous, found.data_length), false)
    }

    /// Not for files that are deleted
    pub(super) fn forget_moved(&mut self, history: u32) {
        for moved in self.versions.moved.values_mut() {
            moved.version = moved.version.filter(|id| id.0 != history);
        }
    }
}
