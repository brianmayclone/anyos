//! Event queues on top of epoll.
//!
//! The queue descriptor is the epoll descriptor, so it can itself be polled
//! and closed. Timers, user events and watched files have their own helper
//! descriptors.
use super::{errno, port};
use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::{Arc, Mutex};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Event {
    ident: u64,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: i64,
    udata: u64,
}

/// `struct kevent64_s`: for messages, their place in memory and their size.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Event64 {
    event: Event,
    extra: [u64; 2],
}

const READ: i16 = -1;
const WRITE: i16 = -2;
const VNODE: i16 = -4;
const PROC: i16 = -5;
const TIMER: i16 = -7;
const PORT: i16 = -8;
const USER: i16 = -10;

const ADD: u16 = 1;
const DELETE: u16 = 2;
const ENABLE: u16 = 4;
const DISABLE: u16 = 8;
const ONESHOT: u16 = 0x10;
const CLEAR: u16 = 0x20;
const RECEIPT: u16 = 0x40;
const DISPATCH: u16 = 0x80;
const ERROR: u16 = 0x4000;
const EOF: u16 = 0x8000;
const TRIGGER: u32 = 0x0100_0000;

struct Watch {
    event: Event,
    extra: [u64; 2],
    enabled: bool,
    /// Descriptor in the epoll set, for timers, processes and user events.
    helper: c_int,
    /// Regular files are always ready and cannot be added to epoll.
    file: bool,
}

#[derive(Default)]
struct Queue {
    watches: HashMap<(u64, i16), Watch>,
    helpers: HashMap<c_int, (u64, i16)>,
    /// Directions of descriptors that epoll does not tell again although the
    /// program has to hear of them: the caller had no room, or only the other
    /// direction wants each change once.
    late: Vec<(u64, i16)>,
    /// How many events it gave.
    given: u64,
}

/// Copies of a descriptor lead to the same queue.
static QUEUES: Mutex<Option<HashMap<c_int, Arc<Mutex<Queue>>>>> = Mutex::new(None);

pub fn try_hold() -> Option<super::fork::Held> {
    super::fork::try_hold(&QUEUES)
}

fn queue_of(kq: c_int) -> Option<Arc<Mutex<Queue>>> {
    QUEUES.lock().unwrap().as_ref()?.get(&kq).cloned()
}

/// `to` is a new number for what `from` is.
pub fn copied(from: c_int, to: c_int) {
    if to < 0 || from == to {
        return;
    }
    let mut all = QUEUES.lock().unwrap();
    let Some(all) = all.as_mut() else { return };
    let old = match all.get(&from).cloned() {
        Some(queue) => all.insert(to, queue),
        None => all.remove(&to),
    };
    release(old);
}

/// What an entry held, if no other descriptor leads to it.
fn release(old: Option<Arc<Mutex<Queue>>>) {
    let Some(old) = old.and_then(Arc::into_inner) else { return };
    for (helper, key) in old.into_inner().unwrap().helpers {
        if key.1 == PORT {
            port::unwatch_port(key.0 as u32, helper);
        }
        unsafe { libc::close(helper) };
    }
}

/// What the queues wait for, for a program that stands still.
pub fn overview() -> String {
    let mut text = String::new();
    let all = QUEUES.lock().unwrap();
    for (kq, queue) in all.iter().flatten() {
        let Ok(queue) = queue.try_lock() else {
            text += &format!("mxe: queue {kq} of process {} is in use\n", std::process::id());
            continue;
        };
        for ((ident, filter), w) in &queue.watches {
            let fd = if w.helper >= 0 { w.helper } else { *ident as c_int };
            let mut p = libc::pollfd { fd, events: libc::POLLIN | libc::POLLOUT, revents: 0 };
            let mut left: libc::itimerspec = unsafe { std::mem::zeroed() };
            unsafe {
                libc::poll(&mut p, 1, 0);
                if *filter == TIMER {
                    libc::timerfd_gettime(fd, &mut left);
                }
            }
            text += &format!("mxe: queue {kq} of process {} gave {}: {ident:x} filter {filter}, enabled {}, flags {:x}/{:x}, data {}, ready {:x}, left {}.{:09}\n",
                std::process::id(), queue.given, w.enabled, w.event.flags, w.event.fflags, w.event.data, p.revents, left.it_value.tv_sec, left.it_value.tv_nsec);
        }
    }
    text
}

