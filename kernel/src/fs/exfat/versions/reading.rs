//! Looking at versions, and keeping those that a program has open.
use super::{index::Version, *};

/// Where versions are, from the root of the volume on
pub(crate) const ROOT: &str = "/.anyos-versions/";

pub(crate) fn path_of(id: Id) -> String {
    alloc::format!("{ROOT}{:x}/{}", id.0 as usize % FOLDERS, store::file_name(id))
}

/// In bytes
pub(crate) struct Usage {
    pub(crate) reclaimable: u64,
    pub(crate) fixed: u64,
    pub(crate) versions: u64,
}

impl ExFatFs {
    /// 0 without versions
    pub(crate) fn history_of(&self, folder: u32, name: &str) -> Result<u32, FsError> {
        Ok(mark_of(self.place(folder, name)?.set()).0)
    }

    /// The newest first
    pub(crate) fn versions_of(&self, history: u32) -> Vec<(Id, Version)> {
        let index = &self.versions.index;
        index.of(history).rev().map(|(number, version)| ((history, number), *version))
            .filter(|&(id, _)| !index.is_gone(id)).collect()
    }

    pub(crate) fn version(&self, id: Id) -> Option<Version> {
        self.versions.index.get(id).copied().filter(|_| !self.versions.index.is_gone(id))
    }

    /// From now on the version stays and is no free space.
    pub(crate) fn pin_version(&mut self, id: Id) {
        self.versions.index.pin(id);
        self.show_free();
    }

    /// The open file exists, or could not be made.
    pub(crate) fn version_opened(&mut self, id: Id) {
        self.versions.index.opened(id);
    }

    /// Those that could be closed, each with the state to compare later
    pub(crate) fn pinned_versions(&self) -> Vec<(Id, u64)> {
        self.versions.index.pinned()
    }

    pub(crate) fn unpin_versions(&mut self, closed: &[(Id, u64)]) {
        for &(id, state) in closed {
            if self.versions.index.unpin(id, state) {
                self.remove_version(id);
            }
        }
        self.show_free();
    }

    /// The next rename of this thread fails unless it makes a version.
    pub(crate) fn restoring(&mut self, thread: u32, must: Option<Must>) {
        match must {
            Some(must) => self.versions.restoring.insert(thread, must),
            None => self.versions.restoring.remove(&thread),
        };
    }

    /// Rename a file over another one for this thread.
    pub(in crate::fs::exfat) fn rename_over(
        &mut self, thread: u32, keep: bool, rename: impl FnOnce(&mut Self) -> Result<(), FsError>,
    ) -> Result<(), FsError> {
        self.versions.must = self.versions.restoring.remove(&thread);
        let keep = keep || self.versions.must.is_some();
        let result = self.keeping(keep, rename);
        self.versions.must = None;
        result
    }

    /// `keeping` needs no answer without this.
    pub(crate) fn keeps_versions(&self) -> bool {
        self.versions.enabled
    }

    /// Existing versions stay when this is switched off.
    pub(crate) fn configure_versions(&mut self, enabled: bool, settings: Settings) -> Result<(), FsError> {
        self.versions.settings = settings;
        if enabled {
            return self.enable_versions();
        }
        self.versions.enabled = false;
        Ok(())
    }

    pub(crate) fn versions_usage(&self) -> Usage {
        let bytes = u64::from(self.cluster_size());
        Usage {
            reclaimable: self.versions.clusters() * bytes,
            fixed: (self.versions.index.pinned_clusters() + self.kept_clusters().unwrap_or(0)) * bytes,
            versions: self.versions.index.len() as u64,
        }
    }
}
