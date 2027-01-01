//! Rights and owner of something new in a folder.
use super::ResolvedEntry;

impl ResolvedEntry {
    /// The rights of something new in this folder. Native programs name none,
    /// and it is open to all. In a folder that everybody shares, like `/tmp`,
    /// only its owner may change it, as the sticky bit already keeps its name.
    /// What it puts into a folder of its own there is closed in the same way,
    /// also for approved Windows installations, whose packages we unpack.
    /// Where others pass through without seeing the names, like the folder of
    /// the administrator, it is for its owner alone.
    pub(crate) fn mode_of_new(&self, mode: Option<u16>) -> u16 {
        use crate::fs::permissions::{posix, DEFAULT_MODE};
        let passage = posix::decode(self.mode).is_some_and(|bits| bits & 0o5 == 0o1);
        mode.unwrap_or(match () {
            _ if posix::sticky(self.mode) => 0xF11,
            _ if self.mode == 0xF11 && (self.uid >= 1000 || self.uid == crate::task::users::windows_setup::UID) => 0xF11,
            _ if passage => 0xF00,
            _ => DEFAULT_MODE,
        })
    }

    /// Whom a new name in this folder belongs to. What LXE installs belongs to
    /// root. Its helpers still have to set the modes of their own files. A
    /// folder of approved Windows installations passes on its owner to what
    /// root adds. It was read together with the folder under the lock of the
    /// volume, so nobody can put something else in its place. This counts only
    /// on the volume of the `system`: a removable drive can name any owner.
    pub(crate) fn owner_of_new(&self, system: bool) -> (u16, u16) {
        use crate::task::{abi::AbiPersonality, scheduler, users::{linux_admin, windows_setup}};
        if self.maintained && !scheduler::current_thread_abi().is_linux() {
            return (0, 0);
        }
        if system && windows_setup::keeps(self.uid, self.mode) && scheduler::current_thread_is_root()
            && windows_setup::available()
        {
            return (windows_setup::UID, windows_setup::GID);
        }
        // The files of an administrator are for the Linux programs as well,
        // which do not run as root. A Linux program of root keeps its own.
        if system && linux_admin::keeps(self.uid, self.mode) && scheduler::current_thread_is_root()
            && linux_admin::available()
            && !matches!(scheduler::current_thread_abi(), AbiPersonality::LinuxX86_64 | AbiPersonality::LinuxI386)
        {
            return (linux_admin::UID, linux_admin::GID);
        }
        (scheduler::current_thread_uid(), scheduler::current_thread_gid())
    }
}