/// Chromium makes a queue for each wait of a thread. What it watched has to go
/// with it, or the descriptors run out.
pub unsafe extern "C" fn close(fd: c_int) -> c_int {
    let old = QUEUES.lock().unwrap().as_mut().and_then(|all| all.remove(&fd));
    let result = libc::close(fd);
    let error = last_error();
    release(old);
    *libc::__errno_location() = error;
    result
}

pub unsafe extern "C" fn kqueue() -> c_int {
    let fd = libc::epoll_create1(0);
    if fd >= 0 {
        // A closed queue may have left an entry with the same number.
        release(QUEUES.lock().unwrap().get_or_insert_default().insert(fd, Default::default()));
    }
    fd
}

fn last_error() -> c_int {
    unsafe { *libc::__errno_location() }
}

/// Brings the epoll entry of a descriptor in line with its two filters.
unsafe fn update(kq: c_int, queue: &mut Queue, ident: u64) -> Result<(), c_int> {
    let mut events = 0u32;
    for (filter, bit) in [(READ, libc::EPOLLIN | libc::EPOLLRDHUP), (WRITE, libc::EPOLLOUT)] {
        if let Some(w) = queue.watches.get(&(ident, filter)).filter(|w| w.enabled && !w.file) {
            events |= bit as u32;
            if w.event.flags & CLEAR != 0 {
                events |= libc::EPOLLET as u32;
            }
        }
    }
    let fd = ident as c_int;
    let mut event = libc::epoll_event { events, u64: ident };
    if events == 0 {
        libc::epoll_ctl(kq, libc::EPOLL_CTL_DEL, fd, &mut event);
        return Ok(());
    }
    if libc::epoll_ctl(kq, libc::EPOLL_CTL_MOD, fd, &mut event) == 0 {
        return Ok(());
    }
    if last_error() == libc::ENOENT && libc::epoll_ctl(kq, libc::EPOLL_CTL_ADD, fd, &mut event) == 0 {
        return Ok(());
    }
    if last_error() == libc::EPERM {
        for filter in [READ, WRITE] {
            if let Some(w) = queue.watches.get_mut(&(ident, filter)) {
                w.file = true;
            }
        }
        return Ok(());
    }
    Err(last_error())
}

const HELPER: u64 = 1 << 32;

unsafe fn remove(kq: c_int, queue: &mut Queue, key: (u64, i16)) -> bool {
    let Some(w) = queue.watches.remove(&key) else { return false };
    if w.helper >= 0 {
        queue.helpers.remove(&w.helper);
        if key.1 == PORT {
            port::unwatch_port(key.0 as u32, w.helper);
        }
        libc::close(w.helper);
    } else {
        let _ = update(kq, queue, key.0);
    }
    true
}

unsafe fn arm_timer(fd: c_int, e: &Event) {
    const SECONDS: u32 = 1;
    const MICROSECONDS: u32 = 2;
    const NANOSECONDS: u32 = 4;
    const ABSOLUTE: u32 = 8;
    let unit = match e.fflags & 7 {
        SECONDS => 1_000_000_000,
        MICROSECONDS => 1000,
        NANOSECONDS => 1,
        _ => 1_000_000i64,
    };
    let n = e.data.saturating_mul(unit).max(1);
    let value = libc::timespec { tv_sec: n / 1_000_000_000, tv_nsec: n % 1_000_000_000 };
    let absolute = e.fflags & ABSOLUTE != 0;
    let zero = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    let repeat = if absolute || e.flags & ONESHOT != 0 { zero } else { value };
    let spec = libc::itimerspec { it_interval: repeat, it_value: value };
    libc::timerfd_settime(fd, if absolute { libc::TFD_TIMER_ABSTIME } else { 0 }, &spec, std::ptr::null_mut());
}

