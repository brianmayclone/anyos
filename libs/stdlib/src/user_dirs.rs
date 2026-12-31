//! The folders every user has.

use crate::{format, fs, process, String};
pub use libuserdirs::{linux, windows, Account, FOLDERS};

const MINE: u16 = 0xF00;

/// The account whose files the current user works with. None for accounts of
/// services.
pub fn account() -> Option<Account> {
    let uid = process::getuid();
    let mut buf = [0u8; 257];
    let len = process::gethomedir(uid, &mut buf) as usize;
    let home = buf.get(..len).and_then(|home| core::str::from_utf8(home).ok()).unwrap_or("");
    Account::new(uid, home.trim_end_matches('\0'))
}

/// The folder with the files of the current user, `/Users/NAME`. None for
/// accounts of services.
pub fn home() -> Option<String> {
    account().map(|account| account.home().into())
}

/// Creates the folders of [`FOLDERS`] that are missing, readable only for the
/// user. What is already there stays as it is.
pub fn ensure() {
    let Some(account) = account() else { return };
    let (home, owner) = (account.home(), account.owner());
    let mut stat = [0u32; 7];
    let administrator = account.uid() == 0;
    if administrator && process::getuid() == 0 {
        let made = fs::lstat(home, &mut stat) != 0 && fs::mkdir(home) == 0;
        // Linux programs of the administrator run as another user and have to
        // pass through. Older versions closed the folder for them.
        if made || stat[0] == 1 && stat[2] & 1 == 0 && stat[3] == 0 && stat[5] as u16 == MINE {
            fs::chmod(home, crate::posix::encode(0o711, true));
        }
    }
    if fs::lstat(home, &mut stat) != 0 || stat[0] != 1 || stat[2] & 1 != 0 {
        return;
    }
    for name in FOLDERS {
        let path = format!("{home}/{name}");
        if fs::lstat(&path, &mut stat) != 0 && fs::mkdir(&path) == 0 {
            fs::chmod(&path, MINE);
            if administrator {
                fs::chown(&path, owner, owner);
            }
        }
    }
}

/// A folder below `/tmp` that only the current user can look into. It is empty
/// after a restart. None if somebody else has prepared one with this name or it
/// cannot be protected: then nothing may be stored there.
pub fn private_temp() -> Option<String> {
    let user = process::getuid();
    let path = format!("/tmp/user-{user}");
    let made = fs::mkdir(&path) == 0;
    // Others may have opened it before its rights were set.
    if made && (fs::chmod(&path, MINE) != 0 || fs::read_dir(&path).ok()?.any(|item| !matches!(item.name.as_str(), "." | ".."))) {
        return None;
    }
    let mut stat = [0u32; 7];
    let [kind, _, flags, owner, _, mode, _] = if fs::lstat(&path, &mut stat) == 0 { stat } else { return None };
    (kind == 1 && flags & 1 == 0 && owner == user as u32 && mode as u16 == MINE).then_some(path)
}
