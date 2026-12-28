//! Confinement of macOS programs that lock themselves in (`sandbox_init`).
//!
//! A browser does this in the processes that handle foreign content. The
//! process names the folders it still has to read. From then on it can open
//! nothing else and change nothing by name. `syscall::linux::confined` closes
//! the calls that reach the network and other processes. The one process of a
//! browser that talks to servers names the folders of its data as well, where
//! it makes, renames and removes files, and asks for the internet. There it
//! makes no links and follows none, so that it stays in them. All threads share
//! the confinement, new ones inherit it, and there is no way back: a second
//! request is refused.
use crate::fs::vfs::FsError;
use crate::task::scheduler;
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicUsize, Ordering};

pub const MAX_BYTES: usize = 16 * 1024;
const MAX_RULES: usize = 64;

/// Existing confinements, so that other programs pay for one load only.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// From the least to the most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Access {
    None,
    Read,
    Change,
}

#[derive(Debug)]
pub struct Confinement {
    /// Folder or file, and what may be done there. The longest match counts.
    rules: Vec<(String, Access)>,
    internet: bool,
}

impl Confinement {
    /// `+/path` to read, `w/path` to change too, `-/path` for neither and `n`
    /// for the internet, each ended by a NUL.
    pub fn new(text: &[u8]) -> Option<Arc<Self>> {
        let mut rules = Vec::new();
        let mut internet = false;
        for rule in text.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let rule = core::str::from_utf8(rule).ok()?;
            if rule == "n" {
                internet = true;
                continue;
            }
            let (access, path) = match rule.as_bytes()[0] {
                b'+' => (Access::Read, &rule[1..]),
                b'w' => (Access::Change, &rule[1..]),
                b'-' => (Access::None, &rule[1..]),
                _ => return None,
            };
            let folder = path.trim_end_matches('/');
            if !plain(path) || rules.len() == MAX_RULES || (access == Access::Change && folder.is_empty()) {
                return None;
            }
            rules.push((String::from(folder), access));
        }
        ACTIVE.fetch_add(1, Ordering::Release);
        Some(Arc::new(Self { rules, internet }))
    }

    /// The folder that gives a right to this name, and the right. A rule gives
    /// it only in its own spelling. One that takes it away again, for the same
    /// folder or one further inside, holds for each spelling.
    fn rule(&self, path: &str) -> Option<(&str, Access)> {
        if !plain(path) {
            return None;
        }
        let (folder, given) = self
            .rules
            .iter()
            .filter(|(folder, access)| *access != Access::None && within(path, folder))
            .max_by_key(|(folder, access)| (depth(folder), core::cmp::Reverse(*access)))?;
        let left = self
            .rules
            .iter()
            .filter(|(inner, access)| access < given && depth(inner) >= depth(folder) && within_any_case(path, inner))
            .map(|(_, access)| *access)
            .min();
        Some((folder, left.unwrap_or(*given)))
    }

    pub fn may_read(&self, path: &str) -> bool {
        self.rule(path).is_some_and(|(_, access)| access >= Access::Read)
    }

    /// What is inside of a folder with this right, not the folder itself.
    /// `is_link` is asked for each folder on the way to the name: behind a
    /// link the rules would be about another place than the change.
    pub fn may_change(&self, path: &str, is_link: impl Fn(&str) -> bool) -> bool {
        let Some((folder, Access::Change)) = self.rule(path) else { return false };
        if depth(&path[folder.len()..]) == 0 {
            return false;
        }
        let end = path.trim_end_matches('/').len();
        !path[..end].match_indices('/').map(|(at, _)| at).filter(|at| *at > folder.len()).any(|at| is_link(&path[..at]))
    }

    pub fn has_internet(&self) -> bool {
        self.internet
    }
}

impl Drop for Confinement {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
    }
}

fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|part| !part.is_empty() && *part != ".")
}

fn depth(path: &str) -> usize {
    parts(path).count()
}

