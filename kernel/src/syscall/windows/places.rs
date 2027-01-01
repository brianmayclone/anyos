//! Where the paths of Windows programs lead outside of drive C.
//!
//! The folders for the files of a user exist once, in `/Users/NAME`. Programs
//! find them as `C:\Users\NAME\Downloads` and so on, see `libs/libuserdirs`.
//! The rest of the profile, such as `AppData`, is on drive C. This only
//! translates. The rights are checked for the path that comes out.
use super::WXE_DRIVE_C_ROOT;
use crate::{
    fs::vfs,
    task::{scheduler, users},
};
use alloc::{format, string::String};
use libuserdirs::{windows::{self, Place}, Account, FOLDERS};

/// The profile of services and installations, which nobody signs in for.
const NOBODY: &str = "Default";

/// What follows the folder of drive C in a path of anyOS.
pub(crate) fn on_drive(path: &str) -> Option<&str> {
    let (root, rest) = (path.get(..WXE_DRIVE_C_ROOT.len())?, path.get(WXE_DRIVE_C_ROOT.len()..)?);
    (root.eq_ignore_ascii_case(WXE_DRIVE_C_ROOT) && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
}

/// Clipboard paths must survive a DOS round trip. Only the drive root
/// may change case, as mapping C: writes its canonical spelling.
pub(crate) fn same_native_path(original: &str, mapped: &str) -> bool {
    original == mapped || matches!((on_drive(original), on_drive(mapped)),
        (Some(a), Some(b)) if a == b)
}

/// Whether this is on drive C:, but not in the profile of an account.
pub(super) fn programs(folder: &str) -> bool {
    on_drive(folder).is_some_and(|rest| rest.split('/').find(|name| !name.is_empty()).is_some_and(|top| !top.eq_ignore_ascii_case("Users")))
}

fn account_of(uid: u16) -> Option<Account> {
    if uid == 0 {
        return Account::new(0, "");
    }
    Account::new(uid, users::lookup_uid(uid)?.homedir_str())
}

fn account() -> Option<Account> {
    // An approved installation gets the paths of the user who has asked.
    let uid = scheduler::current_thread_uid();
    let asker = if uid == users::windows_setup::UID { scheduler::current_asker() } else { 0 };
    account_of(if asker != 0 { asker } else { uid })
}

/// `C:\Users\NAME` for the processes of this account.
pub(crate) fn profile(uid: u16) -> String {
    let account = account_of(uid);
    format!("C:\\Users\\{}", account.as_ref().map_or(NOBODY, Account::name))
}

/// The place behind a path that is written as if everything was on drive C.
/// Paths of anyOS that a program names itself stay as they are.
pub(super) fn real(path: String) -> String {
    leads(path, account)
}

pub(crate) fn leads(path: String, account: impl Fn() -> Option<Account>) -> String {
    let Some(mut rest) = on_drive(&path) else { return path };
    if let Some(outside) = windows::outside(rest) {
        match on_drive(outside) {
            Some(back) => rest = back,
            None => return outside.into(),
        }
    }
    // Most paths have nothing to do with a user. They need no look at the accounts.
    let users = rest.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("/Users/"));
    match users.then(account).flatten().and_then(|account| windows::real(rest, &account)) {
        Some(Place::Real(path)) => path,
        Some(Place::Drive(path)) => format!("{WXE_DRIVE_C_ROOT}{path}"),
        None => format!("{WXE_DRIVE_C_ROOT}{rest}"),
    }
}

/// The same place as if everything was on drive C, with `/` and without `C:`.
pub(crate) fn shown(path: &str) -> String {
    match on_drive(path) {
        Some(rest) => rest.into(),
        None => windows::named(path, account().as_ref()),
    }
}

/// Whether programs may make, rename and remove files here if the rights allow
/// it: on drive C, in the home folder of the user, and on other disks.
pub(super) fn editable(folder: &str) -> bool {
    let below = |root: &str| folder.get(..root.len()).is_some_and(|start| start.eq_ignore_ascii_case(root))
        && folder[root.len()..].starts_with('/');
    on_drive(folder).is_some() || below("/Volumes") || account().is_some_and(|a| {
        below(a.home()) || folder.eq_ignore_ascii_case(a.home())
    })
}

/// Whether this is a file of an installed driver package. Only the system
/// writes there, see `docs/windows-drivers.md`.
pub(crate) fn of_a_driver(path: &str) -> bool {
    const PACKAGES: &str = "/System/Drivers/nt/";
    path.get(..PACKAGES.len()).is_some_and(|start| start.eq_ignore_ascii_case(PACKAGES))
}

/// Whether programs may load a library from this path.
pub(super) fn loadable(path: &str) -> bool {
    editable(path) || of_a_driver(path)
}

/// Whether this is the folder `C:\Users\NAME` of the account that the program runs as.
pub(super) fn own_profile(path: &str) -> bool {
    is_profile(path, || account_of(scheduler::current_thread_uid()))
}
/// The rights that were asked for and those that a new folder gets. The graphics service is a
/// Windows program that the kernel starts, maybe before `wxe` has made the profile. That has to
/// be closed and to belong to the account, or `wxe` refuses it, see `profile.rs` in libwxecore.
pub(super) fn mode_of_new(path: &str, requested: Option<u16>, inherited: Option<u16>) -> (Option<u16>, Option<u16>) {
    if own_profile(path) { (None, Some(0xf00)) } else { (requested, requested.or(inherited)) }
}
/// Make a folder. What root adds to a shared folder belongs to installations at first. Other
/// accounts own what they make.
pub(super) fn make(path: &str, mode: Option<u16>) -> Result<(), vfs::FsError> {
    let profile = own_profile(path);
    vfs::mkdir_with_mode(path, mode)?;
    if profile && scheduler::current_thread_uid() == 0 && vfs::set_owner(path, 0, 0).is_err() {
        crate::serial_println!("wxe: {} keeps its owner", path);
    }
    Ok(())
}

pub(crate) fn is_profile(path: &str, account: impl Fn() -> Option<Account>) -> bool {
    let Some(("/Users", name)) = on_drive(path).and_then(|rest| rest.rsplit_once('/')) else { return false };
    account().is_some_and(|account| account.name().eq_ignore_ascii_case(name))
}

/// Whether this is one of the six folders itself, which stay where they are.
pub(super) fn fixed(path: &str) -> bool {
    let Some((home, name)) = path.rsplit_once('/') else { return false };
    FOLDERS.iter().any(|folder| folder.eq_ignore_ascii_case(name))
        && account().is_some_and(|account| account.home().eq_ignore_ascii_case(home))
}

/// Whether a list of `folder` shows this name. In `C:\Users` everybody sees the
/// own profile and the one of all.
pub(super) fn listed(folder: &str) -> impl Fn(&str) -> bool {
    let users = on_drive(folder).is_some_and(|rest| rest.eq_ignore_ascii_case("/Users"));
    let own = users.then(account).flatten();
    move |name| {
        let own = own.as_ref().map_or(NOBODY, Account::name);
        !users || [own, "Public", ".", ".."].iter().any(|shown| shown.eq_ignore_ascii_case(name))
    }
}
