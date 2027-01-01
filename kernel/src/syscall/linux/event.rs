//! Linux eventfd counters and epoll readiness over the existing poll backends.
//! Never traverse the scheduler, poll a driver, or copy user memory with an
//! event lock held. IDs are independent of descriptor numbers (dup/fork).
use super::*;
pub(super) mod inotify;
pub(super) mod signalfd;
pub(super) mod timerfd;
use crate::{
    ipc::watch::{notify, Source, Waiter},
    fs::fd_table::{FdKind, MAX_FDS},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};

const CLOEXEC: u32 = 0x80000;
const NONBLOCK: u32 = 0x800;
const SEMAPHORE: u32 = 1;
const ONESHOT: u32 = 1 << 30;
const EDGE: u32 = 1 << 31;
const EVENT_SIZE: usize = 12; // packed on Linux x86_64
const COUNTER_MAX: u64 = u64::MAX - 1;
const EMFILE: i32 = 24;

struct Handle {
    id: u32,
    refs: usize,
    object: Arc<Object>,
}

enum Object {
    Pid(scheduler::pidfd::Target, core::sync::atomic::AtomicBool),
    Inotify(inotify::Notify),
    Signal(signalfd::SignalFd),
    Timer(timerfd::Timer),
    Counter {
        state: Spinlock<Counter>,
        semaphore: bool,
    },
    Epoll(Spinlock<Vec<Watch>>),
}

struct Counter {
    value: u64,
    // Preserve transitions even if the client drains and refills an eventfd
    // between waits. Take the value and sequence in the same critical section.
    writes: u64,
}

#[derive(Clone, Copy)]
struct Watch {
    fd: u32,
    kind: FdKind,
    mask: u32,
    data: [u8; 8],
    last: u32,
    writes: u64,
    reads: u32,
    disabled: bool,
    /// Differs in every registration, also in an equal one that follows.
    change: u64,
}

/// Bound for all Linux programs together. An Android app has two for each
/// thread with a message queue.
const MAX_HANDLES: usize = 16384;
/// Handles that programs with very many descriptors leave to the others
const KEPT_FREE: usize = 2048;

/// Sorted by number, as every wait looks its handles up.
struct Handles(Vec<Handle>);

impl Handles {
    fn position(&self, id: u32) -> Option<usize> { self.0.binary_search_by_key(&id, |h| h.id).ok() }
    fn get(&self, id: u32) -> Option<&Handle> { self.position(id).map(|i| &self.0[i]) }
    fn iter(&self) -> core::slice::Iter<'_, Handle> { self.0.iter() }
}

static HANDLES: Spinlock<Handles> = Spinlock::new(Handles(Vec::new()));
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
static NEXT_CHANGE: AtomicU64 = AtomicU64::new(1);

fn lookup(id: u32) -> Option<Arc<Object>> {
    HANDLES
        .lock()
        .get(id)
        .map(|h| h.object.clone())
}

pub(crate) fn event_incref(id: u32) {
    try_event_incref(id);
}

pub(crate) fn try_event_incref(id: u32) -> bool {
    let mut table = HANDLES.lock();
    let Some(i) = table.position(id) else { return false; };
    let handle = &mut table.0[i];
    let Some(next) = handle.refs.checked_add(1) else { return false; };
    handle.refs = next;
    true
}

pub(crate) fn event_decref(id: u32) {
    let mut list = HANDLES.lock();
    if let Some(i) = list.position(id) {
        list.0[i].refs -= 1;
        if list.0[i].refs == 0 {
            let removed = list.0.remove(i);
            drop(list);
            drop(removed);
        }
    }
}

pub(super) fn name(id: u32) -> &'static str {
    match lookup(id).as_deref() {
        Some(Object::Pid(..)) => "anon_inode:[pidfd]",
        Some(Object::Epoll(_)) => "anon_inode:[eventpoll]",
        Some(Object::Inotify(_)) => "anon_inode:inotify",
        Some(Object::Signal(_)) => "anon_inode:[signalfd]",
        Some(Object::Timer(_)) => "anon_inode:[timerfd]",
        _ => "anon_inode:[eventfd]",
    }
}

const PIDFD_THREAD: u32 = 0x80;

pub(super) fn pidfd_open(pid: i32, flags: u32) -> u64 {
    if pid <= 0 || flags & !(NONBLOCK | PIDFD_THREAD) != 0 {
        return linux_err(EINVAL);
    }
    use scheduler::pidfd::Error;
    let target = match scheduler::pidfd::open(pid as u32, flags & PIDFD_THREAD != 0) {
        Ok(target) => target,
        Err(Error::Missing) => return linux_err(ESRCH),
        Err(Error::NotLeader) => return linux_err(ENOENT),
    };
    let nonblock = core::sync::atomic::AtomicBool::new(flags & NONBLOCK != 0);
    install(Arc::new(Object::Pid(target, nonblock)), flags | CLOEXEC)
}

