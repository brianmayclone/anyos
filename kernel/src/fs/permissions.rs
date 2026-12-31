//! VFS permission check logic.
//!
//! Each file/directory has a 12-bit mode:
//! - Bits 0-3:  Others  (Read=1, Modify=2, Delete=4, Create=8)
//! - Bits 4-7:  Group   (Read=1, Modify=2, Delete=4, Create=8)
//! - Bits 8-11: Owner   (Read=1, Modify=2, Delete=4, Create=8)
//! - Bits 12-15: optional POSIX metadata, ignored for native checks

#[path = "../../../libs/stdlib/src/posix.rs"]
pub(crate) mod posix;

pub const PERM_READ: u16 = 1;
pub const PERM_MODIFY: u16 = 2;
pub const PERM_DELETE: u16 = 4;
pub const PERM_CREATE: u16 = 8;

/// Default file mode: full access for everyone (backwards-compatible).
pub const DEFAULT_MODE: u16 = 0xFFF;

/// Native root and LXE capabilities remain separate authorities.
pub(crate) fn may_override(uid: u16, capability: u64) -> bool {
    if crate::task::scheduler::current_thread_abi().is_linux() {
        crate::task::scheduler::linux_capable(capability)
    } else {
        uid == 0 && crate::task::scheduler::current_thread_credentials().2.is_none()
    }
}

/// What the folder of a file must permit to delete the file. Folders with
/// Linux modes have no delete bit: there, writing and searching the folder is
/// enough, as for Linux programs. File systems check the sticky bit.
pub fn needed_to_delete(folder_mode: u16) -> u16 {
    if posix::decode(folder_mode).is_some() {
        PERM_CREATE
    } else {
        PERM_DELETE
    }
}

/// Check if the current thread can perform `needed` permission on a file/dir.
///
/// `file_uid`/`file_gid` are the owner of the file. `mode` is the 12-bit permission mask.
/// `needed` is a bitmask of PERM_READ / PERM_MODIFY / PERM_DELETE / PERM_CREATE.
///
/// Returns true if the operation is allowed.
pub fn check_permission(file_uid: u16, file_gid: u16, mode: u16, needed: u16) -> bool {
    let (thread_uid, thread_gid, restriction) = crate::task::scheduler::current_thread_credentials();
    if !restriction.is_none() {
        // The group of the administrators is one of the rights that are gone.
        let gone = file_gid == 0 && restriction.denies(crate::task::restriction::ADMINISTRATORS);
        let member = !gone && (thread_gid == file_gid || crate::task::users::is_member(thread_uid, file_gid));
        let caller = crate::task::restriction::Caller { uid: thread_uid, member };
        return restriction.permits_file(caller, file_uid, mode, needed);
    }

    // Keep native root behavior. LXE root can drop DAC override.
    if may_override(thread_uid, crate::task::linux_identity::CAP_DAC_OVERRIDE) {
        return true;
    }

    if needed == PERM_READ && reads_for_asker(thread_uid, file_uid, crate::task::scheduler::current_asker) {
        return mode >> 8 & PERM_READ != 0;
    }
    let class = class_of(thread_uid, thread_gid, file_uid, file_gid);
    (mode >> (4 * class)) & needed == needed
}

/// Whether an approved Windows installation reads a file as the user who has
/// asked for it. The setup program and what it brings lie in private folders
/// of this user. This is only for reading, and to get into those folders. What
/// in them is open to all is so for the installation as well.
pub fn reads_for_asker(uid: u16, file_uid: u16, asker: impl FnOnce() -> u16) -> bool {
    uid == crate::task::users::windows_setup::UID && file_uid >= 1000 && asker() == file_uid
}

/// Which rights of a file hold for somebody: 2 those of the owner, 1 those of
/// the group, 0 those of all others.
fn class_of(uid: u16, gid: u16, file_uid: u16, file_gid: u16) -> u16 {
    if uid == file_uid {
        2
    } else if gid == file_gid
        || crate::task::scheduler::linux_group_member(file_gid as u32)
            .unwrap_or_else(|| crate::task::users::is_member(uid, file_gid))
    {
        1
    } else {
        0
    }
}

/// Whether the current thread may use what is below a folder. Linux modes
/// have a bit of their own for this, native ones use the right to read.
///
/// The limits of a sandbox do not count here. As on Windows they hold for the
/// file itself, and `vfs::confined` checks them.
pub fn may_enter(uid: u16, gid: u16, mode: u16) -> bool {
    let open = |class: u16| match posix::decode(mode) {
        Some(bits) => (bits >> (3 * class)) & 1 != 0,
        None => (mode >> (4 * class)) & PERM_READ != 0,
    };
    // Nearly every folder. Nothing about the caller is needed then.
    if open(0) && open(1) && open(2) {
        return true;
    }
    let (thread_uid, thread_gid, _) = crate::task::scheduler::current_thread_credentials();
    if reads_for_asker(thread_uid, uid, crate::task::scheduler::current_asker) {
        return open(2);
    }
    may_override(thread_uid, crate::task::linux_identity::CAP_DAC_OVERRIDE)
        || open(class_of(thread_uid, thread_gid, uid, gid))
}
