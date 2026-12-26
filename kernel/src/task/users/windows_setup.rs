//! The account of approved Windows installations.
//!
//! An administrator approves a setup program, and the program then runs with
//! this account. Windows code takes it for an administrator. For all other
//! parts of the system it is an ordinary account without any special right,
//! so a check that does not know it refuses.
//!
//! The account exists only in the kernel. It has no password, nobody signs in
//! with it, and only the kernel gives it to a process.
use super::{GROUPS, USERS};

/// Accounts of people start at 1000.
pub const UID: u16 = 900;
/// A group of its own. Group 0 would make it an administrator.
pub const GID: u16 = UID;
pub const NAME: &str = "windows-setup";

/// Whether the numbers or the name are kept for this account.
pub(super) fn reserved(name: &str, uid: u16, gid: u16) -> bool {
    uid == UID || gid == GID || name.eq_ignore_ascii_case(NAME)
}

/// Whether the account can be used. Somebody may have entered the number by
/// hand in an older system. That account stays, and nothing can be approved.
pub fn available() -> bool {
    !USERS.lock().iter().any(|u| u.used && (u.uid == UID || u.gid == GID))
        && !GROUPS.lock().iter().any(|g| g.used && g.gid == GID)
}
