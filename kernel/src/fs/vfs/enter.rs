//! Who may pass a folder on the way to a file. The walk along a path asks for
//! every folder in it, also for those that a link leads through, so the rule
//! is the same for native, Linux, Windows and macOS programs.
//!
//! The kernel looks up accounts, permissions of apps and pages of open files
//! while it runs a call of some user. It says so with `Internal`.
use super::{FileType, FsError, ResolvedEntry};
use crate::fs::exfat::links::hidden;
use crate::fs::permissions::{check_permission, may_enter};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler::current_tid;

const FREE: u32 = u32::MAX;
static INTERNAL: Spinlock<[u32; 64]> = Spinlock::new([FREE; 64]);

/// While this exists, folders are open to the current thread. The rights of
/// files are not affected. Without a free place the usual rules stay.
pub(crate) struct Internal(Option<(usize, u32)>);

impl Internal {
    pub(crate) fn begin() -> Self {
        let tid = current_tid();
        let mut threads = INTERNAL.lock();
        let place = threads.iter().position(|place| *place == FREE);
        if let Some(place) = place {
            threads[place] = tid;
        }
        Self(place.map(|place| (place, tid)))
    }
}

impl Drop for Internal {
    fn drop(&mut self) {
        if let Some((place, tid)) = self.0 {
            let mut threads = INTERNAL.lock();
            // After `thread_gone` the place can belong to another thread.
            if threads[place] == tid {
                threads[place] = FREE;
            }
        }
    }
}

/// Take back the places of a thread that ended in the middle of its work. This
/// can run twice, and while the thread is still on its way out.
pub(crate) fn thread_gone(tid: u32) {
    for place in INTERNAL.lock().iter_mut().filter(|place| **place == tid) {
        *place = FREE;
    }
}

#[cfg(feature = "kunit")]
pub(super) fn places() -> usize {
    INTERNAL.lock().iter().filter(|place| **place == FREE).count()
}

pub(super) fn internal() -> bool {
    let tid = current_tid();
    INTERNAL.lock().contains(&tid)
}

/// Pass a folder with this owner and these rights on the way along `path`.
///
/// The contents of hard links lie in a folder of the system. Programs cannot
/// name it (`tmpfs::route`), so a path through it comes from a link whose own
/// folders were passed before.
#[inline]
pub(crate) fn enter(uid: u16, gid: u16, mode: u16, path: &str) -> Result<(), FsError> {
    if may_enter(uid, gid, mode) || internal() || hidden(path) || super::protected::maintains(path) { Ok(()) } else { Err(FsError::PermissionDenied) }
}

impl ResolvedEntry {
    /// The same for the last folder of a path, before a name in it is used.
    pub(crate) fn entered(self, path: &str) -> Result<Self, FsError> {
        if self.file_type == FileType::Directory {
            enter(self.uid, self.gid, self.mode, path)?;
        }
        Ok(self)
    }
}

/// Change or list the names in a folder.
pub(super) fn permits(folder: &ResolvedEntry, needed: u16) -> bool {
    check_permission(folder.uid, folder.gid, folder.mode, needed) || folder.maintained || internal()
}
