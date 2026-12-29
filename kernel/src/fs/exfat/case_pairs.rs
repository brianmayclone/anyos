//! The mark of a folder with names that differ only in letter case, see
//! `vfs::case_pairs`.
use super::*;

/// Like ATTR_SYMLINK in a bit that exFAT reserves.
const ATTR_CASE_PAIRS: u16 = 0x1000;
/// The same for the VFS, beside the DOS bits.
pub(crate) const CASE_PAIRS: u8 = 0x80;
/// Not stored: the lookup used another letter case than the entry.
pub(crate) const OTHER_CASE: u8 = 0x40;

pub(super) fn marks(attributes: u16) -> u8 {
    let pairs = attributes & ATTR_CASE_PAIRS != 0;
    attributes as u8 & DOS_MASK | if pairs { CASE_PAIRS } else { 0 }
}

impl ExFatFs {
    /// `checked` holds owner, group and mode as the caller has judged them.
    pub(crate) fn mark_case_pairs(&mut self, path: &str, checked: (u16, u16, u16)) -> Result<(), FsError> {
        self.patch_metadata(path, |entry, found| {
            if checked != (found.uid, found.gid, found.mode) {
                return Err(FsError::PermissionDenied);
            }
            if found.attributes & ATTR_DIRECTORY == 0 {
                return Err(FsError::NotADirectory);
            }
            entry[4..6].copy_from_slice(&(found.attributes | ATTR_CASE_PAIRS).to_le_bytes());
            Ok(())
        }).map(|_| ())
    }
}
