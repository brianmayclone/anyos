//! Files that Windows programs have open as sections. As on Windows, nobody
//! there can shorten such a file.
use super::*;

/// A file for as long as a section of it exists.
pub(crate) struct Viewed(Arc<MappedFile>);

impl Viewed {
    /// None if the file has to be loaded at once, see `of`. With a layout the
    /// section is an image of the file.
    pub fn new(slot: FileDescriptor, size: u64, layout: Option<Layout>) -> Option<Self> {
        // An older mapping can have begun when the file was shorter.
        let file = arranged(slot, layout).filter(|file| file.size == size)?;
        file.views.fetch_add(1, Ordering::AcqRel);
        Some(Self(file))
    }

    pub fn file(&self) -> &Arc<MappedFile> {
        &self.0
    }
}

impl Drop for Viewed {
    fn drop(&mut self) {
        self.0.views.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Part of a mapping that shows later changes of its file. Every copy counts,
/// so the parts after fork or a partial unmap do as well. Unlike `Viewed` this
/// does not keep anybody from cutting the file off.
pub(crate) struct Shown(Arc<MappedFile>);

impl Shown {
    pub fn new(file: &Arc<MappedFile>) -> Self {
        file.shown.fetch_add(1, Ordering::AcqRel);
        Self(file.clone())
    }
}

impl Clone for Shown {
    fn clone(&self) -> Self {
        Self::new(&self.0)
    }
}

/// The registry of files has a reference of its own, so this closes nothing.
impl Drop for Shown {
    fn drop(&mut self) {
        self.0.shown.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Is this file open as a section?
pub(crate) fn viewed(path: &str) -> bool {
    if LIVE.load(Ordering::Acquire) == 0 {
        return false;
    }
    let files = FILES.lock();
    let vfs = vfs_lock();
    let Some(state) = vfs.as_ref() else { return false };
    files.iter().any(|file| {
        file.views.load(Ordering::Acquire) != 0
            && state.open_files[file.slot as usize].as_ref()
                .is_some_and(|own| !own.path_retired && own.path.eq_ignore_ascii_case(path))
    })
}