/// Snapshot identity and status flags before entering the scheduler wait.
/// Closing or reusing the descriptor cannot change the selected child.
pub(super) fn pidfd_wait(fd: u32) -> Result<(scheduler::LinuxChildren, bool), i32> {
    let FdKind::LinuxEvent { id } = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind else {
        return Err(EBADF);
    };
    let object = lookup(id).ok_or(EBADF)?;
    let Object::Pid(target, flag) = &*object else {
        return Err(EBADF);
    };
    Ok((scheduler::LinuxChildren::PidFd(*target), flag.load(Ordering::Acquire)))
}

pub(super) fn legacy_create(size: i32) -> u64 {
    if size <= 0 {
        return linux_err(EINVAL);
    }
    create(None, 0)
}

pub(super) fn create(init: Option<u32>, flags: u32) -> u64 {
    let allowed = if init.is_some() {
        CLOEXEC | NONBLOCK | SEMAPHORE
    } else {
        CLOEXEC
    };
    if flags & !allowed != 0 {
        return linux_err(EINVAL);
    }
    let object = Arc::new(match init {
        Some(n) => Object::Counter {
            state: Spinlock::new(Counter {
                value: n as u64,
                writes: 0,
            }),
            semaphore: flags & SEMAPHORE != 0,
        },
        None => Object::Epoll(Spinlock::new(Vec::new())),
    });
    install(object, flags)
}

fn install(object: Arc<Object>, flags: u32) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let most = if scheduler::current_fd_many() { MAX_HANDLES - KEPT_FREE } else { MAX_HANDLES };
    {
        let mut list = HANDLES.lock();
        // Numbers count up, so the place is the end until they start over.
        let place = list.0.binary_search_by_key(&id, |h| h.id);
        let Some(i) = place.err().filter(|_| list.0.len() < most) else {
            return linux_err(EMFILE);
        };
        list.0.insert(i, Handle {
            id,
            refs: 1,
            object,
        });
    }
    let entry = crate::fs::fd_table::FdEntry {
        kind: FdKind::LinuxEvent { id },
        flags: crate::fs::fd_table::FdFlags {
            nonblock: flags & NONBLOCK != 0,
            cloexec: flags & CLOEXEC != 0,
        },
    };
    let Some(fd) = scheduler::current_fd_install(entry) else {
        event_decref(id);
        return linux_err(EMFILE);
    };
    fd as u64
}

impl Object {
    // O_NONBLOCK belongs to the open file description, FD_CLOEXEC to the FD.
    fn nonblock(&self) -> Option<&core::sync::atomic::AtomicBool> {
        match self {
            Object::Pid(_, flag) => Some(flag),
            Object::Signal(signal) => Some(&signal.nonblock),
            Object::Timer(timer) => Some(&timer.nonblock),
            _ => None,
        }
    }
}

pub(super) fn status(id: u32) -> Option<u64> {
    let obj = lookup(id)?;
    let nonblock = obj.nonblock()?.load(Ordering::Acquire);
    let thread = matches!(&*obj, Object::Pid(target, _) if target.thread_only);
    let mut flags = 2; // O_RDWR
    if thread { flags |= PIDFD_THREAD; }
    if nonblock { flags |= NONBLOCK; }
    Some(flags as u64)
}

pub(super) fn set_nonblock(fd: u32, enabled: bool) {
    let Some(entry) = scheduler::current_fd_get(fd) else { return };
    if let FdKind::LinuxEvent { id } = entry.kind {
        if let Some(obj) = lookup(id) {
            if let Some(flag) = obj.nonblock() {
                flag.store(enabled, Ordering::Release);
            }
        }
    }
}