const NOTE_DELETE: u32 = 1;
const NOTE_WRITE: u32 = 2;
const NOTE_EXTEND: u32 = 4;
const NOTE_ATTRIB: u32 = 8;
const NOTE_LINK: u32 = 0x10;
const NOTE_RENAME: u32 = 0x20;

/// A descriptor that tells what happens to the open file `fd`.
unsafe fn watch_file(fd: c_int) -> c_int {
    let watcher = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
    if watcher < 0 {
        return watcher;
    }
    const ENTRIES: u32 = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO;
    let mask = libc::IN_MODIFY | libc::IN_ATTRIB | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | ENTRIES;
    // anyOS follows the link itself only for `readlink`.
    let link = std::ffi::CString::new(format!("/proc/self/fd/{fd}")).unwrap();
    let mut path = [0u8; libc::PATH_MAX as usize];
    let n = libc::readlink(link.as_ptr(), path.as_mut_ptr().cast(), path.len() - 1);
    if n > 0 && libc::inotify_add_watch(watcher, path.as_ptr().cast(), mask) >= 0 {
        return watcher;
    }
    let error = if n < 0 { libc::EBADF } else { last_error() };
    libc::close(watcher);
    *libc::__errno_location() = error;
    -1
}

/// What happened since the last call, as the notes of macOS.
unsafe fn file_notes(watcher: c_int, fd: c_int) -> u32 {
    let mut notes = 0;
    let mut buffer = [0u8; 4096];
    loop {
        let n = libc::read(watcher, buffer.as_mut_ptr().cast(), buffer.len());
        if n <= 0 {
            break;
        }
        let mut at = 0;
        while at + 16 <= n as usize {
            let word = |i: usize| u32::from_ne_bytes(buffer[at + i..at + i + 4].try_into().unwrap());
            let mut mask = word(4);
            // With a name it is about a file in the folder, whose content does not count.
            if word(12) != 0 {
                mask &= !(libc::IN_MODIFY | libc::IN_ATTRIB);
            }
            for (bits, note) in [
                (libc::IN_MODIFY, NOTE_WRITE | NOTE_EXTEND),
                (libc::IN_ATTRIB, NOTE_ATTRIB),
                (libc::IN_DELETE_SELF, NOTE_DELETE),
                (libc::IN_MOVE_SELF, NOTE_RENAME),
                (libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO, NOTE_WRITE),
                // Events were lost.
                (libc::IN_Q_OVERFLOW, NOTE_WRITE | NOTE_ATTRIB),
            ] {
                if mask & bits != 0 {
                    notes |= note;
                }
            }
            // A folder counts its subfolders as links.
            if mask & libc::IN_ISDIR != 0 && mask & (libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO) != 0 {
                notes |= NOTE_LINK;
            }
            at += 16 + word(12) as usize;
        }
    }
    // The name of an open file can go without the end of the file.
    let mut stat: libc::stat = std::mem::zeroed();
    if notes & NOTE_ATTRIB != 0 && libc::fstat(fd, &mut stat) == 0 && stat.st_nlink == 0 {
        notes |= NOTE_DELETE | NOTE_LINK;
    }
    notes
}

