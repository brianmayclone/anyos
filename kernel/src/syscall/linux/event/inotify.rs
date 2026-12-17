//! Bounded, path-based notifications for LXE operations. Watch descriptors
//! and queues belong to the open file description, including across dup/fork.
//! No filesystem work or user copies occur under the event locks.
use super::*;
use alloc::collections::VecDeque;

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
const ONE_SHOT: u32 = 1 << 31;
pub(crate) const MAX_WATCHES: usize = 128;
const MAX_EVENTS: usize = 256;
static ACTIVE: AtomicU32 = AtomicU32::new(0);
static COOKIE: AtomicU32 = AtomicU32::new(1);

struct PathWatch {
    path: String,
    wd: u32,
    mask: u32,
    directory: bool,
}

#[derive(Default)]
struct State {
    watches: Vec<PathWatch>,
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
    fn deliver(&mut self, path: &str, event: u32, cookie: u32, new_path: Option<&str>) {
        let mut i = 0;
        while i < self.watches.len() {
            let watch = &mut self.watches[i];
            let wd = watch.wd;
            let direct = path == watch.path;
            let (mask, name) = if direct {
                let kind = match event {
                    DELETE => DELETE_SELF,
                    0x40 => MOVE_SELF,
                    0x80 | CREATE => 0,
                    other => other,
                };
                (kind, "")
            } else if watch.directory && path.rsplit_once('/').is_some_and(|(p, _)| p == watch.path)
            {
                (event, path.rsplit('/').next().unwrap_or(""))
            } else {
                i += 1;
                continue;
            };
            let selected = watch.mask & mask != 0;
            let remove = direct && event == DELETE || selected && watch.mask & ONE_SHOT != 0;
            if direct {
                if let Some(new) = new_path {
                    watch.path = String::from(new);
                }
            }
            if selected {
                self.push(wd, mask, if direct { 0 } else { cookie }, name);
            }
            if remove {
                self.watches.remove(i);
                self.push(wd, IGNORED, 0, "");
            } else {
                i += 1;
            }
        }
    }
}

pub(in crate::syscall::linux) fn init(flags: u32) -> u64 {
    if flags & !(CLOEXEC | NONBLOCK) != 0 {
        return linux_err(EINVAL);
    }
    ACTIVE.fetch_add(1, Ordering::Relaxed);
    install(
        Arc::new(Object::Inotify(Notify(Spinlock::new(State::default())))),
        flags,
    )
}
fn handle(fd: u32) -> Result<Arc<Object>, i32> {
    let FdKind::LinuxEvent { id } = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind else {
        return Err(EINVAL);
    };
    lookup(id).ok_or(EBADF)
}
pub(in crate::syscall::linux) fn add(fd: u32, ptr: u64, mask: u32) -> u64 {
    if mask & 0xfff == 0 || (mask & MASK_CREATE != 0 && mask & MASK_ADD != 0) {
        return linux_err(EINVAL);
    }
    let obj = match handle(fd) {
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
    let directory = st.file_type == crate::fs::file::FileType::Directory;
    if mask & ONLYDIR != 0 && !directory {
        return linux_err(ENOTDIR);
    }
    let mut s = notify.0.lock();
    if let Some(w) = s.watches.iter_mut().find(|w| w.path == path) {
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
    if s.watches.len() >= MAX_WATCHES || s.next == i32::MAX as u32 {
        return linux_err(28);
    }
    s.next += 1;
    let wd = s.next;
    s.watches.push(PathWatch {
        path,
        wd,
        mask,
        directory,
    });
    wd as u64
}
pub(in crate::syscall::linux) fn remove(fd: u32, wd: u32) -> u64 {
    let obj = match handle(fd) {
        Ok(obj) => obj,
        Err(e) => return linux_err(e),
    };
    let Object::Inotify(notify) = obj.as_ref() else {
        return linux_err(EINVAL);
    };
    let mut s = notify.0.lock();
    let Some(i) = s.watches.iter().position(|w| w.wd == wd) else {
        return linux_err(EINVAL);
    };
    s.watches.remove(i);
    s.push(wd, IGNORED, 0, "");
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
        .map(|h| h.object.clone())
        .collect();
    for h in handles {
        if let Object::Inotify(n) = h.as_ref() {
            n.0.lock().deliver(path, mask, cookie, new);
        }
    }
}
pub(in crate::syscall::linux) fn notify(path: &str, mask: u32) {
    emit(path, mask, 0, None);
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
    emit(old, 0x40, cookie, Some(new));
    emit(new, 0x80, cookie, None);
}
