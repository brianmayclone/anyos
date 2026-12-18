//! POSIX IPC names follow CLONE_NEWIPC. The kernel queue and open file
//! description have independent lifetimes, including after mq_unlink.
use super::*;
use crate::{
    fs::fd_table::{FdFlags, FdKind},
    ipc::posix_queue::{Message, Queue, MAX_BYTES, MAX_DEPTH},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{format, sync::Arc};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub(super) const DIR: u16 = 0x440;
pub(super) const ENTRY: u16 = DIR + 1;
pub(super) const FD: u16 = DIR + 2;
pub(super) const PREFIX: &str = "\0mqueue";
const O_NONBLOCK: u64 = 0o4000;
const EMSGSIZE: i32 = 90;
const ETIMEDOUT: i32 = 110;
type Names = Spinlock<Vec<Arc<Queue>>>;
static INITIAL: Names = Spinlock::new(Vec::new());
pub(super) struct Set(Names);
impl Set {
    pub fn new() -> Self {
        Self(Spinlock::new(Vec::new()))
    }
}
impl core::fmt::Debug for Set {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("POSIX queues")
    }
}

fn names<T>(f: impl FnOnce(&mut Vec<Arc<Queue>>) -> T) -> T {
    let identity = scheduler::current_linux_identity();
    let set = identity.ipc.as_ref().map_or(&INITIAL, |ns| &ns.1 .0);
    let mut list = set.lock();
    f(&mut list)
}

struct Description {
    queue: Arc<Queue>,
    access: u64,
    nonblock: AtomicBool,
}
struct Handle {
    id: u32,
    refs: u32,
    desc: Arc<Description>,
}
static HANDLES: Spinlock<Vec<Handle>> = Spinlock::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);

pub(super) fn retain(id: u32) -> bool {
    let mut table = HANDLES.lock();
    let Some(h) = table.iter_mut().find(|h| h.id == id) else {
        return false;
    };
    let Some(n) = h.refs.checked_add(1) else {
        return false;
    };
    h.refs = n;
    true
}

pub(super) fn release(id: u32) {
    let mut table = HANDLES.lock();
    if let Some(pos) = table.iter().position(|h| h.id == id) {
        table[pos].refs -= 1;
        if table[pos].refs == 0 {
            table.swap_remove(pos);
        }
    }
}

fn handle(id: u32) -> Option<Arc<Description>> {
    HANDLES
        .lock()
        .iter()
        .find(|h| h.id == id)
        .map(|h| h.desc.clone())
}

fn description(fd: u64) -> Result<Arc<Description>, i32> {
    let FdKind::LinuxProc { file: FD, pid, .. } =
        scheduler::current_fd_get(fd as u32).ok_or(EBADF)?.kind
    else {
        return Err(EBADF);
    };
    handle(pid).ok_or(EBADF)
}

fn install(queue: Arc<Queue>, flags: u64, cloexec: bool, mount: u32) -> Result<u64, i32> {
    let id = NEXT
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| EMFILE)?;
    let nonblock = flags & O_NONBLOCK != 0;
    let desc = Arc::new(Description {
        queue,
        access: flags & 3,
        nonblock: AtomicBool::new(nonblock),
    });
    {
        let mut table = HANDLES.lock();
        if table.len() >= 1024 {
            return Err(EMFILE);
        }
        table.try_reserve(1).map_err(|_| ENOMEM)?;
        table.push(Handle { id, refs: 1, desc });
    }
    let kind = FdKind::LinuxProc {
        file: FD,
        pid: id,
        position: 0,
        mount,
    };
    if let Some(fd) = scheduler::current_fd_alloc_flags(kind, FdFlags { cloexec, nonblock }) {
        return Ok(fd as u64);
    }
    release(id);
    Err(EMFILE)
}

fn key(ptr: u64) -> Result<String, i32> {
    let s = String::from(handlers::helpers::read_user_str_safe(ptr).ok_or(EFAULT)?);
    if s.is_empty() || matches!(s.as_str(), "." | "..") || s.contains('/') {
        return Err(EINVAL);
    }
    if s.len() > 255 {
        return Err(36);
    }
    Ok(s)
}

