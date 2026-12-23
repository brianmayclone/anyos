//! Mach ports within one process: run loops, `NSPort` and semaphores need
//! them. A port can only be reached from the process that made it.
use super::{get, put, sync, time::mach_absolute_time};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard};

const SUCCESS: c_int = 0;
const INVALID_ARGUMENT: c_int = 4;
const INVALID_NAME: c_int = 15;
const INVALID_RIGHT: c_int = 17;
const TERMINATED: c_int = 37;
const TIMED_OUT: c_int = 49;

const SEND: c_int = 1;
const RECEIVE: c_int = 2;
const LARGE: c_int = 4;
const SEND_TIMEOUT: c_int = 0x10;
const RECEIVE_TIMEOUT: c_int = 0x100;
const SEND_INVALID_DATA: c_int = 0x1000_0002;
const SEND_INVALID_DEST: c_int = 0x1000_0003;
const SEND_TIMED_OUT: c_int = 0x1000_0004;
const RECEIVE_INVALID_NAME: c_int = 0x1000_4002;
const RECEIVE_TIMED_OUT: c_int = 0x1000_4003;
const RECEIVE_TOO_LARGE: c_int = 0x1000_4004;
const RECEIVE_PORT_DIED: c_int = 0x1000_4009;

const HEADER: usize = 24;
const TRAILER: usize = 8;
const COMPLEX: u32 = 0x8000_0000;

/// Counts up whenever something changes for the threads that sleep on it.
type Bell = Arc<AtomicU32>;
fn ring(bells: &[Bell]) {
    for b in bells {
        b.fetch_add(1, Release);
        unsafe { sync::futex_wake(b, c_int::MAX) };
    }
}

#[derive(Default)]
struct Port {
    /// A port set has members, a port has messages.
    is_set: bool,
    members: Vec<u32>,
    sets: Vec<u32>,
    messages: VecDeque<Vec<u8>>,
    limit: usize,
    context: u64,
    /// Time of a `mk_timer` port.
    timer: Option<u64>,
    sleepers: Vec<Bell>,
}
#[derive(Default)]
struct Space {
    ports: HashMap<u32, Port>,
    last: u32,
    services: HashMap<Vec<u8>, u32>,
    semaphores: HashMap<u32, Arc<Semaphore>>,
}
static SPACE: Mutex<Option<Space>> = Mutex::new(None);

