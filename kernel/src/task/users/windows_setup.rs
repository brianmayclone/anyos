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
use crate::task::restriction::{Restriction, ADMINISTRATORS, FULL, USER};
use core::sync::atomic::{AtomicBool, Ordering};

/// Accounts of people start at 1000.
pub const UID: u16 = 900;
/// A group of its own. Group 0 would make it an administrator.
pub const GID: u16 = UID;
/// The number of a thread that lost the rights of its caller. No account, file or
/// process has it.
pub const NOBODY: u16 = 901;
pub const NAME: &str = "windows-setup";

/// Whether the numbers or the name are kept for this account.
pub(super) fn reserved(name: &str, uid: u16, gid: u16) -> bool {
    [UID, NOBODY].contains(&uid) || [GID, NOBODY].contains(&gid) || name.eq_ignore_ascii_case(NAME)
}

/// What a caller lends to a service of the account at most: an administrator
/// lends the rights of an ordinary user.
pub fn lent(limits: Restriction) -> Restriction {
    limits.with(Restriction::new(ADMINISTRATORS, None, FULL))
}

/// Whether these are the rights of the installation itself. It can start a
/// sandbox, which is no installer. Any limit marks one, also the common one that
/// only takes away the administrator.
pub fn unlimited(uid: u16, now: Restriction) -> bool {
    uid == UID && now.is_none()
}

/// Whether an owner is an administrator of Windows: root or this account.
pub fn installer(uid: u16) -> bool {
    uid == 0 || uid == UID && available()
}

/// Whether the current thread manages the services of the machine. A thread
/// that runs as a caller does not, and neither does a sandbox.
pub fn manages() -> bool {
    use crate::task::scheduler::{current_thread_credentials, current_thread_is_root};
    let (uid, _, limits) = current_thread_credentials();
    current_thread_is_root() || unlimited(uid, limits) && available()
}

/// Whether an account may make this folder without being an installer. Setup
/// programs unpack into a new folder in the temporary folder of the user that
/// only administrators can open. Its owner is the user, everybody else is shut
/// out, so it is never more open than one without a list.
pub fn own_private(uid: u16, unlimited: bool, mode: u64, existing: bool) -> bool {
    uid >= 1000 && unlimited && mode == 0xf00 && !existing
}

/// Whether the current process manages the services of the machine, whoever
/// this thread runs as. A service can offer a part of itself only when
/// somebody asks for it, and its thread then often runs as that caller.
pub fn serves_machine() -> bool {
    use crate::task::scheduler::{current_process_identity, current_tid, thread_limits};
    let uid = current_process_identity().0;
    thread_limits(current_tid()).is_some_and(|limits| limits.process.is_none()) && installer(uid)
}

/// The account in which a manager starts a service or a task of the machine.
/// `None` if the numbers are taken: then nothing starts, never as root instead.
pub fn for_service() -> Option<(u16, u16)> {
    if !available() {
        crate::serial_println!("wxe: the numbers {} and {} belong to another account, so no Windows service starts", UID, NOBODY);
        return None;
    }
    manages().then_some((UID, GID))
}

/// Whether a service of the account may run as this user for a call that the
/// kernel knows. Never as root or in its group.
pub fn may_act_for(uid: u16, gid: u16, loan: u64) -> bool {
    loan != 0 && uid >= 1000 && gid != 0
}

/// Whether a service of the account is only told who called: root or somebody
/// in its group. Its thread keeps the own number, see `beside_administrator`.
pub fn may_name(uid: u16, gid: u16, loan: u64) -> bool {
    loan != 0 && (uid == 0 || uid >= 1000 && gid == 0)
}

/// The rights of a thread that was only told its caller: those that the caller
/// and the service both have. Root without limits has all of the service, so the
/// thread keeps them and gets none of root. Any other caller, such as a sandbox,
/// must not get more through the service, so the thread has neither.
pub fn beside_administrator(uid: u16, limits: Restriction) -> Restriction {
    if uid == 0 && limits.is_none() {
        return limits;
    }
    limits.with(Restriction::new(ADMINISTRATORS | USER, None, FULL))
}

/// Whether the current process belongs to the account, whoever this thread runs
/// as. Nothing that asks for a password or an approval is open to it.
pub fn is_current() -> bool {
    crate::task::scheduler::current_process_identity().0 == UID
}

/// Whether a folder passes on its owner to what an administrator adds. Only so
/// can a later approved update change it. That includes the folders that all
/// accounts share. An open folder does not: whoever creates something there owns it.
pub fn keeps(owner: u16, mode: u16) -> bool {
    owner == UID && (matches!(mode, 0xf00 | 0xf11) || crate::fs::permissions::posix::sticky(mode))
}

/// Somebody entered the numbers by hand in an older system.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// Whether the account can be used. If not, that other account stays, and
/// nothing can be approved.
pub fn available() -> bool {
    !TAKEN.load(Ordering::Relaxed)
}

/// Called once with the loaded accounts. Later nobody can take the numbers.
pub(super) fn find_other_owner() {
    let taken = USERS.lock().iter().any(|u| u.used && ([UID, NOBODY].contains(&u.uid) || [GID, NOBODY].contains(&u.gid)))
        || GROUPS.lock().iter().any(|g| g.used && [GID, NOBODY].contains(&g.gid));
    TAKEN.store(taken, Ordering::Relaxed);
}