unsafe fn change(kq: c_int, queue: &mut Queue, Event64 { event: e, extra }: &Event64) -> Result<(), c_int> {
    let key = (e.ident, e.filter);
    if e.flags & DELETE != 0 {
        return if remove(kq, queue, key) { Ok(()) } else { Err(libc::ENOENT) };
    }
    if !matches!(e.filter, READ | WRITE | VNODE | PROC | TIMER | PORT | USER) {
        return Err(libc::EINVAL);
    }
    if e.flags & ADD != 0 {
        let known = queue.watches.get(&key).map(|w| w.helper);
        let helper = match (known, e.filter) {
            (Some(h), _) => h,
            (None, READ | WRITE) => -1,
            (None, filter) => {
                let fd = match filter {
                    USER | PORT => libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC),
                    TIMER => {
                        let clock = if e.fflags & 8 != 0 { libc::CLOCK_REALTIME } else { libc::CLOCK_MONOTONIC };
                        libc::timerfd_create(clock, libc::TFD_NONBLOCK | libc::TFD_CLOEXEC)
                    }
                    VNODE => watch_file(e.ident as c_int),
                    _ => super::ending::watch(e.ident as c_int),
                };
                if fd < 0 {
                    return Err(last_error());
                }
                let mut event = libc::epoll_event { events: libc::EPOLLIN as u32, u64: HELPER | fd as u64 };
                if libc::epoll_ctl(kq, libc::EPOLL_CTL_ADD, fd, &mut event) != 0 {
                    let error = last_error();
                    libc::close(fd);
                    return Err(error);
                }
                queue.helpers.insert(fd, key);
                if filter == PORT && !port::watch_port(e.ident as u32, fd) {
                    queue.helpers.remove(&fd);
                    libc::close(fd);
                    return Err(libc::ENOENT);
                }
                fd
            }
        };
        if e.filter == TIMER {
            arm_timer(helper, e);
        }
        queue.watches.insert(key, Watch { event: *e, extra: *extra, enabled: e.flags & DISABLE == 0, helper, file: false });
    }
    let Some(w) = queue.watches.get_mut(&key) else { return Err(libc::ENOENT) };
    if e.flags & ENABLE != 0 {
        w.enabled = true;
    }
    if e.flags & DISABLE != 0 {
        w.enabled = false;
    }
    if e.filter == USER && e.fflags & TRIGGER != 0 {
        w.event.fflags = e.fflags & 0x00ff_ffff;
        w.event.udata = if e.udata != 0 { e.udata } else { w.event.udata };
        libc::eventfd_write(w.helper, 1);
    }
    if w.helper < 0 {
        let result = update(kq, queue, e.ident);
        if result.is_err() {
            queue.watches.remove(&key);
        }
        return result;
    }
    let events = if w.enabled { libc::EPOLLIN as u32 } else { 0 };
    let mut event = libc::epoll_event { events, u64: HELPER | w.helper as u64 };
    libc::epoll_ctl(kq, libc::EPOLL_CTL_MOD, w.helper, &mut event);
    Ok(())
}

unsafe fn pending_bytes(fd: c_int) -> i64 {
    let mut n: c_int = 0;
    if libc::ioctl(fd, libc::FIONREAD, &mut n) == 0 { n as i64 } else { 0 }
}

/// Turns one epoll result into events of the program.
unsafe fn report(kq: c_int, queue: &mut Queue, raw: &libc::epoll_event, out: &mut Vec<Event64>, room: usize) {
    let bits = raw.events as c_int;
    let mut keys = Vec::new();
    if raw.u64 & HELPER != 0 {
        keys.extend(queue.helpers.get(&(raw.u64 as u32 as c_int)).copied());
    } else {
        let broken = bits & (libc::EPOLLERR | libc::EPOLLHUP) != 0;
        if broken || bits & (libc::EPOLLIN | libc::EPOLLRDHUP) != 0 {
            keys.push((raw.u64, READ));
        }
        if broken || bits & libc::EPOLLOUT != 0 {
            keys.push((raw.u64, WRITE));
        }
    }
    let edges = |w: &Watch| w.enabled && w.event.flags & CLEAR != 0;
    let once = keys.iter().all(|k| matches!(k.1, READ | WRITE)) && [READ, WRITE].iter().any(|f| queue.watches.get(&(raw.u64, *f)).is_some_and(edges));
    for key in keys {
        if once && (out.len() == room || queue.watches.get(&key).is_some_and(|w| w.enabled && !edges(w))) && !queue.late.contains(&key) {
            queue.late.push(key);
        }
        if out.len() < room {
            tell(kq, queue, key, bits, out);
        }
    }
}

