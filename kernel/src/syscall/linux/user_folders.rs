//! The folders of a user in the home folder of Linux programs.
//!
//! `/home/lxe-UID/Downloads` is the folder of the account, see `libuserdirs`.
//! It works like the disk of a private mount: the name that programs use stays
//! as it is everywhere, and only the file system gets the real one
//! (`tmpfs::route`). So there is one name for each file, however it was opened,
//! and rights and locks are those of the real place.
//!
//! The account comes from the name and not from the caller. What a name leads
//! to is the same for everybody, and the rights there decide who gets in.
use super::*;
use crate::fs::vfs::tmpfs::Route;
use alloc::{format, string::String, sync::Arc};
use libuserdirs::{linux, Account};

const HOMES: &str = "/home/lxe-";
const USERS: &str = "/Users/";

fn account(uid: u16) -> Option<Account> {
    let user = crate::task::users::lookup_uid(uid)?;
    Account::new(uid, user.homedir_str())
}

/// The account whose home folder has this Linux name, or a name in it.
fn owner(local: &str) -> Option<Account> {
    let uid = local.strip_prefix(HOMES)?.split('/').next()?;
    // One spelling only: "+0" and "00" are other names.
    let number: u16 = uid.parse().ok().filter(|n| *uid == format!("{n}"))?;
    account(number)
}

/// The real place of a Linux name in one of the six folders.
fn real(local: &str) -> Option<String> {
    linux::real(local, &owner(local)?)
}

/// The Linux name of a real path in the folders of any account.
fn shown(path: &str) -> Option<String> {
    let name = path.strip_prefix(USERS)?.split('/').next()?;
    let own = current_account().filter(|own| own.name().eq_ignore_ascii_case(name));
    let account = own.or_else(|| crate::task::users::owner_of_home(name).and_then(account))?;
    linux::shown(path, &account)
}

fn current_account() -> Option<Account> {
    let uid = crate::task::scheduler::current_thread_uid();
    account(if uid == libuserdirs::LINUX_ADMIN { 0 } else { uid })
}

fn main_root(root: &str) -> bool {
    root == LXE_ROOTFS
}

/// Whether a native name can be one of these at all.
pub(crate) fn in_home(path: &str) -> bool {
    path.strip_prefix(LXE_ROOTFS).is_some_and(|local| local.starts_with(HOMES))
}

/// Where the file system finds a native name below the Linux root.
pub(super) fn route(root: &str, local: &str) -> Option<Route> {
    let backing = main_root(root).then(|| real(local)).flatten()?;
    Some(Route::Disk { backing, readonly: false, pin: Arc::new(()), _file: None })
}

/// The same behind a private mount that leads to the disk.
pub(super) fn behind(route: Route) -> Route {
    match route {
        Route::Disk { backing, readonly, pin, _file } => {
            let real = backing.strip_prefix(LXE_ROOTFS).and_then(real);
            Route::Disk { backing: real.unwrap_or(backing), readonly, pin, _file }
        }
        other => other,
    }
}

/// The one name that a program gets for a path it uses, such as
/// `/Users/NAME/Downloads`.
pub(super) fn one_name(local: &str) -> Option<String> {
    shown(local)
}

/// The native name below the Linux root for the real path of an open file.
pub(super) fn opened_as(root: &str, path: &str) -> Option<String> {
    main_root(root).then(|| shown(path)).flatten().map(|local| format!("{root}{local}"))
}

/// Whether other programs change what lies there. They do not know the caches
/// of Linux names. `path` is a native name.
pub(super) fn shared(path: &str) -> bool {
    path.strip_prefix(LXE_ROOTFS).is_some_and(|local| real(local).is_some())
}

/// One of the six folders itself, which keeps its name.
pub(super) fn fixed(path: &str) -> bool {
    path.strip_prefix(LXE_ROOTFS).is_some_and(|local| owner(local).is_some_and(|account| linux::fixed(local, &account)))
}
