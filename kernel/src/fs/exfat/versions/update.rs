//! Files that an update replaces. They wait in the store until the new system
//! has started, or go back. They are no versions: nobody reclaims them.
//!
//! An interrupted rename can leave both names of one file (#2445). Here the
//! clusters of such a file are never released with the first of the names.
use super::{super::rename::Place, *};
use alloc::format;

const FOLDER: &str = "u";

fn folder_name(group: u32) -> String {
    format!("{group:08x}")
}

fn file_name(index: u32) -> String {
    format!("{index:08x}")
}

/// Where a file is, from the root of the volume on
pub(crate) fn kept_path(group: u32, index: u32) -> String {
    format!("{ROOT}{FOLDER}/{}/{}", folder_name(group), file_name(index))
}

/// Two names of one file, as an interrupted rename leaves them. Empty files
/// have no clusters to tell: if all else is equal, one is as good as the other.
fn same_file(a: &Place, b: &Place) -> bool {
    let (x, y) = (&a.found, &b.found);
    if x.link().is_some() || y.link().is_some() {
        return x.link() == y.link();
    }
    x.first_cluster == y.first_cluster
        && (x.first_cluster >= 2 || x.data_length == 0 && y.data_length == 0 && a.set()[4..25] == b.set()[4..25]
            && mark_of(a.set()) == mark_of(b.set()))
}

impl ExFatFs {
    /// The folder of a group, and the one it is in
    pub(super) fn update_folder(&self, group: u32) -> Result<Option<(u32, u32)>, FsError> {
        let Some(store) = self.child_dir(self.root_cluster, STORE)? else { return Ok(None) };
        let Some(all) = self.child_dir(store, FOLDER)? else { return Ok(None) };
        Ok(self.child_dir(all, &folder_name(group))?.map(|folder| (folder, all)))
    }

    fn file_at(&self, folder: u32, name: &str) -> Result<Option<Place>, FsError> {
        match self.place(folder, name) {
            Ok(place) if place.found.attributes & (ATTR_DIRECTORY | ATTR_SYMLINK) != 0 => Err(FsError::PermissionDenied),
            Ok(place) => Ok(Some(place)),
            Err(FsError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// An interrupted rename has left both names. Take this one away.
    fn drop_second_name(&mut self, folder: u32, name: &str, link: bool) -> Result<(), FsError> {
        if link {
            // The mount has counted both.
            return self.delete_file(folder, name);
        }
        self.link_barrier()?;
        let mut place = self.place(folder, name)?;
        let cleared = self.clear(&mut place);
        self.dir_cache_remove(folder, name);
        self.changed(&[folder], cleared)
    }

    /// Move a file into the group. Once it is there, repeating this does
    /// nothing and returns false. Another file at that place is an error.
    pub(in crate::fs::exfat) fn keep_file(&mut self, parent: u32, name: &str, group: u32, index: u32) -> Result<bool, FsError> {
        let here = self.file_at(parent, name)?;
        let kept = file_name(index);
        let there = match self.update_folder(group)? {
            Some((folder, _)) => self.file_at(folder, &kept)?,
            None => None,
        };
        let moved = here.is_some();
        match (here, there) {
            (None, None) => return Err(FsError::NotFound),
            (None, Some(_)) => {}
            (Some(here), Some(there)) if same_file(&here, &there) => {
                self.drop_second_name(parent, name, here.found.link().is_some())?;
            }
            (Some(_), Some(_)) => return Err(FsError::AlreadyExists),
            (Some(_), None) => {
                let store = self.system_dir(self.root_cluster, STORE)?;
                self.hide_store()?;
                let all = self.system_dir(store, FOLDER)?;
                let folder = self.system_dir(all, &folder_name(group))?;
                self.rename_to_free(parent, name, folder, &kept)?;
            }
        }
        // The new file takes the old name next. Without this a loss of power
        // could leave two entries with that name.
        self.link_barrier()?;
        Ok(moved)
    }

    /// Move a file of the group back, over what is there now. `NotFound` if
    /// the group does not have it, which is so after the first time.
    pub(in crate::fs::exfat) fn put_back(&mut self, parent: u32, name: &str, group: u32, index: u32) -> Result<(), FsError> {
        let (folder, _) = self.update_folder(group)?.ok_or(FsError::NotFound)?;
        let kept = file_name(index);
        let there = self.file_at(folder, &kept)?.ok_or(FsError::NotFound)?;
        if self.file_at(parent, name)?.is_some_and(|here| same_file(&here, &there)) {
            self.drop_second_name(folder, &kept, there.found.link().is_some())?;
        } else {
            self.rename_entry(folder, &kept, parent, name)?;
        }
        self.link_barrier()
    }

    /// The files of a group, as `kept_path` names them
    pub(crate) fn kept_files(&self, group: u32) -> Result<Vec<u32>, FsError> {
        let mut found = Vec::new();
        if let Some((folder, _)) = self.update_folder(group)? {
            links::each_entry(&self.read_dir_raw(folder)?, |_, set, _, _| {
                let name = Self::utf16_name_to_string(&Self::collect_name(set, 0, set[1], set[35] as usize));
                found.extend(name.and_then(|name| u32::from_str_radix(&name, 16).ok().filter(|&index| file_name(index) == name)));
            });
        }
        Ok(found)
    }

    /// Remove the folder of a group whose files are gone.
    pub(crate) fn drop_group(&mut self, group: u32) -> Result<(), FsError> {
        match self.update_folder(group)? {
            Some((_, all)) => self.delete_file(all, &folder_name(group)),
            None => Ok(()),
        }
    }

    /// Clusters of all update copies
    pub(super) fn kept_clusters(&self) -> Result<u64, FsError> {
        let (mut clusters, mut groups) = (0, Vec::new());
        let Some(store) = self.child_dir(self.root_cluster, STORE)? else { return Ok(0) };
        let Some(all) = self.child_dir(store, FOLDER)? else { return Ok(0) };
        links::each_entry(&self.read_dir_raw(all)?, |_, _, attributes, first| {
            if attributes & ATTR_DIRECTORY != 0 && first >= 2 { groups.push(first); }
        });
        for group in groups {
            links::each_entry(&self.read_dir_raw(group)?, |_, set, _, _| {
                let size = u64::from_le_bytes(set[56..64].try_into().unwrap());
                clusters += size.div_ceil(u64::from(self.cluster_size()));
            });
        }
        Ok(clusters)
    }
}

impl ExFatFsDriver {
    /// The way to the file, its checks and the change happen under one lock.
    /// A link at the end is not followed. Returns whether a name has changed.
    pub(crate) fn keep_for_update(&self, path: &str, group: u32, index: u32, back: bool) -> Result<bool, FsError> {
        let (parent, name) = crate::fs::vfs::path::split_parent_name(path)?;
        let mut fs = self.lock_inner();
        let folder = fs.checked_parent(parent, name, back)?;
        if back { fs.put_back(folder, name, group, index).map(|()| true) } else { fs.keep_file(folder, name, group, index) }
    }
}