struct Lock(MutexGuard<'static, Option<Space>>);
impl std::ops::Deref for Lock {
    type Target = Space;
    fn deref(&self) -> &Space {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Lock {
    fn deref_mut(&mut self) -> &mut Space {
        self.0.as_mut().unwrap()
    }
}
fn space() -> Lock {
    let mut g = SPACE.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Space::default);
    Lock(g)
}
impl Space {
    /// Names are far above thread ids, which stand for threads elsewhere.
    fn name(&mut self) -> u32 {
        self.last += 1;
        0x4000_0003 + (self.last << 8)
    }
    fn add(&mut self, port: Port) -> u32 {
        let name = self.name();
        self.ports.insert(name, port);
        name
    }
    /// Wakes those who wait for this port or for a set that it is in.
    fn wake(&self, name: u32) {
        let Some(p) = self.ports.get(&name) else { return };
        ring(&p.sleepers);
        for s in p.sets.iter().filter_map(|s| self.ports.get(s)) {
            ring(&s.sleepers);
        }
    }
    fn remove(&mut self, name: u32) -> bool {
        self.wake(name);
        let Some(p) = self.ports.remove(&name) else { return false };
        for s in p.sets {
            if let Some(s) = self.ports.get_mut(&s) {
                s.members.retain(|m| *m != name);
            }
        }
        for m in p.members {
            if let Some(m) = self.ports.get_mut(&m) {
                m.sets.retain(|s| *s != name);
            }
        }
        true
    }
    /// The port to receive from now, or the time of the next timer.
    fn ready(&self, name: u32) -> Result<u32, Option<u64>> {
        let own = [name];
        let p = &self.ports[&name];
        let names = if p.is_set { &p.members[..] } else { &own[..] };
        let mut next = None;
        for n in names {
            let Some(p) = self.ports.get(n) else { continue };
            if !p.messages.is_empty() {
                return Ok(*n);
            }
            if let Some(t) = p.timer {
                if t <= mach_absolute_time() {
                    return Ok(*n);
                }
                next = Some(next.map_or(t, |n: u64| n.min(t)));
            }
        }
        Err(next)
    }
}
fn new_port(limit: usize) -> Port {
    Port { limit, ..Default::default() }
}

const RIGHT_RECEIVE: u32 = 1;
const RIGHT_SET: u32 = 3;
const RIGHT_DEAD: u32 = 4;
pub unsafe extern "C" fn mach_port_allocate(_task: u32, right: u32, out: *mut u32) -> c_int {
    let port = match right {
        RIGHT_RECEIVE => new_port(5),
        RIGHT_SET => Port { is_set: true, ..Default::default() },
        RIGHT_DEAD => {
            *out = space().name();
            return SUCCESS;
        }
        _ => return INVALID_ARGUMENT,
    };
    *out = space().add(port);
    SUCCESS
}
/// `mach_port_options_t`: flags, message limit, two reserved words.
pub unsafe extern "C" fn mach_port_construct(_task: u32, options: *const u32, context: u64, out: *mut u32) -> c_int {
    const HAS_LIMIT: u32 = 2;
    let limit = if *options & HAS_LIMIT != 0 { (*options.add(1)).max(1) as usize } else { 5 };
    *out = space().add(Port { context, ..new_port(limit) });
    SUCCESS
}
pub extern "C" fn mach_port_destruct(_task: u32, name: u32, _send: c_int, context: u64) -> c_int {
    let mut s = space();
    match s.ports.get(&name) {
        None => return INVALID_NAME,
        Some(p) if p.context != context => return INVALID_ARGUMENT,
        _ => {}
    }
    s.remove(name);
    SUCCESS
}
pub extern "C" fn mach_port_destroy(_task: u32, name: u32) -> c_int {
    if space().remove(name) { SUCCESS } else { INVALID_NAME }
}
/// Send rights are not counted: the port lives as long as its receive right.
pub extern "C" fn mach_port_mod_refs(_task: u32, name: u32, right: u32, delta: c_int) -> c_int {
    let mut s = space();
    match right {
        RIGHT_RECEIVE | RIGHT_SET if delta < 0 => match s.ports.get(&name) {
            None => INVALID_NAME,
            Some(p) if p.is_set != (right == RIGHT_SET) => INVALID_RIGHT,
            _ => {
                s.remove(name);
                SUCCESS
            }
        },
        _ => SUCCESS,
    }
}
pub extern "C" fn mach_port_insert_right(_task: u32, name: u32, _port: u32, _kind: u32) -> c_int {
    if space().ports.contains_key(&name) { SUCCESS } else { INVALID_NAME }
}
pub unsafe extern "C" fn mach_port_extract_right(_task: u32, name: u32, _kind: u32, out: *mut u32, kind: *mut u32) -> c_int {
    if !space().ports.contains_key(&name) {
        return INVALID_NAME;
    }
    *out = name;
    *kind = 17;
    SUCCESS
}
pub extern "C" fn mach_port_insert_member(_task: u32, name: u32, set: u32) -> c_int {
    let mut s = space();
    if !s.ports.get(&set).is_some_and(|p| p.is_set) || !s.ports.get(&name).is_some_and(|p| !p.is_set) {
        return INVALID_RIGHT;
    }
    let port = s.ports.get_mut(&name).unwrap();
    if !port.sets.contains(&set) {
        port.sets.push(set);
        s.ports.get_mut(&set).unwrap().members.push(name);
    }
    s.wake(name);
    SUCCESS
}
pub extern "C" fn mach_port_extract_member(_task: u32, name: u32, set: u32) -> c_int {
    const NOT_IN_SET: c_int = 12;
    let mut s = space();
    let Some(port) = s.ports.get_mut(&name) else { return INVALID_NAME };
    if !port.sets.contains(&set) {
        return NOT_IN_SET;
    }
    port.sets.retain(|n| *n != set);
    if let Some(p) = s.ports.get_mut(&set) {
        p.members.retain(|n| *n != name);
    }
    SUCCESS
}
pub extern "C" fn mach_port_move_member(task: u32, name: u32, set: u32) -> c_int {
    let old = space().ports.get(&name).map(|p| p.sets.clone());
    let Some(old) = old else { return INVALID_NAME };
    for o in old {
        mach_port_extract_member(task, name, o);
    }
    if set == 0 { SUCCESS } else { mach_port_insert_member(task, name, set) }
}
pub unsafe extern "C" fn mach_port_type(_task: u32, name: u32, out: *mut u32) -> c_int {
    match space().ports.get(&name) {
        None => return INVALID_NAME,
        Some(p) => *out = if p.is_set { 1 << 19 } else { 1 << 17 | 1 << 16 },
    }
    SUCCESS
}
pub unsafe extern "C" fn mach_port_get_refs(_task: u32, name: u32, _right: u32, out: *mut u32) -> c_int {
    *out = space().ports.contains_key(&name) as u32;
    if *out == 1 { SUCCESS } else { INVALID_NAME }
}
pub unsafe extern "C" fn mach_port_set_attributes(_task: u32, name: u32, flavor: c_int, info: *const u32, count: u32) -> c_int {
    const LIMITS: c_int = 1;
    let mut s = space();
    let Some(p) = s.ports.get_mut(&name) else { return INVALID_NAME };
    if flavor == LIMITS && count >= 1 {
        p.limit = (*info).max(1) as usize;
        s.wake(name);
    }
    SUCCESS
}
/// Nobody outside holds rights, so these events never happen.
pub unsafe extern "C" fn mach_port_request_notification(_task: u32, _name: u32, _event: c_int, _sync: u32, _to: u32, _kind: u32, previous: *mut u32) -> c_int {
    *previous = 0;
    SUCCESS
}
pub unsafe extern "C" fn mach_port_set_context(_task: u32, name: u32, context: u64) -> c_int {
    space().ports.get_mut(&name).map_or(INVALID_NAME, |p| {
        p.context = context;
        SUCCESS
    })
}
pub unsafe extern "C" fn mach_port_get_context(_task: u32, name: u32, out: *mut u64) -> c_int {
    space().ports.get(&name).map_or(INVALID_NAME, |p| {
        *out = p.context;
        SUCCESS
    })
}

/// Sleeps until something changes. Returns false when the time is over.
fn sleep(mut s: Lock, name: u32, until: Option<u64>, timer: Option<u64>) -> bool {
    let bell = Bell::default();
    let Some(p) = s.ports.get_mut(&name) else { return true };
    p.sleepers.push(bell.clone());
    drop(s);
    let end = match (until, timer) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    let now = mach_absolute_time();
    if end.is_none_or(|e| e > now) {
        unsafe { sync::futex_wait(&bell, 0, end.map(|e| sync::after((e - now) as i64))) };
    }
    if let Some(p) = space().ports.get_mut(&name) {
        p.sleepers.retain(|b| !Arc::ptr_eq(b, &bell));
    }
    until.is_none_or(|u| mach_absolute_time() < u)
}
fn limit(has: bool, milliseconds: u32) -> Option<u64> {
    has.then(|| mach_absolute_time() + milliseconds as u64 * 1_000_000)
}

/// Memory that a message points to is copied, as the receiver frees it.
unsafe fn copy_memory(message: &mut [u8]) -> bool {
    let end = message.len();
    let m = message.as_mut_ptr();
    let count: u32 = get(m, HEADER);
    let mut at = HEADER + 4;
    for _ in 0..count {
        if at + 12 > end {
            return false;
        }
        match get::<u8>(m, at + 11) {
            0 => at += 12, // a port, its name is valid here too
            kind @ 1..=3 => {
                if at + 16 > end {
                    return false;
                }
                let address: usize = get(m, at);
                let size = get::<u32>(m, at + 12) as usize * if kind == 2 { 4 } else { 1 };
                let free = get::<u8>(m, at + 8) != 0;
                if size != 0 {
                    let new = libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0);
                    if new == libc::MAP_FAILED {
                        return false;
                    }
                    std::ptr::copy_nonoverlapping(address as *const u8, new as *mut u8, size);
                    put(m, at, new as usize);
                    if free {
                        libc::munmap(address as *mut c_void, size);
                    }
                }
                at += 16;
            }
            _ => return false,
        }
    }
    true
}
unsafe fn send(message: *const u8, size: usize, until: Option<u64>) -> c_int {
    if size < HEADER {
        return SEND_INVALID_DATA;
    }
    let to: u32 = get(message, 8);
    let mut copy = std::slice::from_raw_parts(message, size).to_vec();
    if get::<u32>(message, 0) & COMPLEX != 0 && (size < HEADER + 4 || !copy_memory(&mut copy)) {
        return SEND_INVALID_DATA;
    }
    loop {
        let mut s = space();
        match s.ports.get_mut(&to) {
            Some(p) if !p.is_set => {
                if p.messages.len() < p.limit {
                    p.messages.push_back(copy);
                    s.wake(to);
                    return SUCCESS;
                }
            }
            _ => return SEND_INVALID_DEST,
        }
        if !sleep(s, to, until, None) {
            return SEND_TIMED_OUT;
        }
    }
}
unsafe fn receive(out: *mut u8, room: usize, name: u32, large: bool, until: Option<u64>) -> c_int {
    let mut known = false;
    loop {
        let mut s = space();
        if !s.ports.contains_key(&name) {
            return if known { RECEIVE_PORT_DIED } else { RECEIVE_INVALID_NAME };
        }
        known = true;
        let timer = match s.ready(name) {
            Err(timer) => timer,
            Ok(from) => {
                let p = s.ports.get_mut(&from).unwrap();
                let message = p.messages.pop_front().unwrap_or_else(|| {
                    p.timer = None;
                    let mut m = vec![0; HEADER + 24];
                    m[4..8].copy_from_slice(&(HEADER as u32 + 24).to_le_bytes());
                    m
                });
                let size = message.len().next_multiple_of(4);
                if size + TRAILER > room {
                    if room >= HEADER {
                        put(out, 4, size as u32);
                        put(out, 12, from);
                    }
                    if large {
                        p.messages.push_front(message);
                    }
                    return RECEIVE_TOO_LARGE;
                }
                std::ptr::write_bytes(out, 0, size + TRAILER);
                std::ptr::copy_nonoverlapping(message.as_ptr(), out, message.len());
                // The receiver sees the ports from its side.
                let bits: u32 = get(out, 0);
                let reply: u32 = get(out, 12);
                put(out, 0, bits & COMPLEX | (bits & 0x1f) << 8 | bits >> 8 & 0x1f);
                put(out, 4, size as u32);
                put(out, 8, reply);
                put(out, 12, from);
                put(out, size + 4, TRAILER as u32);
                s.wake(from); // there is room again
                return SUCCESS;
            }
        };
        if !sleep(s, name, until, timer) {
            return RECEIVE_TIMED_OUT;
        }
    }
}
pub unsafe extern "C" fn mach_msg(m: *mut u8, option: c_int, send_size: u32, room: u32, name: u32, timeout: u32, _notify: u32) -> c_int {
    mach_msg_overwrite(m, option, send_size, room, name, timeout, 0, m, 0)
}
pub unsafe extern "C" fn mach_msg_overwrite(
    m: *mut u8, option: c_int, send_size: u32, room: u32, name: u32, timeout: u32, _notify: u32, out: *mut u8, _limit: u32,
) -> c_int {
    if option & SEND != 0 {
        let r = send(m, send_size as usize, limit(option & SEND_TIMEOUT != 0, timeout));
        if r != SUCCESS {
            return r;
        }
    }
    if option & RECEIVE != 0 {
        let out = if out.is_null() { m } else { out };
        return receive(out, room as usize, name, option & LARGE != 0, limit(option & RECEIVE_TIMEOUT != 0, timeout));
    }
    SUCCESS
}
pub unsafe extern "C" fn mach_msg_send(m: *mut u8) -> c_int {
    mach_msg(m, SEND, get(m, 4), 0, 0, 0, 0)
}
pub unsafe extern "C" fn mach_msg_receive(m: *mut u8) -> c_int {
    mach_msg(m, RECEIVE, 0, get(m, 4), get(m, 12), 0, 0)
}
pub extern "C" fn mach_msg_destroy(_m: *mut u8) {}
thread_local!(static REPLY: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
pub extern "C" fn mig_get_reply_port() -> u32 {
    REPLY.with(|r| {
        if r.get() == 0 {
            r.set(space().add(new_port(5)));
        }
        r.get()
    })
}
pub extern "C" fn mach_reply_port() -> u32 {
    space().add(new_port(5))
}

pub extern "C" fn mk_timer_create() -> u32 {
    space().add(new_port(1))
}
fn set_timer(name: u32, time: Option<u64>) -> Result<Option<u64>, c_int> {
    let mut s = space();
    let old = std::mem::replace(&mut s.ports.get_mut(&name).ok_or(INVALID_NAME)?.timer, time);
    s.wake(name);
    Ok(old)
}
pub extern "C" fn mk_timer_arm(name: u32, time: u64) -> c_int {
    set_timer(name, Some(time)).err().unwrap_or(SUCCESS)
}
pub unsafe extern "C" fn mk_timer_cancel(name: u32, out: *mut u64) -> c_int {
    match set_timer(name, None) {
        Ok(old) => {
            if !out.is_null() {
                *out = old.unwrap_or(0);
            }
            SUCCESS
        }
        Err(e) => e,
    }
}
pub extern "C" fn mk_timer_destroy(name: u32) -> c_int {
    mach_port_destroy(0, name)
}

const UNKNOWN_SERVICE: c_int = 1102;
pub static mut BOOTSTRAP: u32 = 0x303;
pub unsafe extern "C" fn bootstrap_check_in(_port: u32, name: *const c_char, out: *mut u32) -> c_int {
    let mut s = space();
    let port = s.add(new_port(5));
    s.services.insert(CStr::from_ptr(name).to_bytes().to_vec(), port);
    *out = port;
    SUCCESS
}
pub unsafe extern "C" fn bootstrap_register(_port: u32, name: *const c_char, service: u32) -> c_int {
    space().services.insert(CStr::from_ptr(name).to_bytes().to_vec(), service);
    SUCCESS
}
/// Services of other processes cannot be reached.
pub unsafe extern "C" fn bootstrap_look_up(_port: u32, name: *const c_char, out: *mut u32) -> c_int {
    let s = space();
    match s.services.get(CStr::from_ptr(name).to_bytes()).filter(|p| s.ports.contains_key(p)) {
        Some(p) => {
            *out = *p;
            SUCCESS
        }
        None => UNKNOWN_SERVICE,
    }
}
pub extern "C" fn bootstrap_strerror(code: c_int) -> *const c_char {
    match code {
        0 => c"success",
        UNKNOWN_SERVICE => c"unknown service name",
        _ => c"unknown error",
    }
    .as_ptr()
}
pub extern "C" fn mach_error_string(code: c_int) -> *const c_char {
    match code {
        0 => c"(os/kern) successful",
        3 => c"(os/kern) no space available",
        INVALID_ARGUMENT => c"(os/kern) invalid argument",
        5 => c"(os/kern) failure",
        INVALID_NAME => c"(os/kern) invalid name",
        INVALID_RIGHT => c"(os/kern) invalid right",
        46 => c"(os/kern) not supported",
        TIMED_OUT => c"(os/kern) operation timed out",
        SEND_INVALID_DEST => c"(ipc/send) invalid destination port",
        SEND_TIMED_OUT => c"(ipc/send) timed out",
        RECEIVE_TIMED_OUT => c"(ipc/rcv) timed out",
        RECEIVE_INVALID_NAME => c"(ipc/rcv) invalid name",
        RECEIVE_PORT_DIED => c"(ipc/rcv) port died",
        _ => c"unknown error code",
    }
    .as_ptr()
}

struct Semaphore {
    value: Mutex<(i64, bool)>,
    bell: AtomicU32,
}
pub unsafe extern "C" fn semaphore_create(_task: u32, out: *mut u32, _policy: c_int, value: c_int) -> c_int {
    if value < 0 {
        return INVALID_ARGUMENT;
    }
    let mut s = space();
    *out = s.name();
    s.semaphores.insert(*out, Arc::new(Semaphore { value: Mutex::new((value as i64, true)), bell: AtomicU32::new(0) }));
    SUCCESS
}
fn change(name: u32, f: impl FnOnce(&mut (i64, bool)), wake: c_int) -> c_int {
    let Some(m) = space().semaphores.get(&name).cloned() else { return INVALID_NAME };
    f(&mut m.value.lock().unwrap());
    m.bell.fetch_add(1, Release);
    unsafe { sync::futex_wake(&m.bell, wake) };
    SUCCESS
}
pub extern "C" fn semaphore_destroy(_task: u32, name: u32) -> c_int {
    let r = change(name, |v| v.1 = false, c_int::MAX);
    space().semaphores.remove(&name);
    r
}
pub extern "C" fn semaphore_signal(name: u32) -> c_int {
    change(name, |v| v.0 += 1, 1)
}
fn wait(name: u32, until: Option<u64>) -> c_int {
    let Some(m) = space().semaphores.get(&name).cloned() else { return INVALID_NAME };
    loop {
        let seen = m.bell.load(Acquire);
        {
            let mut v = m.value.lock().unwrap();
            if !v.1 {
                return TERMINATED;
            }
            if v.0 > 0 {
                v.0 -= 1;
                return SUCCESS;
            }
        }
        let now = mach_absolute_time();
        if until.is_some_and(|u| u <= now) {
            return TIMED_OUT;
        }
        unsafe { sync::futex_wait(&m.bell, seen, until.map(|u| sync::after((u - now) as i64))) };
    }
}
pub extern "C" fn semaphore_wait(name: u32) -> c_int {
    wait(name, None)
}
/// `mach_timespec_t` fits into one register: seconds, then nanoseconds.
pub extern "C" fn semaphore_timedwait(name: u32, time: u64) -> c_int {
    wait(name, Some(mach_absolute_time() + (time & 0xffff_ffff) * 1_000_000_000 + (time >> 32)))
}
