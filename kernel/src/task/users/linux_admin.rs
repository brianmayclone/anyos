//! The user of Linux programs that an administrator starts.
//!
//! Many of them refuse to run as root, so `lxe run --user` and `lxegui` take
//! the rights of root away first, see bin/lxe/linux/user.c. This user is no
//! account: it has no password, nobody signs in with it, and no account can get
//! its number. Otherwise that account could change the files and programs of the
//! administrator.
use super::{GROUPS, USERS};
use crate::task::linux_identity::LinuxIdentity;
use core::sync::atomic::{AtomicBool, Ordering};

/// Linux takes numbers below 1000 for services, and some programs do not run as
/// one. Debian gives nobody more than 59999 to people.
pub const UID: u16 = 59999;
pub const GID: u16 = UID;
pub const NAME: &str = "lxe-admin";

pub(super) fn reserved(name: &str, uid: u16, gid: u16) -> bool {
    uid == UID || gid == GID || name.eq_ignore_ascii_case(NAME)
}

/// Somebody entered the number by hand in an older system.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// If not, that other account stays, and Linux programs of an administrator do
/// not start. They never get another number instead.
pub fn available() -> bool {
    !TAKEN.load(Ordering::Relaxed)
}

/// Called once with the loaded accounts. Later nobody can take the number.
pub(super) fn find_other_owner() {
    let taken = USERS.lock().iter().any(|u| u.used && reserved(u.username_str(), u.uid, u.gid))
        || GROUPS.lock().iter().any(|g| g.used && g.gid == GID);
    TAKEN.store(taken, Ordering::Relaxed);
    if taken {
        crate::serial_println!("lxe: the number {} or the name {} belongs to an account, so Linux programs of root do not start", UID, NAME);
    }
}

/// Whether a folder passes on its owner to what an administrator adds: one that
/// nobody else can change, like the six in `/Users/root`.
pub(crate) fn keeps(owner: u16, mode: u16) -> bool {
    use crate::fs::permissions::{PERM_CREATE, PERM_DELETE, PERM_MODIFY};
    let change = PERM_MODIFY | PERM_DELETE | PERM_CREATE;
    owner == UID && mode & (change << 4 | change) == 0
}

/// Whether a Linux program may use these numbers. `held` are those that it has.
/// Only what the tools of LXE started for root gets the number of this user.
pub(crate) fn may_use(wanted: &[u32], held: &[u32], program: &LinuxIdentity) -> bool {
    !available() || !wanted.contains(&u32::from(UID)) || held.contains(&u32::from(UID)) || program.for_administrator()
}
