//! Names that differ only in letter case. The volume is shared with every
//! other program of anyOS and folds case, Linux does not. Of such names all
//! but one are stored with a suffix, "xt_mark.h.~00~", which Linux programs
//! never see. Its digits are the upper-case letters of the name.
//!
//! Only few directories have some, all others cost no lookup. LIST names those
//! of packages. The package tool and scripts/lxe-base.py write it. Directories
//! in which a program made such a name itself carry a mark (`case_pairs`).
use crate::{fs::vfs, sync::spinlock::Spinlock};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

const LIST: &str = "/var/lib/lxe/case-names";
const NAME_MAX: usize = 255;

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
    let list = vfs::read_file_to_vec(&alloc::format!("{rootfs}{LIST}")).ok()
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

}

/// Append the last component of a path, by its stored name if it has one.
/// `marked` says whether the directory carries the mark.
pub(super) fn push(
    list: Option<&Directories>, rootfs: &str, candidate: &mut String, component: &str, marked: bool,
) {
    if marked || list.is_some_and(|list| list.contains(rootfs, candidate)) {
        let plain = candidate.len();
        candidate.push_str(&stored(component));
        if vfs::lstat(candidate).is_ok() {
            return;
        }
        candidate.truncate(plain);
    }
    candidate.push_str(component);
}

/// Whether the directory has such names.
pub(super) fn inside(rootfs: &str, dir: &str) -> bool {
    of(rootfs).is_some_and(|list| list.contains(rootfs, dir)) || marked(dir)
}

pub(super) fn marked(dir: &str) -> bool {
    vfs::lstat(dir).is_ok_and(|st| st.case_pairs())
}

/// Follow ancestors in the Linux namespace before selecting a mount for
/// a directory-entry operation. Never follow the final entry itself.
pub(super) fn namespace_entry(path: String) -> Result<String, i32> {
    if super::mounts::current().is_some() || super::user_folders::in_home(&path) {
        return super::linux_resolve_translated_path(&path, false, true);
    }
    let root = super::current_linux_rootfs();
    let Some((parent, name)) = path.rsplit_once('/') else { return Ok(path) };
    if !super::linux_path_under_rootfs(&root, parent) {
        return Ok(path);
    }
    let mut entry = super::linux_resolve_translated_path(parent, true, false)?;
    let marked = marked(&entry);
    entry.push('/');
    push(of(&root).as_deref(), &root, &mut entry, name, marked);
    Ok(entry)
}

/// A program makes `path`, and the volume says that it exists. If that is only
/// a name in other letters, this is the place for a file of its own.
pub(super) fn own_place(path: &str) -> Option<String> {
    let rootfs = super::current_linux_rootfs();
    let (dir, name) = path.rsplit_once('/')?;
    if rootfs.is_empty() || dir == rootfs || !super::linux_path_under_rootfs(&rootfs, dir)
        || shown(name) != name || !vfs::folds_case(dir)
    {
        return None;
    }
    let names = vfs::read_dir(dir).ok()?;
    let mut other = false;
    for entry in &names {
        if entry.name == name {
            return None;
        }
        other |= entry.name.eq_ignore_ascii_case(name);
    }
    let own = stored(name);
    if !other || own.len() > NAME_MAX || names.iter().any(|entry| entry.name.eq_ignore_ascii_case(&own)) {
        return None;
    }
    if crate::task::confinement::change(&super::linux_strip_rootfs(dir)).is_err() || super::mounts::readonly(dir) {
        return None;
    }
    // First the mark: without it the file would show its stored name.
    vfs::case_pairs::mark(dir).ok()?;
    Some(alloc::format!("{dir}/{own}"))
}

/// The same for a file that gets a new name. Only if it had a place of its own
/// before: package managers unpack both files beside their final names.
pub(super) fn own_place_after(old: &str, new: &str) -> Option<String> {
    let name = old.rsplit_once('/')?.1;
    if shown(name) == name || old.eq_ignore_ascii_case(new) { None } else { own_place(new) }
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
