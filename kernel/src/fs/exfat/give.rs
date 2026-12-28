//! Give everything that one user has in a folder to another user.
use super::*;
use alloc::collections::{BTreeMap, BTreeSet};

/// How far this is. Folders are known by their first cluster: a damaged name
/// does not lead back to its folder.
#[derive(Default)]
pub(super) struct Giving {
    awaited: BTreeSet<u32>,
    /// On a damaged volume folders can contain each other.
    seen: BTreeSet<u32>,
}

impl Giving {
    /// Somebody deleted this folder meanwhile, so its cluster can become
    /// something else.
    pub(super) fn freed(&mut self, cluster: u32) {
        self.awaited.remove(&cluster);
    }
}

impl ExFatFs {
    /// The folder is found without following links, and nothing in it is
    /// followed. Doing it again changes only what is left.
    pub(crate) fn give(&mut self, folder: &str) -> Result<(), FsError> {
        let (inode, FileType::Directory, _) = self.lookup(folder)? else { return Err(FsError::NotADirectory) };
        self.giving = Giving::default();
        self.giving.awaited.insert(decode_inode(inode).0);
        Ok(())
    }

    /// Go on with one folder, so that others get at the volume in between.
    /// Files with several names are only counted in `names`, see `give_objects`.
    /// Returns how much changed, or `None` at the end.
    pub(crate) fn give_next(&mut self, from: u16, to: u16, names: &mut BTreeMap<u32, u32>) -> Result<Option<u32>, FsError> {
        let Some(dir) = self.giving.awaited.pop_first() else {
            self.giving = Giving::default();
            return Ok(None);
        };
        let mut count = 0;
        let mut next = Some(dir);
        while let Some(cluster) = next.filter(|&c| self.is_valid_cluster(c)) {
            if !self.giving.seen.insert(cluster) {
                break;
            }
            let mut part = self.read_dir_part(cluster)?;
            let mut folders = Vec::new();
            let changed = give_in_part(&mut part.data, from, to, names, &mut folders);
            if !changed.is_empty() {
                count += changed.len() as u32;
                self.metadata_dirty = true;
                if let Err(e) = self.write_dir_part(&part) {
                    self.dir_cache_clear_dir(dir);
                    return Err(e);
                }
                // As in `adopt`: clearing would look at all known names.
                for (name, gid) in &changed {
                    self.dir_cache_set_owner(dir, name, (to, *gid));
                }
            }
            let seen = &self.giving.seen;
            self.giving.awaited.extend(folders.into_iter().filter(|c| !seen.contains(c)));
            next = self.next_cluster(cluster);
        }
        Ok(Some(count))
    }

    /// Files whose names were all found belong to the new user as well. The
    /// others stay: somebody has a name for them elsewhere. Returns how many
    /// changed and how many stay.
    pub(crate) fn give_objects(&mut self, from: u16, to: u16, names: &[(u32, u32)]) -> Result<(u32, u32), FsError> {
        let (mut changed, mut left) = (0, 0);
        for &(id, found) in names {
            let object = self.object(id)?;
            if object.uid != from {
                continue;
            }
            if self.link_count(id)? != found {
                left += 1;
                continue;
            }
            self.patch_metadata(&links::object_path(id), |entry, file| {
                if file.uid == from {
                    give_entry(entry, from, to);
                }
                Ok(())
            })?;
            changed += 1;
        }
        Ok((changed, left))
    }
}

/// The group only if it was the one of the old user.
fn give_entry(entry: &mut [u8], from: u16, to: u16) {
    entry[6..8].copy_from_slice(&to.to_le_bytes());
    if entry[8..10] == from.to_le_bytes() {
        entry[8..10].copy_from_slice(&to.to_le_bytes());
    }
}

/// Returns the names with a new owner, and their group.
fn give_in_part(data: &mut [u8], from: u16, to: u16, names: &mut BTreeMap<u32, u32>, folders: &mut Vec<u32>) -> Vec<(String, u16)> {
    let mut changed = Vec::new();
    let mut at = 0;
    while at + 64 <= data.len() {
        let len = (1 + data[at + 1] as usize) * 32;
        if data[at] != ENTRY_FILE || data[at + 32] != ENTRY_STREAM {
            at += 32;
            continue;
        }
        if at + len > data.len() {
            break;
        }
        let field = |i: usize| u16::from_le_bytes([data[at + i], data[at + i + 1]]);
        let (attributes, uid, gid) = (field(4), field(6), field(8));
        let start = at;
        at += len;
        if attributes & links::ATTR_LINK != 0 {
            *names.entry(u32::from(uid) | u32::from(gid) << 16).or_default() += 1;
            continue;
        }
        let units = ExFatFs::collect_name(data, start, data[start + 1], data[start + 35] as usize);
        let name = ExFatFs::utf16_to_string(&units);
        if attributes & ATTR_DIRECTORY != 0 && attributes & ATTR_SYMLINK == 0 {
            folders.push(u32::from_le_bytes([data[start + 52], data[start + 53], data[start + 54], data[start + 55]]));
        }
        if uid != from {
            continue;
        }
        give_entry(&mut data[start..], from, to);
        let checksum = ExFatFs::entry_set_checksum(&data[start..at], len / 32);
        data[start + 2..start + 4].copy_from_slice(&checksum.to_le_bytes());
        changed.push((name, if gid == from { to } else { gid }));
    }
    changed
}
