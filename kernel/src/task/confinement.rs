//! Confinement of macOS programs that lock themselves in (`sandbox_init`).
//!
//! A browser does this in the processes that handle foreign content. The
//! process names the folders it still has to read. From then on it can open
//! nothing else and change nothing by name. `syscall::linux::confined` closes
//! the calls that reach the network and other processes. All threads share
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

#[derive(Debug)]
pub struct Confinement {
    /// Folder or file, and whether it may be read. The longest match counts.
    rules: Vec<(String, bool)>,
}

impl Confinement {
    /// `+/path` and `-/path`, each ended by a NUL.
    pub fn new(text: &[u8]) -> Option<Arc<Self>> {
        let mut rules = Vec::new();
        for rule in text.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let rule = core::str::from_utf8(rule).ok()?;
            let (allow, path) = match rule.as_bytes()[0] {
                b'+' => (true, &rule[1..]),
                b'-' => (false, &rule[1..]),
                _ => return None,
            };
            if !plain(path) || rules.len() == MAX_RULES {
                return None;
            }
            rules.push((String::from(path.trim_end_matches('/')), allow));
        }
        ACTIVE.fetch_add(1, Ordering::Release);
        Some(Arc::new(Self { rules }))
    }

    fn may_read(&self, path: &str) -> bool {
        plain(path)
            && self
                .rules
                .iter()
                .filter(|(folder, allow)| if *allow { within(path, folder) } else { within_any_case(path, folder) })
                // Of two rules for the same folder, the one that forbids.
                .max_by_key(|(folder, allow)| (folder.len(), !allow))
                .is_some_and(|(_, allow)| *allow)
    }
}

impl Drop for Confinement {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
    }
}

fn within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The volume finds a name in any case, so a rule that forbids has to hold for
/// each spelling. One that allows only holds for its own.
fn within_any_case(path: &str, folder: &str) -> bool {
    let same = |a: &str, b: &str| {
        a.chars().flat_map(char::to_uppercase).eq(b.chars().flat_map(char::to_uppercase))
            || a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
    };
    let mut parts = path.split('/').filter(|p| !p.is_empty() && *p != ".");
    folder.split('/').filter(|p| !p.is_empty()).all(|wanted| parts.next().is_some_and(|part| same(part, wanted)))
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
    if current().is_some() {
        crate::serial_verbose_println!("mxe: confined process may not change {}", path);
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
    if current().is_none() || harmless_device(path) || path.starts_with("/dev/fd/") {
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
