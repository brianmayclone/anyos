//! Starting programs of the user, with the question for an administrator if
//! the program needs one.
use anyos_std::{authorization::{self, Refused}, eprintln, process};

/// Nobody agreed that a program runs with the rights of an administrator.
pub(crate) const ERROR_CANCELLED: u32 = 1223;

/// The number of the process, or the exit code to report instead.
pub(crate) fn start(path: &str, args: &str) -> Result<u32, Option<u32>> {
    let started = if authorization::windows_needs_admin(path) {
        authorization::run_windows_as_admin(path, args)
    } else {
        Ok(process::wxe_spawn(path, args))
    };
    match started {
        Ok(u32::MAX) | Err(Refused::Failed) => Err(None),
        Ok(tid) => Ok(tid),
        Err(why) => {
            eprintln!("wxe run: {} needs an administrator, and nobody agreed ({:?})", path, why);
            Err(Some(ERROR_CANCELLED))
        }
    }
}

/// The installer of anyOS writes for all users and asks nobody. Other accounts
/// need the Windows one, which asks for an administrator.
pub(crate) fn install_package(drive: &str, path: &str) -> Result<(), &'static str> {
    if process::wxe_administrator() {
        crate::msi::install::run(drive, path, false, true)
    } else {
        Err(crate::msi::transaction::UNSUPPORTED)
    }
}