/// Tells of what waited for its turn, if it is still so.
unsafe fn report_late(kq: c_int, queue: &mut Queue, out: &mut Vec<Event64>, room: usize) {
    for key in std::mem::take(&mut queue.late) {
        let Some(w) = queue.watches.get(&key).filter(|w| w.enabled) else { continue };
        let every_time = w.event.flags & CLEAR == 0;
        let mut p = libc::pollfd { fd: key.0 as c_int, events: if key.1 == READ { libc::POLLIN | libc::POLLRDHUP } else { libc::POLLOUT }, revents: 0 };
        // Otherwise epoll tells of the next change. The bits are those of epoll.
        if libc::poll(&mut p, 1, 0) != 1 || p.revents & libc::POLLNVAL != 0 {
            continue;
        }
        if every_time || out.len() == room {
            queue.late.push(key);
        }
        // epoll may just have told of it as well.
        if out.len() < room && !out.iter().any(|e| (e.event.ident, e.event.filter) == key) {
            tell(kq, queue, key, p.revents as c_int, out);
        }
    }
}

/// Adds the event of one watch, unless there is nothing to tell.
unsafe fn tell(kq: c_int, queue: &mut Queue, key: (u64, i16), bits: c_int, out: &mut Vec<Event64>) {
    let Some(w) = queue.watches.get_mut(&key).filter(|w| w.enabled) else { return };
    let mut e = Event { data: 0, ..w.event };
    let mut extra = w.extra;
    e.flags &= ADD | ONESHOT | CLEAR | DISPATCH;
    match key.1 {
        READ | WRITE => {
            e.fflags = 0;
            if bits & (libc::EPOLLHUP | libc::EPOLLRDHUP | libc::EPOLLERR) != 0 {
                e.flags |= EOF;
                let (mut error, mut len): (c_int, u32) = (0, 4);
                if bits & libc::EPOLLERR != 0
                    && libc::getsockopt(key.0 as c_int, libc::SOL_SOCKET, libc::SO_ERROR, (&raw mut error).cast(), &mut len) == 0
                {
                    e.fflags = errno::to_mac(error) as u32;
                }
            }
            e.data = if key.1 == READ { pending_bytes(key.0 as c_int) } else { 65536 };
        }
        PROC => {
            e.fflags = 0x8000_0000; // NOTE_EXIT
            e.flags |= EOF | ONESHOT;
        }
        PORT => {
            // Of a set, the port that has the message.
            let Some(name) = port::ready_port(key.0 as u32, w.helper) else { return };
            e.data = name as i64;
            if e.fflags & port::RECEIVE as u32 != 0 {
                let Some((result, size)) = port::receive_event(name, extra, e.fflags) else { return };
                e.fflags = result as u32;
                extra[1] = size as u64;
            }
        }
        VNODE => {
            e.fflags = file_notes(w.helper, key.0 as c_int) & w.event.fflags;
            if e.fflags == 0 {
                return;
            }
        }
        _ => {
            let mut count = 0u64;
            if key.1 == TIMER || w.event.flags & (CLEAR | ONESHOT) != 0 {
                if libc::read(w.helper, (&raw mut count).cast(), 8) != 8 {
                    return;
                }
            }
            if key.1 == TIMER {
                e.data = count as i64;
            }
        }
    }
    let (once, dispatch) = (e.flags & ONESHOT != 0, e.flags & DISPATCH != 0);
    out.push(Event64 { event: e, extra });
    if once {
        remove(kq, queue, key);
    } else if dispatch {
        w.enabled = false;
        if w.helper < 0 {
            let _ = update(kq, queue, key.0);
        }
    }
}