fn within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The volume finds a name in any case.
fn within_any_case(path: &str, folder: &str) -> bool {
    let same = |a: &str, b: &str| {
        a.chars().flat_map(char::to_uppercase).eq(b.chars().flat_map(char::to_uppercase))
            || a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
    };
    let mut there = parts(path);
    parts(folder).all(|wanted| there.next().is_some_and(|part| same(part, wanted)))
}

/// Absolute, without steps back.
fn plain(path: &str) -> bool {
    path.starts_with('/') && !path.split('/').any(|part| part == "..")
}

pub fn current() -> Option<Arc<Confinement>> {
    if ACTIVE.load(Ordering::Acquire) == 0 { None } else { scheduler::current_confinement() }
}

/// Opening a file or listing a folder. The path has no links left.
pub fn read(path: &str) -> Result<(), FsError> {
    match current() {
        Some(own) if !harmless_device(path) && !own.may_read(path) => {
            crate::serial_verbose_println!("mxe: confined process may not read {}", path);
            Err(FsError::PermissionDenied)
        }
        _ => Ok(()),
    }
}

/// Everything that alters a file or a folder by its name.
pub fn change(path: &str) -> Result<(), FsError> {
    match current() {
        // What cannot be looked at counts as a link, a missing folder does not.
        Some(own) if !own.may_change(path, |folder| match crate::fs::vfs::lstat(folder) {
            Ok(there) => there.is_symlink,
            Err(FsError::NotFound) => false,
            Err(_) => true,
        }) => {
            crate::serial_verbose_println!("mxe: confined process may not change {}", path);
            Err(FsError::PermissionDenied)
        }
        _ => Ok(()),
    }
}

/// A new name. Only for files: a folder could bring a link to the place that
/// another thread is about to use.
pub fn rename(old: &str, new: &str) -> Result<(), FsError> {
    if current().is_none() {
        return Ok(());
    }
    change(old)?;
    change(new)?;
    let there = crate::fs::vfs::lstat(old)?;
    if there.is_symlink || there.file_type != crate::fs::file::FileType::Regular {
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

/// Links could lead out of the folders where a process may change something.
pub fn link(path: &str) -> Result<(), FsError> {
    if current().is_some() {
        crate::serial_verbose_println!("mxe: confined process may not make the link {}", path);
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

pub fn open(path: &str, changes: bool) -> Result<(), FsError> {
    if changes && !matches!(path, "/dev/null" | "/dev/zero") { change(path) } else { read(path) }
}

fn harmless_device(path: &str) -> bool {
    matches!(path, "/dev/null" | "/dev/zero" | "/dev/random" | "/dev/urandom")
}

/// Names that the system answers itself: devices, terminals and `/proc`.
/// Only the own process and numbers about the computer stay visible.
pub fn hides(path: &str) -> bool {
    if ACTIVE.load(Ordering::Acquire) == 0 || !(path.starts_with("/dev/") || path.starts_with("/proc") || path.ends_with("/resolv.conf")) {
        return false;
    }
    let Some(own) = current() else { return false };
    if harmless_device(path) || path.starts_with("/dev/fd/") || (own.internet && path.ends_with("/etc/resolv.conf")) {
        return false;
    }
    let Some(entry) = path.strip_prefix("/proc/") else { return true };
    let (first, rest) = entry.split_once('/').unwrap_or((entry, ""));
    match first {
        "self" => rest == "net" || rest.starts_with("net/") || rest == "root" || rest.starts_with("root/"),
        "stat" | "uptime" | "meminfo" | "cpuinfo" | "loadavg" | "version" | "filesystems" => false,
        "sys" => !(rest.is_empty() || rest == "kernel" || rest.starts_with("kernel/")),
        _ => !first.parse::<u32>().is_ok_and(own_task) || rest == "root" || rest.starts_with("root/"),
    }
}

pub fn own_task(tid: u32) -> bool {
    scheduler::linux_pid_native(tid)
        .is_some_and(|tid| scheduler::linux_task_ids(scheduler::linux_process_id()).contains(&tid))
}
