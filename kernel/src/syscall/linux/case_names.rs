//! Names that differ only in letter case. The volume is shared with every
//! other program of anyOS and folds case, Linux does not. Of such names all
//! but one are stored with a suffix, "xt_mark.h.~00~", which Linux programs
//! never see. Its digits are the upper-case letters of the name.
//!
//! LIST names the few directories that have some, so that all others cost no
//! lookup. The package tool and scripts/lxe-base.py write it.
use crate::sync::spinlock::Spinlock;
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

const LIST: &str = "/var/lib/lxe/case-names";

pub(super) struct Directories(Vec<String>);

static CACHE: Spinlock<Vec<(String, Option<Arc<Directories>>)>> = Spinlock::new(Vec::new());
static CHANGES: AtomicU32 = AtomicU32::new(0);

/// The directories of this Linux root. None, the usual case, if there are no
/// such names or for programs without one.
pub(super) fn of(rootfs: &str) -> Option<Arc<Directories>> {
    if rootfs.is_empty() {
        return None;
    }
    if let Some((_, known)) = CACHE.lock().iter().find(|(root, _)| root == rootfs) {
        return known.clone();
    }
    let changes = CHANGES.load(Ordering::Acquire);
    let list = crate::fs::vfs::read_file_to_vec(&alloc::format!("{rootfs}{LIST}")).ok()
        .and_then(|data| String::from_utf8(data).ok())
        .map(|text| text.lines().filter(|l| !l.is_empty()).map(String::from).collect::<Vec<_>>())
        .filter(|dirs| !dirs.is_empty())
        .map(|dirs| Arc::new(Directories(dirs)));
    let mut cache = CACHE.lock();
    if changes == CHANGES.load(Ordering::Acquire) && !cache.iter().any(|(root, _)| root == rootfs) {
        if cache.len() >= 16 {
            cache.remove(0);
        }
        cache.push((String::from(rootfs), list.clone()));
    }
    list
}

/// A file was created, renamed or removed.
pub(super) fn changed(path: &str) {
    let tail = path.len().checked_sub(LIST.len()).and_then(|at| path.get(at..));
    if tail.is_some_and(|tail| tail.eq_ignore_ascii_case(LIST)) {
        CHANGES.fetch_add(1, Ordering::AcqRel);
        CACHE.lock().clear();
    }
}

impl Directories {
    /// `dir` is a native path below `rootfs`.
    pub(super) fn contains(&self, rootfs: &str, dir: &str) -> bool {
        dir.strip_prefix(rootfs).is_some_and(|rel| {
            let rel = rel.trim_matches('/');
            self.0.iter().any(|d| d.eq_ignore_ascii_case(rel))
        })
    }

    /// Append the last component of a path, by its stored name if it has one.
    pub(super) fn push(&self, rootfs: &str, candidate: &mut String, component: &str) {
        if self.contains(rootfs, candidate) {
            let plain = candidate.len();
            candidate.push_str(&stored(component));
            if crate::fs::vfs::lstat(candidate).is_ok() {
                return;
            }
            candidate.truncate(plain);
        }
        candidate.push_str(component);
    }
}

fn stored(name: &str) -> String {
    let mut out = alloc::format!("{name}.~");
    let mut letters = name.bytes().filter(u8::is_ascii_alphabetic).peekable();
    while letters.peek().is_some() {
        let digit = (0..4).fold(0, |digit, _| {
            digit << 1 | letters.next().is_some_and(|b| b.is_ascii_uppercase()) as u32
        });
        out.push(char::from_digit(digit, 16).unwrap_or('0'));
    }
    out.push('~');
    out
}

/// The name a Linux program sees.
pub(super) fn shown(name: &str) -> &str {
    let plain = name.strip_suffix('~').and_then(|n| n.rsplit_once(".~")).map(|(plain, _)| plain);
    plain.filter(|plain| stored(plain) == name).unwrap_or(name)
}

pub(super) fn shown_path(path: String) -> String {
    if !path.contains(".~") {
        return path;
    }
    path.split('/').map(shown).collect::<Vec<_>>().join("/")
}
