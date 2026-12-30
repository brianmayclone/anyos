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
//!
//! `/Users` itself shows a program only the folder of its account and `Shared`.
//! Programs of root do not see it at all, such as the scripts of packages.
use super::*;
use crate::fs::{exfat::one_spelling, vfs::tmpfs::Route};
use alloc::{format, string::String, sync::Arc};
use libuserdirs::{linux, Account};

const HOMES: &str = "/home/lxe-";
const USERS: &str = "/Users";
const SHARED: &str = "Shared";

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

/// The real place of a Linux name, if that is not in the Linux root.
fn place(local: &str) -> Option<String> {
    if below_users(local).is_some() { Some(local.into()) } else { real(local) }
}

/// The real place of a Linux name in one of the six folders.
fn real(local: &str) -> Option<String> {
    linux::real(local, &owner(local)?)
}

/// What follows `/Users` in a Linux name or a real path, without the slash.
fn below_users(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(USERS)?;
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix('/') }
}

/// The Linux name of a real path in the folders of any account.
fn shown(path: &str) -> Option<String> {
    let name = below_users(path)?.split('/').next().filter(|name| !name.is_empty())?;
    let own = current_account().filter(|own| own.name().eq_ignore_ascii_case(name));
    let account = own.or_else(|| crate::task::users::owner_of_home(name).and_then(account))?;
    linux::shown(path, &account)
}

fn current_account() -> Option<Account> {
    match crate::task::scheduler::current_thread_uid() {
        0 => None,
        libuserdirs::LINUX_ADMIN => account(0),
        uid => account(uid),
    }
}

/// Whether the caller finds this place below `/Users`. The settings of other
/// programs stay out of it, as they can hold passwords.
fn visible(rest: &str) -> bool {
    let mut parts = rest.split('/').filter(|part| !matches!(*part, "" | "."));
    let Some(own) = current_account() else { return false };
    let Some(name) = parts.next() else { return true };
    same(name, SHARED) || same(name, own.name()) && parts.next().is_none_or(|inside| !setting(inside))
}

fn setting(name: &str) -> bool {
    name.starts_with('.') || same(name, "Library")
}

/// Whether the volume takes both for one name
fn same(a: &str, b: &str) -> bool {
    one_spelling(a) == one_spelling(b)
}

/// Whether a folder shows this entry. `folder` is a native name.
pub(super) fn listed(folder: &str, name: &str) -> bool {
    let Some(rest) = folder.strip_prefix(LXE_ROOTFS).and_then(below_users) else { return true };
    visible(&if rest.is_empty() { String::from(name) } else { format!("{rest}/{name}") })
}

/// The way to a native name of the caller. `private` is that of its own mounts.
pub(super) fn mounted(path: &str, private: Option<Route>) -> Option<Route> {
    if private.is_some() {
        return private.map(behind);
    }
    if !crate::task::scheduler::current_thread_abi().is_linux() {
        return None;
    }
    let root = current_linux_rootfs();
    route(&root, path.strip_prefix(root.as_str())?)
}

fn main_root(root: &str) -> bool {
    root == LXE_ROOTFS
}

/// Whether a native name can be one of these at all.
pub(crate) fn in_home(path: &str) -> bool {
    path.strip_prefix(LXE_ROOTFS).is_some_and(|local| local.starts_with(HOMES) || below_users(local).is_some())
}

/// Where the file system finds a native name below the Linux root.
pub(super) fn route(root: &str, local: &str) -> Option<Route> {
    if !main_root(root) {
        return None;
    }
    if below_users(local).is_some_and(|rest| !visible(rest)) {
        return Some(Route::Hidden);
    }
    let backing = place(local)?;
    Some(Route::Disk { backing, readonly: false, pin: Arc::new(()), _file: None })
}

/// The same behind a private mount that leads to the disk.
pub(super) fn behind(route: Route) -> Route {
    match route {
        Route::Disk { backing, readonly, pin, _file } => {
            let local = backing.strip_prefix(LXE_ROOTFS);
            if local.and_then(below_users).is_some_and(|rest| !visible(rest)) {
                return Route::Hidden;
            }
            let real = local.and_then(place);
            Route::Disk { backing: real.unwrap_or(backing), readonly, pin, _file }
        }
        other => other,
    }
}

/// The one name that a program gets for a path it uses, such as
/// `/Users/NAME/Downloads`. macOS programs and other Linux roots have no such
/// home folders and keep the name.
pub(super) fn one_name(root: &str, local: &str) -> Option<String> {
    if main_root(root) { shown(local) } else { None }
}

/// Where a Linux program starts that a native one starts in this folder. None
/// if it does not find that folder. Android programs have a root of their own.
pub(crate) fn working_folder(root: &str, cwd: &str) -> Option<String> {
    let rest = below_users(cwd).filter(|rest| main_root(root) && !rest.is_empty())?;
    shown(cwd).or_else(|| visible(rest).then(|| cwd.into()))
}

/// The real name of a folder, for a native program that a Linux one starts there.
pub(super) fn native_folder(path: String) -> String {
    path.strip_prefix(LXE_ROOTFS).and_then(place).unwrap_or(path)
}

/// The name of a place for programs with this root
#[cfg(feature = "kunit")]
pub(crate) fn in_program(root: &str, local: &str) -> String {
    one_name(root, local).map_or_else(|| String::from(local), |name| format!("{root}{name}"))
}

/// Whether a link of somebody else leads out of a folder in `/Users`. Both are
/// native names of the caller, and the rule is about the real places.
pub(super) fn link_refused(link: &str, owner: u16, target: &str) -> bool {
    let real = |path: &str| match mounts::private_mount(path) {
        Some(Route::Disk { backing, .. }) => backing,
        _ => String::from(path),
    };
    crate::fs::vfs::follow::leads_home_out(&real(link), owner, &real(target))
}

/// The native name below the Linux root for the real path of an open file.
pub(super) fn opened_as(root: &str, path: &str) -> Option<String> {
    if !main_root(root) || below_users(path).is_none() {
        return None;
    }
    let local = shown(path);
    Some(format!("{root}{}", local.as_deref().unwrap_or(path)))
}

/// Whether other programs change what lies there. They do not know the caches
/// of Linux names. `path` is a native name.
pub(super) fn shared(path: &str) -> bool {
    path.strip_prefix(LXE_ROOTFS).is_some_and(|local| place(local).is_some())
}

/// One of the six folders itself, which keeps its name, or a folder of an account.
pub(super) fn fixed(path: &str) -> bool {
    let Some(local) = path.strip_prefix(LXE_ROOTFS) else { return false };
    below_users(local).is_some_and(|rest| !rest.contains('/')) || owner(local).is_some_and(|account| linux::fixed(local, &account))
}