pub(super) fn counter_io(id: u32, ptr: u64, len: u64, nonblock: bool, write: bool) -> u64 {
    let Some(obj) = lookup(id) else {
        return linux_err(EBADF);
    };
    if let Object::Timer(timer) = obj.as_ref() {
        return if write { linux_err(EINVAL) } else { timer.read(id, ptr, len) };
    }
    if let Object::Signal(signal) = obj.as_ref() {
        return if write { linux_err(EINVAL) } else { signal.read(ptr, len) };
    }
    if let Object::Inotify(notify) = obj.as_ref() {
        return if write { linux_err(EINVAL) } else { notify.read(ptr, len, nonblock) };
    }
    let Object::Counter { state, semaphore } = obj.as_ref() else {
        return linux_err(EINVAL);
    };
    if len < 8 || (write && len != 8) {
        return linux_err(EINVAL);
    }
    let delta = if write {
        let Some(bytes) = copy_user_bytes(ptr, 8, 8) else {
            return linux_err(EFAULT);
        };
        let n = u64::from_le_bytes(bytes[..].try_into().unwrap());
        if n == u64::MAX {
            return linux_err(EINVAL);
        }
        n
    } else {
        if !handlers::helpers::is_user_range_accessible(ptr, 8) {
            return linux_err(EFAULT);
        }
        0
    };
    let mut waiting: Option<(Waiter, bool)> = None;
    loop {
        let mut counter = state.lock();
        let old = counter.value;
        if (write && delta > COUNTER_MAX - old) || (!write && old == 0) {
            drop(counter);
            if nonblock {
                return linux_err(EAGAIN);
            }
            if scheduler::current_has_pending_signal() {
                return linux_err(EINTR);
            }
            match &waiting {
                Some((waiter, registered)) => data_wait::sleep_for(waiter, *registered, None),
                // Look again before the first sleep.
                None => {
                    let mut waiter = Waiter::default();
                    let registered = waiter.add(Source::Event(id));
                    waiting = Some((waiter, registered));
                }
            }
            continue;
        }
        let read = if *semaphore { 1 } else { old };
        if write {
            counter.value += delta;
            counter.writes = counter.writes.wrapping_add(1);
        } else {
            counter.value -= read;
        }
        drop(counter);
        notify(Source::Event(id));
        if !write && !copy_to_user_bytes(ptr, &read.to_le_bytes(), 8) {
            return linux_err(EFAULT);
        }
        return 8;
    }
}

// A readiness probe must not consume the inner queue, disarm one-shot
// watches or advance edge state. Only wait() commits these transitions.
fn readiness(w: &Watch, depth: u8) -> (bool, u32, u64, u32, u32) {
    let valid = scheduler::current_fd_get(w.fd).is_some_and(|e| e.kind == w.kind);
    let (revents, writes, reads) = if !valid {
        (0, 0, 0)
    } else if let FdKind::LinuxEvent { id } = w.kind {
        let (ready, writes) = object_ready(id, w.mask as i16, depth);
        (ready, writes, 0)
    } else {
        io::fd_readiness(w.kind, w.mask as i16)
    };
    let ready = revents as u32 & w.mask;
    let events = if w.mask & EDGE != 0 {
        let mut previous = w.last;
        if writes != w.writes {
            previous &= !1; // EPOLLIN
        }
        if reads != w.reads {
            previous &= !4; // EPOLLOUT
        }
        ready & !previous
    } else {
        ready
    };
    (valid, ready, writes, reads, events)
}

fn object_ready(id: u32, events: i16, depth: u8) -> (i16, u64) {
    match lookup(id).as_deref() {
        Some(Object::Epoll(list)) if depth < 2 && events & 1 != 0 => {
            let watches = list.lock().clone();
            for w in watches.iter().filter(|w| !w.disabled) {
                let (_, _, writes, _, pending) = readiness(w, depth + 1);
                if pending != 0 {
                    return (1, writes);
                }
            }
            (0, 0)
        }
        Some(Object::Pid(target, _)) => {
            use scheduler::pidfd::State;
            let readable = events & 0x41; // POLLIN | POLLRDNORM
            match target.state() {
                State::Live => (0, 0),
                State::Exited => (readable, 1),
                State::Reaped => (readable | 0x10, 2), // POLLHUP even if not requested
            }
        }
        Some(Object::Inotify(notify)) => notify.ready(events),
        Some(Object::Timer(timer)) => timer.ready(events),
        Some(Object::Signal(signal)) => signal.ready(events),
        Some(Object::Counter { state, .. }) => {
            let counter = state.lock();
            let n = counter.value;
            (
                events & ((n > 0) as i16 | (((n < COUNTER_MAX) as i16) << 2)),
                counter.writes,
            )
        }
        _ => (0, 0),
    }
}

/// What can wake a thread that waits for an object.
pub(super) enum Kind {
    /// Whoever changes it wakes the thread.
    Notifies,
    /// The arrival of one of these signals
    Signals(u64),
    Timer,
    /// Process exit does not notify the event handle. Check it each tick.
    Polled,
    /// The active watches with their events.
    Epoll(Vec<(FdKind, i16)>),
    /// It is gone.
    Gone,
}