fn attrs(ptr: u64) -> Result<[u64; 4], i32> {
    let width = if compat32() { 4 } else { 8 };
    let bytes = handlers::helpers::copy_user_bytes(ptr, 4 * width, 32).ok_or(EFAULT)?;
    let mut out = [0; 4];
    for (value, chunk) in out.iter_mut().zip(bytes.chunks_exact(width)) {
        let mut raw = [0; 8];
        raw[..width].copy_from_slice(chunk);
        *value = u64::from_le_bytes(raw);
    }
    Ok(out)
}

fn permitted(q: &Queue, flags: u64) -> bool {
    let mask = match flags & 3 {
        0 => 4,
        1 => 2,
        2 => 6,
        _ => return false,
    };
    q.permits(
        scheduler::current_thread_uid(),
        scheduler::current_thread_gid(),
        mask,
    )
}

fn open(ptr: u64, flags: u64, mode: u64, attr: u64) -> Result<u64, i32> {
    let name = key(ptr)?;
    if flags & !(3 | 0o100 | 0o200 | 0o2000000 | O_NONBLOCK) != 0 || flags & 3 == 3 {
        return Err(EINVAL);
    }
    if let Some(q) = names(|list| list.iter().find(|q| q.name == name).cloned()) {
        if flags & 0o300 == 0o300 {
            return Err(EEXIST);
        }
        if !permitted(&q, flags) {
            return Err(EACCES);
        }
        return install(q, flags, true, 0);
    }
    if flags & 0o100 == 0 {
        return Err(ENOENT);
    }
    let (depth, size) = if attr == 0 {
        (MAX_DEPTH, MAX_BYTES)
    } else {
        let [_, depth, size, _] = attrs(attr)?;
        if !(1..=MAX_DEPTH as u64).contains(&depth) || !(1..=MAX_BYTES as u64).contains(&size) {
            return Err(EINVAL);
        }
        (depth as usize, size as usize)
    };
    let mode = mode as u16 & 0o777 & !scheduler::current_linux_identity().umask();
    let q = Queue::new(
        name,
        scheduler::current_thread_uid(),
        scheduler::current_thread_gid(),
        mode,
        depth,
        size,
    )
    .ok_or(28)?;
    let chosen = names(|list| {
        if let Some(old) = list.iter().find(|old| old.name == q.name) {
            return Ok(old.clone());
        }
        list.try_reserve(1).map_err(|_| ENOMEM)?;
        list.push(q.clone());
        Ok::<_, i32>(q.clone())
    })?;
    if !Arc::ptr_eq(&chosen, &q) {
        if flags & 0o200 != 0 {
            return Err(EEXIST);
        }
        if !permitted(&chosen, flags) {
            return Err(EACCES);
        }
    }
    install(chosen, flags, true, 0)
}

fn unlink(name: &str) -> Result<u64, i32> {
    let uid = scheduler::current_thread_uid();
    names(|list| {
        let index = list.iter().position(|q| q.name == name).ok_or(ENOENT)?;
        if uid != 0 && list[index].uid != uid {
            return Err(EPERM);
        }
        list.swap_remove(index);
        Ok(0)
    })
}

fn getset(fd: u64, new: u64, old: u64) -> Result<u64, i32> {
    let desc = description(fd)?;
    let width = if compat32() { 4 } else { 8 };
    if old != 0 && !handlers::helpers::is_user_range_writable(old, (width * 8) as u64) {
        return Err(EFAULT);
    }
    let prior = if new != 0 {
        let flags = attrs(new)?[0];
        if flags & !O_NONBLOCK != 0 {
            return Err(EINVAL);
        }
        desc.nonblock.swap(flags != 0, Ordering::AcqRel)
    } else {
        desc.nonblock.load(Ordering::Acquire)
    };
    if old != 0 {
        let q = &desc.queue;
        let mut buf = [0u8; 64];
        for (part, value) in buf.chunks_exact_mut(width).zip([
            if prior { O_NONBLOCK } else { 0 },
            q.depth as u64,
            q.size as u64,
            q.usage().0 as u64,
        ]) {
            part.copy_from_slice(&value.to_le_bytes()[..width]);
        }
        if !handlers::helpers::copy_to_user_bytes(old, &buf[..width * 8], 64) {
            return Err(EFAULT);
        }
    }
    Ok(0)
}