pub unsafe extern "C" fn kevent(
    kq: c_int, changes: *const Event, change_count: c_int,
    events: *mut Event, event_count: c_int, timeout: *const libc::timespec,
) -> c_int {
    let changes: Vec<_> = (0..change_count.max(0) as usize).map(|i| Event64 { event: *changes.add(i), extra: [0; 2] }).collect();
    match events_of(kq, &changes, event_count.max(0) as usize, timeout) {
        Ok(all) => {
            for (i, e) in all.iter().enumerate() {
                *events.add(i) = e.event;
            }
            all.len() as c_int
        }
        Err(e) => errno::fail(e),
    }
}
pub unsafe extern "C" fn kevent64(
    kq: c_int, changes: *const Event64, change_count: c_int,
    events: *mut Event64, event_count: c_int, flags: u32, timeout: *const libc::timespec,
) -> c_int {
    const IMMEDIATE: u32 = 1;
    let now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    let changes: Vec<_> = (0..change_count.max(0) as usize).map(|i| *changes.add(i)).collect();
    match events_of(kq, &changes, event_count.max(0) as usize, if flags & IMMEDIATE != 0 { &now } else { timeout }) {
        Ok(all) => {
            for (i, e) in all.iter().enumerate() {
                *events.add(i) = *e;
            }
            all.len() as c_int
        }
        Err(e) => errno::fail(e),
    }
}

/// Makes the changes. Without an error among them, waits for events.
unsafe fn events_of(kq: c_int, changes: &[Event64], room: usize, timeout: *const libc::timespec) -> Result<Vec<Event64>, c_int> {
    let mut out: Vec<Event64> = Vec::new();
    let mut files_ready = false;
    {
        let queue = queue_of(kq).ok_or(libc::EBADF)?;
        let queue = &mut *queue.lock().unwrap();
        for all in changes {
            let e = all.event;
            let result = change(kq, queue, all);
            if result.is_ok() && e.flags & RECEIPT == 0 {
                continue;
            }
            let error = result.err().unwrap_or(0);
            if out.len() == room {
                return Err(error);
            }
            out.push(Event64 { event: Event { flags: ERROR, data: errno::to_mac(error) as i64, ..e }, extra: all.extra });
        }
        if out.is_empty() {
            let ready: Vec<_> = queue.watches.iter().filter(|(_, w)| w.file && w.enabled).map(|(k, w)| (*k, w.event)).take(room).collect();
            for (key, e) in ready {
                files_ready = true;
                out.push(Event64 { event: Event { flags: e.flags & (ADD | ONESHOT | CLEAR), fflags: 0, data: 1, ..e }, extra: [0; 2] });
                if e.flags & ONESHOT != 0 {
                    queue.watches.remove(&key);
                } else if e.flags & (CLEAR | DISPATCH) != 0 {
                    if let Some(w) = queue.watches.get_mut(&key) {
                        w.enabled = false;
                    }
                }
            }
        }
    }
    let _ = files_ready;
    if !out.is_empty() || room == 0 {
        return Ok(out);
    }

    let deadline = (!timeout.is_null()).then(|| {
        let t = *timeout;
        super::time::mach_absolute_time().saturating_add(
            (t.tv_sec.max(0) as u64).saturating_mul(1_000_000_000).saturating_add(t.tv_nsec.max(0) as u64))
    });
    let mut raw = vec![libc::epoll_event { events: 0, u64: 0 }; room.min(256)];
    let mut looked = false;
    loop {
        let late = queue_of(kq).ok_or(libc::EBADF)?.lock().unwrap().late.len();
        let wait = match deadline {
            _ if late != 0 && !looked => 0,
            None => -1,
            Some(d) => d.saturating_sub(super::time::mach_absolute_time()).div_ceil(1_000_000).min(i32::MAX as u64) as c_int,
        };
        let n = libc::epoll_wait(kq, raw.as_mut_ptr(), raw.len() as c_int, wait);
        if n < 0 {
            return Err(last_error());
        }
        let queue = queue_of(kq).ok_or(libc::EBADF)?;
        let queue = &mut *queue.lock().unwrap();
        for e in &raw[..n as usize] {
            report(kq, queue, e, &mut out, room);
        }
        if late != 0 && !looked {
            looked = true;
            report_late(kq, queue, &mut out, room);
            if out.is_empty() {
                continue;
            }
        }
        queue.given += out.len() as u64;
        if !out.is_empty() || (n == 0 && deadline.is_some_and(|d| super::time::mach_absolute_time() >= d)) {
            return Ok(out);
        }
    }
}