pub(super) fn kind(id: u32) -> Kind {
    match lookup(id).as_deref() {
        Some(Object::Counter { .. } | Object::Inotify(_)) => Kind::Notifies,
        Some(Object::Signal(signal)) => Kind::Signals(signal.mask()),
        Some(Object::Timer(_)) => Kind::Timer,
        Some(Object::Pid(..)) => Kind::Polled,
        Some(Object::Epoll(list)) => Kind::Epoll(active(&list.lock()).collect()),
        None => Kind::Gone,
    }
}

fn active(watches: &[Watch]) -> impl Iterator<Item = (FdKind, i16)> + '_ {
    watches.iter().filter(|w| !w.disabled).map(|w| (w.kind, w.mask as i16))
}

/// Ticks until a timerfd ends. None if it is not set.
pub(super) fn timer_ticks(id: u32) -> Option<u32> {
    match lookup(id).as_deref() {
        Some(Object::Timer(timer)) => timer.ticks_left(),
        _ => None,
    }
}

pub(super) fn poll(id: u32, events: i16) -> i16 {
    object_ready(id, events, 0).0
}

fn epoll(fd: u32) -> Result<Arc<Object>, i32> {
    let FdKind::LinuxEvent { id } = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind else {
        return Err(EINVAL);
    };
    let obj = lookup(id).ok_or(EBADF)?;
    if !matches!(&*obj, Object::Epoll(_)) {
        return Err(EINVAL);
    }
    Ok(obj)
}

pub(super) fn control(epfd: u32, op: u32, fd: u32, ptr: u64) -> u64 {
    let obj = match epoll(epfd) {
        Ok(obj) => obj,
        Err(e) => return linux_err(e),
    };
    let Object::Epoll(list) = &*obj else {
        return linux_err(EINVAL);
    };
    if !(1..=3).contains(&op) || epfd == fd {
        return linux_err(EINVAL);
    }
    let Some(entry) = scheduler::current_fd_get(fd) else {
        return linux_err(EBADF);
    };
    let kind = entry.kind;
    #[cfg(target_arch = "x86_64")]
    let pollable = matches!(kind, FdKind::LinuxProc { file: module_dev::FD, .. });
    #[cfg(not(target_arch = "x86_64"))]
    let pollable = false;
    if !pollable && matches!(
        kind,
        FdKind::File { .. } | FdKind::LinuxProc { .. } | FdKind::LinuxFramebuffer { .. }
    ) {
        return linux_err(EPERM);
    }
    let mut watch = Watch {
        fd,
        kind,
        mask: 0,
        data: [0; 8],
        last: 0,
        writes: 0,
        reads: 0,
        disabled: false,
        change: NEXT_CHANGE.fetch_add(1, Ordering::Relaxed),
    };
    if op != 2 {
        let Some(b) = copy_user_bytes(ptr, EVENT_SIZE, EVENT_SIZE) else {
            return linux_err(EFAULT);
        };
        watch.mask = u32::from_le_bytes(b[0..4].try_into().unwrap()) | 0x18;
        watch.data.copy_from_slice(&b[4..12]);
    }
    // Support one nested event loop. Serialize only graph additions,
    // from validation through insertion. Reject chains in either order,
    // including dup aliases and cycles spanning shared descriptors.
    let mut graph = None;
    if let FdKind::LinuxEvent { id } = kind {
        if let Some(child) = lookup(id) {
            if let Object::Epoll(children) = &*child {
                if Arc::ptr_eq(&obj, &child) {
                    return linux_err(EINVAL);
                }
                if op == 1 {
                    let table = HANDLES.lock();
                    let nested = children.lock().iter().any(|w| match w.kind {
                        FdKind::LinuxEvent { id } => table.get(id).is_some_and(|h| matches!(&*h.object, Object::Epoll(_))),
                        _ => false,
                    });
                    let Some(parent) = table.iter().find(|h| Arc::ptr_eq(&h.object, &obj)) else {
                        return linux_err(EBADF);
                    };
                    if nested || table.iter().any(|h| match &*h.object {
                        Object::Epoll(watches) => watches.lock().iter().any(|w|
                            w.kind == FdKind::LinuxEvent { id: parent.id }),
                        _ => false,
                    }) {
                        return linux_err(ELOOP);
                    }
                    graph = Some(table);
                }
            }
        }
    }
    let _graph = graph;
    let mut entries = list.lock();
    entries.retain(|w| w.fd != fd || w.kind == kind);
    let at = entries.iter().position(|w| w.fd == fd);
    match (op, at) {
        (1, None) => entries.push(watch),
        (1, Some(_)) => return linux_err(EEXIST),
        (2, Some(i)) => {
            entries.swap_remove(i);
        }
        (3, Some(i)) => entries[i] = watch,
        _ => return linux_err(ENOENT),
    }
    drop(entries);
    drop(_graph);
    // Another thread may wait for this instance with the old list.
    if let Some(FdKind::LinuxEvent { id }) = scheduler::current_fd_get(epfd).map(|e| e.kind) {
        notify(Source::Event(id));
    }
    0
}

