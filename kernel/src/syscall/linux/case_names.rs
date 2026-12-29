//! Names that differ only in letter case. The volume is shared with every
//! other program of anyOS and folds case, Linux does not. Of such names all
//! but one are stored with a suffix, "xt_mark.h.~00~", which Linux programs
//! never see. Its digits are the upper-case letters of the name.
//!
//! Only few directories have some, all others cost no lookup. LIST names those
//! of packages. The package tool and scripts/lxe-base.py write it. Directories
//! in which a program made such a name itself carry a mark (`case_pairs`).
//!
//! A program can also want a name that looks like a stored one: `cp --backup`
//! makes "foo.~1~". `native` gives it a suffix of its own, so that none is taken
//! for the other. That happens once, where a path of a program becomes a path of
//! the volume, and `shown_path` is the way back. In a folder without such names
//! it keeps its own name, unless `shown` would change that, see `exactly`.
//!
//! Programs of the Linux root (`apart`) always mean one spelling. Android ones
//! only get a second file where making it would fail (`own_place`).
use crate::{fs::vfs::{self, FsError, StatResult}, sync::{mutex::Mutex, spinlock::Spinlock}};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

const LIST: &str = "/var/lib/lxe/case-names";
const NAME_MAX: usize = 255;
const EEXIST: i32 = 17;
const EXDEV: i32 = 18;

pub(super) struct Directories(Vec<String>);

static CACHE: Spinlock<Vec<(String, Option<Arc<Directories>>)>> = Spinlock::new(Vec::new());
static CHANGES: AtomicU32 = AtomicU32::new(0);
/// Held while a folder gets its mark, which takes its time on the disk.
static MARKING: Mutex<()> = Mutex::new(());