fn transfer(
    send: bool,
    fd: u64,
    ptr: u64,
    len: u64,
    prio: u64,
    timeout: u64,
    time32: bool,
) -> Result<u64, i32> {
    let desc = description(fd)?;
    if (send && desc.access == 0) || (!send && desc.access == 1) {
        return Err(EBADF);
    }
    let q = &desc.queue;
    if (send && len > q.size as u64) || (!send && len < q.size as u64) {
        return Err(EMSGSIZE);
    }
    let deadline = if timeout == 0 {
        None
    } else {
        let [s, n] = process::read_timespec(timeout, time32)?;
        Some((s as u128) * 1000 + (n as u128).div_ceil(1_000_000))
    };
    let mut message = if send {
        if prio >= 32768 {
            return Err(EINVAL);
        }
        let data = if len == 0 {
            Vec::new()
        } else {
            handlers::helpers::copy_user_bytes(ptr, len as usize, MAX_BYTES).ok_or(EFAULT)?
        };
        Some(Message {
            priority: prio as u32,
            data,
        })
    } else {
        if !handlers::helpers::is_user_range_writable(ptr, q.size as u64)
            || (prio != 0 && !handlers::helpers::is_user_range_writable(prio, 4))
        {
            return Err(EFAULT);
        }
        None
    };
    loop {
        if let Some(item) = message.take() {
            match q.send(item) {
                Ok(()) => return Ok(0),
                Err(item) => message = Some(item),
            }
        } else if let Some(item) = q.receive() {
            if (!item.data.is_empty()
                && !handlers::helpers::copy_to_user_bytes(ptr, &item.data, MAX_BYTES))
                || (prio != 0
                    && !handlers::helpers::copy_to_user_bytes(
                        prio,
                        &item.priority.to_ne_bytes(),
                        4,
                    ))
            {
                return Err(EFAULT);
            }
            return Ok(item.data.len() as u64);
        }
        if desc.nonblock.load(Ordering::Acquire) {
            return Err(EAGAIN);
        }
        if deadline.is_some_and(|end| crate::time::wall_clock_unix_ms() as u128 >= end) {
            return Err(ETIMEDOUT);
        }
        if scheduler::current_signal_interrupts_io() {
            return Err(EINTR);
        }
        handlers::sys_sleep(1);
    }
}

pub(super) fn syscall(nr: u64, a: u64, b: u64, c: u64, d: u64, e: u64, time32: bool) -> u64 {
    match nr {
        240 => open(a, b, c, d),
        241 => key(a).and_then(|s| unlink(&s)),
        242 | 243 => transfer(nr == 242, a, b, c, d, e, time32),
        245 => getset(a, b, c),
        _ => Err(ENOSYS),
    }
    .unwrap_or_else(linux_err)
}

pub(super) fn lookup(path: &str) -> Option<(u16, u32)> {
    if path == PREFIX {
        return Some((DIR, objects::current(objects::IPC)));
    }
    let name = path.strip_prefix(PREFIX)?.strip_prefix('/')?;
    names(|list| list.iter().find(|q| q.name == name).map(|q| (ENTRY, q.id)))
}

pub(super) fn unlink_path(path: &str) -> Option<u64> {
    let local = linux_strip_rootfs(path);
    let visible = mounts::pseudo(&local);
    let name = visible.strip_prefix(PREFIX)?.strip_prefix('/')?;
    Some(unlink(name).unwrap_or_else(linux_err))
}

pub(super) fn entries(ns: u32) -> Vec<(String, u32)> {
    if ns != objects::current(objects::IPC) {
        return Vec::new();
    }
    names(|list| list.iter().map(|q| (q.name.clone(), q.id)).collect())
}

