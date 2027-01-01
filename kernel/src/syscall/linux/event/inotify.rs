//! Bounded, path-based notifications for LXE operations. Watch descriptors
//! and queues belong to the open file description, including across dup/fork.
//! No filesystem work or user copies occur under the event locks.
use super::*;
use alloc::collections::{BTreeMap, VecDeque};

pub(crate) const ACCESS: u32 = 0x01;
pub(crate) const MODIFY: u32 = 0x02;
pub(crate) const ATTRIB: u32 = 0x04;
pub(crate) const CLOSE_WRITE: u32 = 0x08;
pub(crate) const CLOSE_NOWRITE: u32 = 0x10;
pub(crate) const OPEN: u32 = 0x20;
pub(crate) const CREATE: u32 = 0x100;
pub(crate) const DELETE: u32 = 0x200;
const DELETE_SELF: u32 = 0x400;
const MOVE_SELF: u32 = 0x800;
const OVERFLOW: u32 = 0x4000;
const IGNORED: u32 = 0x8000;
const ONLYDIR: u32 = 1 << 24;
const DONT_FOLLOW: u32 = 1 << 25;
const MASK_CREATE: u32 = 1 << 28;
const MASK_ADD: u32 = 1 << 29;
/// The event is about a directory.
pub(crate) const ISDIR: u32 = 1 << 30;
const ONE_SHOT: u32 = 1 << 31;
// Account to the native creator, including watches installed via a
// duplicated or inherited descriptor. The global bound limits kernel
// allocations across users. No other lock is taken under this lock.
pub(crate) const MAX_WATCHES: usize = 16_384;
const MAX_SYSTEM_WATCHES: usize = 32_768;
static USAGE: Spinlock<(usize, BTreeMap<u16, usize>)> = Spinlock::new((0, BTreeMap::new()));

struct Charge(u16);
impl Charge {
    fn new(uid: u16) -> Option<Self> {
        let mut usage = USAGE.lock();
        if usage.0 >= MAX_SYSTEM_WATCHES {
            return None;
        }
        let count = usage.1.entry(uid).or_default();
        if *count >= MAX_WATCHES {
            return None;
        }
        *count += 1;
        usage.0 += 1;
        Some(Self(uid))
    }
}
impl Drop for Charge {
    fn drop(&mut self) {
        let mut usage = USAGE.lock();
        if let Some(count) = usage.1.get_mut(&self.0) {
            *count -= 1;
            if *count == 0 {
                usage.1.remove(&self.0);
            }
            usage.0 -= 1;
        }
    }
}
const MAX_EVENTS: usize = 256;
static ACTIVE: AtomicU32 = AtomicU32::new(0);
static COOKIE: AtomicU32 = AtomicU32::new(1);

struct PathWatch {
    _charge: Charge,
    wd: u32,
    mask: u32,
    directory: bool,
}

#[derive(Default)]
struct State {
    owner: u16,
    watches: BTreeMap<Arc<str>, PathWatch>,
    paths: BTreeMap<u32, Arc<str>>,
    next: u32,
    queue: VecDeque<Vec<u8>>,
    sequence: u64,
}