/// Whether names that differ in case are kept apart there.
pub(super) fn apart(path: &str) -> bool {
    super::path::linux_path_under_rootfs(super::LXE_ROOTFS, path)
}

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
    // A reserved name is a stored one itself.
    if !reserved(component) && (marked || list.is_some_and(|list| list.contains(rootfs, candidate))) {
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
    let start = entry.len();
    push(of(&root).as_deref(), &root, &mut entry, name, marked);
    let _ = exactly(&mut entry, start, name);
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

/// `dir` can end with a slash.
fn known(dir: &str) -> bool {
    inside(super::LXE_ROOTFS, dir.trim_end_matches('/'))
}

/// What is at `path`, whose last component is `name` and begins at `start`. If
/// only another letter case leads there, `path` becomes the place where `name`
/// itself is or belongs.
pub(super) fn exactly(path: &mut String, start: usize, name: &str) -> Result<StatResult, FsError> {
    let found = vfs::lstat(path);
    if !apart(path) {
        return found;
    }
    match &found {
        Ok(st) if st.other_case() => {
            path.truncate(start);
            path.push_str(&stored(name));
            // A folder gets its mark before the first such file is in it.
            // Without that, this is another file, which really has this name.
            match vfs::lstat(path) {
                Ok(st) if st.other_case() || !known(&path[..start]) => Err(FsError::NotFound),
                found => found,
            }
        }
        Err(FsError::NotFound) if lookalike(shown(name)) => {
            let plain = shown(name);
            let (dir, kept) = (&path[..start], reserved(plain));
            if kept && known(dir) {
                return found;
            }
            // Another program made it without the suffix, or there is no need of
            // one, as for most numbered backups.
            let made = alloc::format!("{dir}{plain}");
            let there = vfs::lstat(&made);
            let (is, pair) = (there.is_ok(), there.as_ref().is_ok_and(|st| st.other_case()));
            if is && !pair || !is && !kept && !known(dir) {
                *path = made;
                return there;
            }
            found
        }
        _ => found,
    }
}

/// A name is about to be created. If it is a stored one beside the other, the
/// folder gets its mark first.
pub(super) fn creating(path: &str) -> Result<(), i32> {
    let Some((dir, name)) = path.rsplit_once('/').filter(|(_, name)| name.ends_with('~')) else { return Ok(()) };
    let plain = shown(name);
    if plain == name || !apart(dir) || known(dir) {
        return Ok(());
    }
    let beside = vfs::lstat(&alloc::format!("{dir}/{plain}")).is_ok_and(|st| st.other_case());
    // Otherwise it is a file that has this very name.
    if beside || lookalike(plain) && vfs::lstat(path).is_err() { mark(dir) } else { Ok(()) }
}

/// From now on all names there that look like a stored one are taken for one,
/// so none may be there yet.
fn mark(dir: &str) -> Result<(), i32> {
    // The walk of a path does not look at the mark of the root itself.
    if dir == super::LXE_ROOTFS {
        return Err(EEXIST);
    }
    if crate::task::confinement::change(&super::linux_strip_rootfs(dir)).is_err() {
        return Err(super::EACCES);
    }
    let _one = MARKING.lock();
    if marked(dir) {
        return Ok(());
    }
    let names = vfs::read_dir(dir).map_err(super::path::fs_errno)?;
    if let Some(entry) = names.iter().find(|entry| lookalike(&entry.name)) {
        crate::serial_println!("lxe: {}/{} keeps names apart that differ only in case, rename it", dir, entry.name);
        return Err(EEXIST);
    }
    vfs::case_pairs::mark(dir).map_err(|_| EEXIST)
}

/// A directory is about to get another name. The list of the package tool does
/// not follow, a mark does. Without one, `mv` copies the files instead.
pub(super) fn moving(old: &str) -> Result<(), i32> {
    let Some(list) = apart(old).then(|| of(super::LXE_ROOTFS)).flatten() else { return Ok(()) };
    let old = old[super::LXE_ROOTFS.len()..].trim_matches('/');
    for dir in &list.0 {
        let below = dir.get(..old.len()).is_some_and(|start| start.eq_ignore_ascii_case(old))
            && matches!(dir.as_bytes().get(old.len()), None | Some(b'/'));
        let dir = alloc::format!("{}/{dir}", super::LXE_ROOTFS);
        if below && vfs::lstat(&dir).is_ok_and(|st| !st.case_pairs()) {
            vfs::case_pairs::mark(&dir).map_err(|_| EXDEV)?;
        }
    }
    Ok(())
}

/// `mv Ab ab` gives the file another spelling. It needs no stored name for
/// that, unless there is an "ab" already.
pub(super) fn respelled(old: &str, new: String) -> String {
    let Some((dir, name)) = new.rsplit_once('/') else { return new };
    let plain = alloc::format!("{dir}/{}", shown(name));
    if plain != new && plain.eq_ignore_ascii_case(old) && (vfs::lstat(&new).is_err() || !known(dir)) { plain } else { new }
}

/// Whether a lookup of this path can find nothing although such a file is
/// there, see `exactly`. Other programs that make one do not know this name.
pub(super) fn ambiguous(path: &str) -> bool {
    path.contains(".~") && path.split('/').any(reserved)
}

/// The path on the volume for one that a program of the Linux root has named.
/// Only names that look like stored ones differ. The last step is `exactly`.
pub(super) fn native(path: String) -> String {
    if !path.contains(".~") || !path.split('/').any(lookalike) {
        return path;
    }
    path.split('/').map(|name| if lookalike(name) { stored(name) } else { String::from(name) })
        .collect::<Vec<_>>().join("/")
}

/// The same for a file that somebody else has created just now.
pub(super) fn stored_path(path: &str) -> Option<String> {
    let (dir, name) = path.rsplit_once('/')?;
    vfs::lstat(path).ok().filter(|st| st.other_case() && apart(path))?;
    Some(alloc::format!("{dir}/{}", stored(name)))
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

/// Whether the volume could take this name for the stored one of another file.
fn lookalike(name: &str) -> bool {
    name.strip_suffix('~').and_then(|n| n.rsplit_once(".~")).is_some_and(|(plain, digits)| {
        digits.bytes().all(|b| b.is_ascii_hexdigit())
            && digits.len() == plain.bytes().filter(u8::is_ascii_alphabetic).count().div_ceil(4)
    })
}

/// Whether this is the stored name of another one.
fn reserved(name: &str) -> bool {
    shown(name).len() != name.len()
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