fn queue(file: u16, id: u32) -> Option<Arc<Queue>> {
    match file {
        ENTRY => names(|list| list.iter().find(|q| q.id == id).cloned()),
        FD => handle(id).map(|d| d.queue.clone()),
        _ => None,
    }
}

pub(super) fn path(file: u16, id: u32) -> Option<String> {
    if file == DIR {
        return (objects::current(objects::IPC) == id).then(|| String::from(PREFIX));
    }
    Some(format!("{}/{}", PREFIX, queue(file, id)?.name))
}

pub(super) fn open_entry(abs: &str, file: u16, id: u32, flags: u64) -> u64 {
    let mount = mounts::proc_mount_id(abs);
    if mount == 0 || lookup(&mounts::pseudo(abs)) != Some((file, id)) {
        return linux_err(ENOENT);
    }
    if flags & 0o300 == 0o300 {
        return linux_err(EEXIST);
    }
    let cloexec = flags & 0o2000000 != 0;
    if file == DIR {
        if flags & 3 != 0 {
            return linux_err(EISDIR);
        }
        let kind = FdKind::LinuxProc {
            file: DIR,
            pid: id,
            position: 0,
            mount,
        };
        return scheduler::current_fd_alloc_flags(
            kind,
            FdFlags {
                cloexec,
                nonblock: false,
            },
        )
        .map_or_else(|| linux_err(EMFILE), u64::from);
    }
    if flags & 0o200000 != 0 {
        return linux_err(ENOTDIR);
    }
    if flags & opath::O_PATH != 0 {
        return linux_err(EOPNOTSUPP);
    }
    let Some(q) = queue(file, id) else {
        return linux_err(ENOENT);
    };
    if !permitted(&q, flags) {
        return linux_err(EACCES);
    }
    install(q, flags, cloexec, mount).unwrap_or_else(linux_err)
}

pub(super) fn access(path: &str, mode: u64) -> u64 {
    let Some((file, id)) = lookup(&mounts::pseudo(path)) else {
        return linux_err(ENOENT);
    };
    if file == DIR {
        return 0;
    }
    let Some(q) = queue(file, id) else {
        return linux_err(ENOENT);
    };
    if mode & 1 == 0
        && q.permits(
            scheduler::current_thread_uid(),
            scheduler::current_thread_gid(),
            mode as u16,
        )
    {
        0
    } else {
        linux_err(EACCES)
    }
}

pub(super) fn status(id: u32) -> Vec<u8> {
    let Some(desc) = handle(id) else {
        return Vec::new();
    };
    format!(
        "QSIZE:{:<10} NOTIFY:0     SIGNO:0     NOTIFY_PID:0     \n",
        desc.queue.usage().1
    )
    .into_bytes()
}

pub(super) fn readable(id: u32) -> bool {
    handle(id).is_some_and(|d| d.access != 1)
}

pub(super) fn flags(id: u32, change: Option<u64>) -> u64 {
    let Some(desc) = handle(id) else {
        return linux_err(EBADF);
    };
    if let Some(flags) = change {
        desc.nonblock
            .store(flags & O_NONBLOCK != 0, Ordering::Release);
        return 0;
    }
    desc.access
        | if desc.nonblock.load(Ordering::Acquire) {
            O_NONBLOCK
        } else {
            0
        }
}

pub(super) fn poll(id: u32, events: i16) -> i16 {
    let Some(desc) = handle(id) else {
        return 0x20;
    };
    let used = desc.queue.usage().0;
    events & (i16::from(used > 0) | (i16::from(used < desc.queue.depth) << 2))
}

pub(super) fn stat(file: u16, id: u32, ptr: u64, extended: bool) -> u64 {
    let writer = if extended {
        write_linux_statx
    } else {
        write_linux_stat
    };
    if file == DIR {
        writer(ptr, 62, 1, 1, 0, 0, 0, 0o1777, 0);
    } else {
        let Some(q) = queue(file, id) else {
            return linux_err(ENOENT);
        };
        writer(
            ptr,
            62,
            1 + q.id as u64,
            0,
            80,
            q.uid as u32,
            q.gid as u32,
            q.mode as u32,
            0,
        );
    }
    0
}
