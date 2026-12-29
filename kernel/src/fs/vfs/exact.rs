//! Names that differ only in letter case. exFAT finds a file by any of them,
//! Linux programs mean one spelling. Here they learn which one is stored, and
//! can create a file without opening the one that is spelled differently.
//! `syscall/linux/case_names.rs` uses it, other programs keep folded names.
use super::*;
pub(super) use crate::fs::exfat::case_pairs::OTHER_CASE;

impl StatResult {
    /// The entry is written in another letter case than the path. Only `lstat`
    /// on exFAT knows it.
    pub(crate) fn other_case(&self) -> bool {
        self.dos_attrs & OTHER_CASE != 0
    }
}

/// Beside the rights that an opener needs: the entry must be written like the
/// path. `AlreadyExists` if another letter case leads to it.
pub(super) const EXACT: u16 = 1 << 15;

impl ResolvedEntry {
    /// The rights of `required` without `EXACT`, if that is fulfilled.
    pub(super) fn exactly(&self, required: u16) -> Result<u16, FsError> {
        if required & EXACT != 0 && self.dos_attrs & OTHER_CASE != 0 {
            return Err(FsError::AlreadyExists);
        }
        Ok(required & !EXACT)
    }
}

/// The rights that `open_posix` asks for.
pub(super) fn needed(flags: FileFlags) -> u16 {
    use crate::fs::permissions::{PERM_MODIFY, PERM_READ};
    (if flags.read { PERM_READ } else { 0 }) | if flags.write || flags.truncate { PERM_MODIFY } else { 0 }
}

/// Like `open_posix` to create a file, for programs that tell `Ab` from `ab`.
pub(crate) fn open(path: &str, flags: FileFlags, mode: Option<u16>) -> Result<FileDescriptor, FsError> {
    open_routed(path, flags, mode, needed(flags) | EXACT)
}

/// Look at `path` with `look`, also through a hard link.
pub(super) fn stat(path: &str, look: impl Fn(&str) -> Result<StatResult, FsError>) -> Result<StatResult, FsError> {
    let object = core::cell::Cell::new(false);
    let mut found = links::following(path, |place| {
        object.set(!core::ptr::eq(place, path));
        look(place)
    })?;
    if object.get() {
        // The name of the object says nothing about the one that led there.
        found.dos_attrs = found.dos_attrs & !OTHER_CASE | if other_case(path) { OTHER_CASE } else { 0 };
    }
    Ok(found)
}

/// Whether the entry at this path is written in another letter case.
fn other_case(path: &str) -> bool {
    let (Some((folder, name)), Some(plan)) = (path.rsplit_once('/'), prepare_detached_stat(path, true)) else {
        return false;
    };
    let folder = &plan.path[..plan.path.len().min(folder.len() + plan.path.len() - path.len())];
    let DetachedStatBackend::ExFat(driver) = &plan.backend else { return false };
    let fs = driver.lock_inner();
    // If the disk does not answer, the name does not count as the right one.
    resolve_exfat_path(&fs, folder, true)
        .map_or(true, |entry| fs.other_case(crate::fs::exfat::decode_inode(entry.inode).0, name))
}