pub(super) struct Notify(Spinlock<State>);
impl Drop for Notify {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
impl Notify {
    pub(super) fn ready(&self, events: i16) -> (i16, u64) {
        let s = self.0.lock();
        (
            (if s.queue.is_empty() { 0 } else { events & 1 }),
            s.sequence,
        )
    }
    pub(super) fn read(&self, ptr: u64, len: u64, nonblock: bool) -> u64 {
        if len == 0 {
            return 0;
        }
        let cap = len.min(64 * 1024) as usize;
        let mut bytes = Vec::new();
        loop {
            let mut s = self.0.lock();
            while let Some(record) = s.queue.front() {
                if bytes.len() + record.len() > cap {
                    if bytes.is_empty() {
                        return linux_err(EINVAL);
                    }
                    break;
                }
                bytes.extend_from_slice(record);
                s.queue.pop_front();
            }
            drop(s);
            if !bytes.is_empty() {
                return if copy_to_user_bytes(ptr, &bytes, cap) {
                    bytes.len() as u64
                } else {
                    linux_err(EFAULT)
                };
            }
            if nonblock {
                return linux_err(EAGAIN);
            }
            if scheduler::current_has_pending_signal() {
                return linux_err(EINTR);
            }
            crate::net::wait_for_poll_progress();
        }
    }
}
impl State {
    fn push(&mut self, wd: u32, mask: u32, cookie: u32, name: &str) {
        if self.queue.len() > MAX_EVENTS {
            return;
        }
        let (wd, mask, cookie, name) = if self.queue.len() == MAX_EVENTS {
            (u32::MAX, OVERFLOW, 0, "")
        } else {
            (wd, mask, cookie, name)
        };
        let n = if name.is_empty() {
            0
        } else {
            (name.len() + 1).next_multiple_of(16)
        };
        let mut record = alloc::vec![0;16+n];
        for (i, v) in [wd, mask, cookie, n as u32].iter().enumerate() {
            record[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        record[16..16 + name.len()].copy_from_slice(name.as_bytes());
        if self.queue.back() != Some(&record) {
            self.queue.push_back(record);
            self.sequence = self.sequence.wrapping_add(1);
        }
    }
    fn remove(&mut self, wd: u32) -> bool {
        let Some(path) = self.paths.remove(&wd) else {
            return false;
        };
        self.watches.remove(&path);
        self.push(wd, IGNORED, 0, "");
        true
    }

    fn deliver(&mut self, path: &str, event: u32, cookie: u32, new_path: Option<&str>) {
        let (event, directory) = (event & !ISDIR, event & ISDIR);
        // Only the exact path and its immediate parent can match. Keep
        // delivery cost independent of unrelated project directories.
        if let Some((parent, name)) = path.rsplit_once('/') {
            let parent = if parent.is_empty() { "/" } else { parent };
            if let Some(w) = self.watches.get(parent) {
                if w.directory && w.mask & event != 0 {
                    let (wd, once) = (w.wd, w.mask & ONE_SHOT != 0);
                    self.push(wd, event | directory, cookie, case_names::shown(name));
                    if once {
                        self.remove(wd);
                    }
                }
            }
        }
        let Some(w) = self.watches.get(path) else {
            return;
        };
        let (wd, mask) = (w.wd, w.mask);
        let kind = match event {
            DELETE => DELETE_SELF,
            0x40 => MOVE_SELF,
            0x80 | CREATE => 0,
            other => other,
        };
        let selected = mask & kind != 0;
        if selected {
            // A directory that goes or moves does not say what it was.
            let directory = if kind == DELETE_SELF || kind == MOVE_SELF { 0 } else { directory };
            self.push(wd, kind | directory, 0, "");
        }
        if event == DELETE || selected && mask & ONE_SHOT != 0 {
            self.remove(wd);
        } else if let Some(new) = new_path {
            if let Some(replaced) = self.watches.get(new) {
                let (old, flags) = (replaced.wd, replaced.mask);
                if flags & DELETE_SELF != 0 {
                    self.push(old, DELETE_SELF, 0, "");
                }
                self.remove(old);
            }
            if let Some(watch) = self.watches.remove(path) {
                let key: Arc<str> = Arc::from(new);
                self.paths.insert(wd, key.clone());
                self.watches.insert(key, watch);
            }
        }
    }
}

pub(in crate::syscall::linux) fn init(flags: u32) -> u64 {
    if flags & !(CLOEXEC | NONBLOCK) != 0 {
        return linux_err(EINVAL);
    }
    let state = State {
        owner: scheduler::current_thread_uid(),
        ..State::default()
    };
    ACTIVE.fetch_add(1, Ordering::Relaxed);
    install(
        Arc::new(Object::Inotify(Notify(Spinlock::new(state)))),
        flags,
    )
}
fn handle(fd: u32) -> Result<(u32, Arc<Object>), i32> {
    let FdKind::LinuxEvent { id } = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind else {
        return Err(EINVAL);
    };
    Ok((id, lookup(id).ok_or(EBADF)?))
}
pub(in crate::syscall::linux) fn add(fd: u32, ptr: u64, mask: u32) -> u64 {
    if mask & 0xfff == 0 || (mask & MASK_CREATE != 0 && mask & MASK_ADD != 0) {
        return linux_err(EINVAL);
    }
    let (_, obj) = match handle(fd) {
        Ok(obj) => obj,
        Err(e) => return linux_err(e),
    };
    let Object::Inotify(notify) = obj.as_ref() else {
        return linux_err(EINVAL);
    };
    let path = match linux_translate_user_path(ptr)
        .and_then(|path| linux_resolve_translated_path(&path, mask & DONT_FOLLOW == 0, false))
    {
        Ok(path) => path,
        Err(e) => return linux_err(e),
    };
    let st = match crate::fs::vfs::lstat(&path) {
        Ok(st) => st,
        Err(e) => return linux_fs_err(e),
    };
    let check = fs::linux_check_access(&st, 4);
    if check != 0 {
        return check;
    }
    // Names in a folder are as private as its list.
    if let Err(e) = crate::fs::vfs::foreign::read(&path) {
        return linux_fs_err(e);
    }
    let directory = st.file_type == crate::fs::file::FileType::Directory;
    if mask & ONLYDIR != 0 && !directory {
        return linux_err(ENOTDIR);
    }
    let mut s = notify.0.lock();
    if let Some(w) = s.watches.get_mut(path.as_str()) {
        if mask & MASK_CREATE != 0 {
            return linux_err(EEXIST);
        }
        w.mask = if mask & MASK_ADD != 0 {
            w.mask | mask
        } else {
            mask
        };
        return w.wd as u64;
    }
    if s.next == i32::MAX as u32 {
        return linux_err(28);
    }
    let Some(charge) = Charge::new(s.owner) else {
        return linux_err(28);
    };
    s.next += 1;
    let wd = s.next;
    let key: Arc<str> = Arc::from(path);
    s.paths.insert(wd, key.clone());
    s.watches.insert(
        key,
        PathWatch {
            _charge: charge,
            wd,
            mask,
            directory,
        },
    );
    wd as u64
}
pub(in crate::syscall::linux) fn remove(fd: u32, wd: u32) -> u64 {
    let (id, obj) = match handle(fd) {
        Ok(obj) => obj,
        Err(e) => return linux_err(e),
    };
    let Object::Inotify(notify) = obj.as_ref() else {
        return linux_err(EINVAL);
    };
    let mut s = notify.0.lock();
    if !s.remove(wd) {
        return linux_err(EINVAL);
    }
    drop(s);
    super::notify(Source::Event(id));
    0
}
pub(in crate::syscall::linux) fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed) != 0
}
fn emit(path: &str, mask: u32, cookie: u32, new: Option<&str>) {
    if !active() {
        return;
    }
    let handles: Vec<_> = HANDLES
        .lock()
        .iter()
        .filter(|h| matches!(h.object.as_ref(), Object::Inotify(_)))
        .map(|h| (h.id, h.object.clone()))
        .collect();
    for (id, object) in handles {
        if let Object::Inotify(n) = object.as_ref() {
            let changed = {
                let mut state = n.0.lock();
                let before = state.sequence;
                state.deliver(path, mask, cookie, new);
                state.sequence != before
            };
            if changed {
                super::notify(Source::Event(id));
            }
        }
    }
}
pub(in crate::syscall::linux) fn notify(path: &str, mask: u32) {
    emit(path, mask, 0, None);
}
fn directory(path: &str) -> u32 {
    let is = |st: crate::fs::vfs::StatResult| st.file_type == crate::fs::file::FileType::Directory && !st.is_symlink;
    if crate::fs::vfs::lstat(path).is_ok_and(is) { ISDIR } else { 0 }
}
/// Like `notify`, for a path that still exists and can be a directory.
pub(in crate::syscall::linux) fn changed(path: &str, mask: u32) {
    if active() {
        notify(path, mask | directory(path));
    }
}
pub(in crate::syscall::linux) fn modified(id: u32, n: u64) {
    if active() && n > 0 && (n as i64) > 0 {
        if let Ok(path) = crate::fs::vfs::get_fd_path(id) {
            notify(&path, MODIFY);
        }
    }
}
pub(in crate::syscall::linux) fn rename(old: &str, new: &str) {
    if !active() || old == new {
        return;
    }
    let cookie = COOKIE.fetch_add(1, Ordering::Relaxed);
    let directory = directory(new);
    emit(old, 0x40 | directory, cookie, Some(new));
    emit(new, 0x80 | directory, cookie, None);
}
