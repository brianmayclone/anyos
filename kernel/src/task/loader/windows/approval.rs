//! Windows programs that need an administrator: which ones say so, and that
//! exactly the one starts that somebody has agreed to.
//!
//! What a program says about itself only leads to a question, never to rights.
use super::*;
use crate::task::users::{self, windows_setup};

/// The account of a new program if it is not the one of its creator
#[derive(Clone, Copy)]
pub(crate) struct Account {
    pub ids: (u16, u16),
    /// `None` for services: they have no desktop.
    pub approved: Option<Approved>,
}

#[derive(Clone, Copy)]
pub(crate) struct Approved {
    /// The sign-in that has asked for it, see `Limits::asker`
    pub asker: u32,
    /// Digest of the image that was shown
    pub image: [u8; 32],
}

/// CreateProcess answers ERROR_ELEVATION_REQUIRED.
pub(crate) const NEEDED: &str = "wxe: the program needs an administrator";
pub(crate) const CHANGED: &str = "wxe: the program is not the one that was approved";

/// A Windows program that an administrator has agreed to. It gets nothing of
/// its creator but the language: no variables, handles, streams or jobs.
/// Returns its number and a handle with which the creator can wait for it.
#[cfg(target_arch = "x86_64")]
pub(crate) fn start(
    path: &str, args: &str, folder: &str, approved: Approved, show: Option<u8>,
) -> Result<(u32, u64), &'static str> {
    if !windows_setup::available() {
        return Err("the account of installations is taken");
    }
    let environment = crate::syscall::windows::elevate::environment().ok_or("its variables cannot be read")?;
    let mut handle = 0;
    let name = path.rsplit('/').next().unwrap_or("windows");
    let tid = load_and_run_with_args_x86_64(
        path, name, args::CommandLine::of(args), super::super::SpawnStdio::NONE, None, Some(folder), Some(environment), 0,
        Some(&mut handle), false, None, show, None,
        Some(Account { ids: (windows_setup::UID, windows_setup::GID), approved: Some(approved) }), false,
    )?;
    Ok((tid, handle))
}

/// A service of the machine for an ordinary account. The caller has found the
/// program in the registry and gets no handle to it.
#[cfg(target_arch = "x86_64")]
pub(crate) fn start_service(
    path: &str, args: &str, folder: &str, environment: Vec<String>, ids: (u16, u16),
) -> Result<u32, &'static str> {
    let name = path.rsplit('/').next().unwrap_or("windows");
    load_and_run_with_args_x86_64(
        path, name, args::CommandLine::of(args), super::super::SpawnStdio::NONE, None, Some(folder), Some(environment), 0,
        None, false, None, None, None, Some(Account { ids, approved: None }), false,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Level {
    /// The manifest says nothing.
    Unknown,
    Invoker,
    /// Whatever the user has
    Highest,
    Administrator,
}

/// `requestedExecutionLevel` of a manifest. Many have others in comments.
pub(crate) fn level(xml: &str) -> Level {
    const TAG: &str = "requestedExecutionLevel";
    let mut rest = xml;
    let tag = loop {
        let Some(at) = rest.find(TAG) else { return Level::Unknown };
        match rest.find("<!--") {
            Some(comment) if comment < at => {
                let Some(end) = rest[comment..].find("-->") else { return Level::Unknown };
                rest = &rest[comment + end + 3..];
            }
            _ => break &rest[at + TAG.len()..],
        }
    };
    let tag = tag.split('>').next().unwrap_or("");
    let value = tag.match_indices("level").find_map(|(at, name)| {
        tag[..at].ends_with(|c: char| c.is_ascii_whitespace()).then_some(())?;
        let value = tag[at + name.len()..].trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        value[1..].split(quote).next()
    });
    match value {
        Some("requireAdministrator") => Level::Administrator,
        Some("highestAvailable") => Level::Highest,
        Some(_) => Level::Invoker,
        None => Level::Unknown,
    }
}

/// Old setup programs do not say what they need. As in Windows the name tells,
/// for 32-bit programs outside of the system.
pub(crate) fn setup_name(path: &str) -> bool {
    let system = crate::syscall::windows::places::on_drive(path)
        .is_some_and(|rest| rest.get(..9).is_some_and(|start| start.eq_ignore_ascii_case("/Windows/")));
    let name = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    !system && ["setup", "install", "update"].iter().any(|word| name.contains(word))
}

fn wants(data: &[u8], info: &PeImageInfo, path: &str) -> Level {
    match assembly::embedded(data, info).map_or(Level::Unknown, level) {
        Level::Unknown if info.i386 && !managed::needs_shim(data, info) && setup_name(path) => Level::Administrator,
        level => level,
    }
}

/// Whether the user of this process has to ask somebody first
fn asks(level: Level) -> bool {
    let (uid, _) = crate::task::scheduler::current_process_identity();
    if windows_setup::installer(uid) || uid < 1000 {
        return false;
    }
    match level {
        Level::Administrator => true,
        Level::Highest => users::lookup_uid(uid)
            .is_some_and(|user| crate::syscall::handlers::authorization::administrator(uid, user.gid)),
        Level::Unknown | Level::Invoker => false,
    }
}

/// `__COMPAT_LAYER=RunAsInvoker`: the starter does without these rights.
fn without(environment: Option<&[String]>) -> bool {
    environment.unwrap_or(&[]).iter().filter_map(|entry| entry.split_once('=')).any(|(name, value)| {
        name.eq_ignore_ascii_case("__COMPAT_LAYER")
            && value.split_ascii_whitespace().any(|word| word.trim_start_matches(['!', '#']).eq_ignore_ascii_case("RunAsInvoker"))
    })
}

/// Whether the sign-in that a new process belongs to is over. Signing out ends
/// all processes with this mark. The mark is already set here, so either that
/// finds the process or this sees the end.
pub(super) fn too_late(tid: u32) -> bool {
    let asker = crate::task::scheduler::thread_limits(tid).map_or(0, |limits| limits.asker);
    asker != 0 && crate::syscall::handlers::sys_desktop_session(0) != asker
}

/// Before anything of the program is used: the bytes are those that will run.
pub(super) fn check(
    account: Option<&Account>, data: &[u8], info: &PeImageInfo, path: &str, environment: Option<&[String]>,
) -> Result<(), &'static str> {
    match account {
        Some(Account { approved: Some(approved), .. }) => {
            if crate::crypto::sha256::sha256(data) == approved.image { Ok(()) } else { Err(CHANGED) }
        }
        Some(_) => Ok(()),
        None if asks(wants(data, info, path)) && !without(environment) => Err(NEEDED),
        None => Ok(()),
    }
}

/// A program that somebody wants to start with the rights of an administrator
pub(crate) struct Candidate {
    /// Without links
    pub path: String,
    pub image: [u8; 32],
    /// Whether it cannot start without them
    pub needed: bool,
}

/// The caller has to be able to read the file itself.
pub(crate) fn candidate(path: &str) -> Result<Candidate, &'static str> {
    use crate::fs::{permissions::{check_permission, PERM_READ}, vfs};
    let path = crate::task::app_id::real_path(path);
    let (uid, gid, mode) = vfs::get_permissions(&path).map_err(|_| "there is no such file")?;
    if !check_permission(uid, gid, mode, PERM_READ) {
        return Err("Permission denied");
    }
    let data = image::program(&path)?;
    let info = inspect_pe_inner(&data, true, true)?;
    if info.is_dll {
        return Err("wxe: DLL is not a process image");
    }
    let needed = asks(wants(&data, &info, &path));
    Ok(Candidate { image: crate::crypto::sha256::sha256(&data), path, needed })
}