pub(super) fn pwait(fd: u32, ptr: u64, max: i32, ms: i32, mask: u64, len: u64) -> u64 {
    masked_wait(mask, len, || wait(fd, ptr, max, ms))
}

/// epoll_pwait2: the limit is a time instead of milliseconds.
pub(super) fn pwait2(fd: u32, ptr: u64, max: i32, time: u64, mask: u64, len: u64) -> u64 {
    let limit = if time == 0 {
        None
    } else {
        match read_timespec(time, false) {
            Ok([s, ns]) => Some(io::ms_to_ticks((s as u64).saturating_mul(1000)
                .saturating_add((ns as u64).div_ceil(1_000_000)))),
            Err(errno) => return linux_err(errno),
        }
    };
    masked_wait(mask, len, || wait_ticks(fd, ptr, max, limit))
}

pub(super) fn wait(fd: u32, ptr: u64, max: i32, ms: i32) -> u64 {
    wait_ticks(fd, ptr, max, (ms >= 0).then(|| io::ms_to_ticks(ms as u64)))
}

/// Without a limit it waits until something happens.
fn wait_ticks(fd: u32, ptr: u64, max: i32, ticks: Option<u32>) -> u64 {
    let obj = match epoll(fd) {
        Ok(obj) => obj,
        Err(e) => return linux_err(e),
    };
    let Object::Epoll(list) = &*obj else {
        return linux_err(EINVAL);
    };
    if max <= 0 || max > i32::MAX / EVENT_SIZE as i32 {
        return linux_err(EINVAL);
    }
    let limit = (max as usize).min(MAX_FDS);
    if ptr == 0 || ptr.checked_add((limit * EVENT_SIZE) as u64).is_none() {
        return linux_err(EFAULT);
    }
    let start = io::wait_start();
    // Size the snapshot to this epoll instance, independently of RLIMIT_NOFILE.
    let watches = list.lock().len();
    let mut snapshot = Vec::with_capacity(watches);
    let FdKind::LinuxEvent { id } = scheduler::current_fd_get(fd).map_or(FdKind::None, |e| e.kind) else {
        return linux_err(EBADF);
    };
    let mut data = data_wait::DataWait::default();
    loop {
        let mut count = 0;
        snapshot.clear();
        snapshot.extend_from_slice(&list.lock());
        for w in &snapshot {
            if w.disabled {
                continue;
            }
            let (valid, ready, writes, reads, events) = readiness(w, 0);
            if valid && ready == w.last && events == 0 {
                continue;
            }
            let mut active = list.lock();
            // Another thread may have taken the event and registered again. Then
            // what was seen above is no longer true.
            let Some(i) = active.iter().position(|a| {
                a.change == w.change
                    && !a.disabled
                    && a.last == w.last
                    && a.writes == w.writes
                    && a.reads == w.reads
            }) else {
                continue;
            };
            if !valid {
                active.swap_remove(i);
                continue;
            }
            active[i].last = ready;
            active[i].writes = writes;
            active[i].reads = reads;
            if events == 0 {
                continue;
            }
            active[i].disabled = w.mask & ONESHOT != 0;
            // Put a delivered watch last to avoid starving later descriptors.
            let reported = active.remove(i);
            active.push(reported);
            drop(active);
            let mut b = [0u8; EVENT_SIZE];
            b[..4].copy_from_slice(&events.to_le_bytes());
            b[4..].copy_from_slice(&w.data);
            if !copy_to_user_bytes(ptr + (count * EVENT_SIZE) as u64, &b, EVENT_SIZE) {
                return if count > 0 {
                    count as u64
                } else {
                    linux_err(EFAULT)
                };
            }
            count += 1;
            if count == limit {
                break;
            }
        }
        if count > 0 || ticks.is_some_and(|ticks| io::waited_ticks(start) >= ticks) {
            return count as u64;
        }
        if scheduler::current_has_pending_signal() {
            return linux_err(EINTR);
        }
        // Watches can change meanwhile. An edge-triggered one may leave data.
        if !data.covers(active(&snapshot)) {
            data.begin();
            for (kind, events) in active(&snapshot) {
                data.add(kind, events);
            }
            data.add_instance(id);
        }
        data.sleep(ticks.map(|ticks| ticks.saturating_sub(io::waited_ticks(start))));
    }
}
