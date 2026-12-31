//! Give what is in one folder to another account, or close it for others.
use super::*;

/// What happened in a folder.
#[derive(Default)]
pub(crate) struct Adopted {
    pub(crate) changed: u32,
    /// Files with several names stay, because another name can be anywhere.
    pub(crate) linked: u32,
    /// The folders in it, without symbolic links
    pub(crate) folders: Vec<String>,
}

/// What to do with something of this owner and with these rights
pub(crate) type Change<'a> = &'a dyn Fn(u16, u16) -> Option<Rights>;
/// Another owner and group, if that changes as well, and the mode
pub(crate) type Rights = (Option<(u16, u16)>, u16);

/// Only what root closed for others needs a new owner.
fn closed(uid: u16, mode: u16) -> bool {
    uid == 0 && mode & 0xF != 0xF
}

impl ExFatFs {
    /// Give what `owner` has at this path another mode, and with `to` another
    /// owner. The caller looked at it before, so it may be something else by now:
    /// no link is followed, and `HardLink` tells of a file with several names.
    pub(crate) fn protect(&mut self, path: &str, owner: u16, mode: u16, to: Option<(u16, u16)>) -> Result<(), FsError> {
        self.patch_metadata(path, |entry, found| {
            if found.attributes & ATTR_SYMLINK != 0 || found.uid != owner {
                return Err(FsError::PermissionDenied);
            }
            if let Some((uid, gid)) = to {
                entry[6..8].copy_from_slice(&uid.to_le_bytes());
                entry[8..10].copy_from_slice(&gid.to_le_bytes());
            }
            entry[10..12].copy_from_slice(&mode.to_le_bytes());
            Ok(())
        })
        .map(|_| ())
    }

    pub(crate) fn adopt(&mut self, folder: &str, to: (u16, u16), wanted: impl Fn(&str) -> bool) -> Result<Adopted, FsError> {
        self.change_folder(folder, &wanted, &|uid, mode| closed(uid, mode).then_some((Some(to), mode)))
    }

    /// `wanted` selects the names. The folder is found without following
    /// links, and all happens under the lock of the volume, so nobody can put
    /// something else in place in between.
    pub(crate) fn change_folder(&mut self, folder: &str, wanted: &dyn Fn(&str) -> bool, change: Change) -> Result<Adopted, FsError> {
        let dir = match self.lookup(folder)? {
            (inode, FileType::Directory, _) => decode_inode(inode).0,
            _ => return Err(FsError::NotADirectory),
        };
        let mut result = Adopted::default();
        let mut next = Some(dir);
        while let Some(cluster) = next {
            let mut part = self.read_dir_part(cluster)?;
            let changed = self.change_in_part(&mut part.data, wanted, change, &mut result);
            if !changed.is_empty() {
                result.changed += changed.len() as u32;
                self.metadata_dirty = true;
                if let Err(e) = self.write_dir_part(&part) {
                    self.dir_cache_clear_dir(dir);
                    return Err(e);
                }
                // Clearing the folder would look at every known name of the
                // volume, for each of maybe ten thousands of folders.
                for (name, rights) in &changed {
                    self.dir_cache_set_rights(dir, name, *rights);
                }
            }
            next = self.next_cluster(cluster);
        }
        Ok(result)
    }

    /// Returns the names with new rights.
    fn change_in_part(&self, data: &mut [u8], wanted: &dyn Fn(&str) -> bool, change: Change, result: &mut Adopted) -> Vec<(String, (u16, u16, u16))> {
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
            let mode = if field(10) == 0 { 0xFFF } else { field(10) };
            let units = Self::collect_name(data, at, data[at + 1], data[at + 35] as usize);
            let name = Self::utf16_to_string(&units);
            let start = at;
            at += len;
            if attributes & ATTR_SYMLINK != 0 || !wanted(&name) {
                continue;
            }
            if attributes & links::ATTR_LINK != 0 {
                if let Ok(file) = self.object(uid as u32 | (gid as u32) << 16) {
                    result.linked += u32::from(change(file.uid, file.mode).is_some());
                }
                continue;
            }
            if attributes & ATTR_DIRECTORY != 0 {
                result.folders.push(name.clone());
            }
            let first = u32::from_le_bytes([data[start + 52], data[start + 53], data[start + 54], data[start + 55]]);
            let Some(rights) = change(uid, mode).filter(|_| !self.pinned_swap.contains(&first)) else { continue };
            let (uid, gid) = rights.0.unwrap_or((uid, gid));
            data[start + 6..start + 8].copy_from_slice(&uid.to_le_bytes());
            data[start + 8..start + 10].copy_from_slice(&gid.to_le_bytes());
            data[start + 10..start + 12].copy_from_slice(&rights.1.to_le_bytes());
            let checksum = Self::entry_set_checksum(&data[start..at], len / 32);
            data[start + 2..start + 4].copy_from_slice(&checksum.to_le_bytes());
            changed.push((name, (uid, gid, rights.1)));
        }
        changed
    }
}
