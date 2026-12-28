//! Sending and receiving messages.
use super::super::{get, put, sync, time::mach_absolute_time};
use super::wire::{arrived, new_memory, parts, Part, Sent, COMPLEX, OWN};
use super::{codes::*, new_port, space, Bell, Lock, Message, HEADER, MAKE_SEND_ONCE, MOVE_SEND_ONCE};
use std::ffi::{c_int, c_void};
use std::os::fd::AsRawFd;
use std::sync::Arc;

const SEND: c_int = 1;
pub const RECEIVE: c_int = 2;
const LARGE: c_int = 4;
const SEND_TIMEOUT: c_int = 0x10;
const RECEIVE_TIMEOUT: c_int = 0x100;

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

/// Memory that a message points to is copied, as the receiver frees it. Its
/// rights become those that arrive.
unsafe fn copy_memory(message: &mut [u8]) -> bool {
    let Some(parts) = parts(message) else { return false };
    let m = message.as_mut_ptr();
    for part in parts {
        let (at, size) = match part {
            Part::Right(_, kind) => {
                put(m, kind, arrived(get::<u8>(m, kind) as u32) as u8);
                continue;
            }
            Part::Memory(at, size) => (at, size),
            Part::Rights(at, count, kind) => {
                put(m, at + 10, arrived(kind) as u8);
                (at, count * 4)
            }
        };
        if size != 0 {
            let old = std::slice::from_raw_parts(get::<usize>(m, at) as *const u8, size);
            let Some(new) = new_memory(old) else { return false };
            put(m, at, new);
        }
        put(m, at + 8, OWN);
    }
    let bits: u32 = get(m, 0);
    put(m, 0, bits & !0x1f00 | arrived(bits >> 8 & 0x1f) << 8);
    true
}
/// Frees the memory that goes with a message, and not what it only points to.
unsafe fn free_memory(message: &[u8]) {
    let m = message.as_ptr();
    for part in parts(message).unwrap_or_default() {
        let (at, size) = match part {
            Part::Memory(at, size) => (at, size),
            Part::Rights(at, count, _) => (at, count * 4),
            Part::Right(..) => continue,
        };
        if size != 0 && get::<u8>(m, at + 8) != 0 {
            let place = get::<usize>(m, at);
            let _leaving = super::memory_leaves(place, size);
            crate::sys::pages::unmap(place as *mut c_void, size);
        }
    }
}
/// MXE_DEBUG=2 names each message: which way, port, number, size and process.
unsafe fn told(way: &str, m: *const u8, port: u32, process: c_int, result: c_int) {
    if crate::NAME_FILES.load(std::sync::atomic::Ordering::Relaxed) {
        let count: u32 = if get::<u32>(m, 0) & COMPLEX != 0 { get(m, HEADER) } else { 0 };
        eprintln!("mxe: port: {} {way} {port:x}, message {:x} of {} bytes with {count} parts, process {process}, result {result:x}", libc::getpid(), get::<u32>(m, 20), get::<u32>(m, 4));
    }
}
unsafe fn send(message: *const u8, size: usize, until: Option<u64>) -> c_int {
    let result = send_now(message, size, until);
    if size >= HEADER {
        told("to", message, get(message, 8), libc::getpid(), result);
    }
    result
}
unsafe fn send_now(message: *const u8, size: usize, until: Option<u64>) -> c_int {
    if size < HEADER {
        return SEND_INVALID_DATA;
    }
    let message = std::slice::from_raw_parts(message, size);
    let to: u32 = get(message.as_ptr(), 8);
    let with = get::<u32>(message.as_ptr(), 0) & 0x1f;
    if parts(message).is_none() {
        return SEND_INVALID_DATA;
    }
    let far = match space().ports.get(&to) {
        Some(p) if !p.is_set && p.thing.is_none() => !p.receive,
        _ => return SEND_INVALID_DEST,
    };
    if far {
        return send_far(message, to, with, until);
    }
    let mut copy = message.to_vec();
    if !copy_memory(&mut copy) {
        return SEND_INVALID_DATA;
    }
    let result = loop {
        let mut s = space();
        match s.ports.get(&to) {
            Some(p) if p.receive => {
                // A right to send once always goes, so an answer cannot block.
                if p.messages.len() < p.limit || matches!(with, MOVE_SEND_ONCE | MAKE_SEND_ONCE) {
                    super::Space::rights(message, |name, kind| s.acquire(name, kind));
                    let from = libc::getpid();
                    if let Some(p) = s.ports.get_mut(&to) {
                        p.messages.push_back(Message { bytes: std::mem::take(&mut copy), from });
                    }
                    s.wake(to);
                    s.went(to, true);
                    s.spend(to, with);
                    drop(s);
                    free_memory(message);
                    return SUCCESS;
                }
            }
            _ => break SEND_INVALID_DEST,
        }
        if !sleep(s, to, until, None) {
            space().went(to, false);
            break SEND_TIMED_OUT;
        }
    };
    free_memory(&copy);
    result
}
/// To a port of another process. The rights go only when the message has gone.
unsafe fn send_far(message: &[u8], to: u32, with: u32, until: Option<u64>) -> c_int {
    let (packet, fd) = {
        let mut s = space();
        let Some(fd) = s.ports.get(&to).and_then(|p| p.outward.as_ref()).map(|o| o.fd.clone()) else { return SEND_INVALID_DEST };
        let id = s.ports[&to].id;
        let Some(packet) = s.encode(message, id) else {
            s.keep(message);
            return SEND_INVALID_RIGHT;
        };
        (packet, fd)
    };
    loop {
        let mut circle = false;
        match packet.send(&fd) {
            Sent::Done => break,
            Sent::Gone => {
                space().keep(message);
                return SEND_INVALID_DEST;
            }
            Sent::Full => {}
            Sent::Circle => circle = true,
        }
        let wait = match until {
            None => -1,
            Some(u) => {
                let now = mach_absolute_time();
                if now >= u {
                    let mut s = space();
                    s.keep(message);
                    s.went(to, false);
                    return SEND_TIMED_OUT;
                }
                (u - now).div_ceil(1_000_000).min(i32::MAX as u64) as c_int
            }
        };
        if circle {
            // No event tells when it is open again.
            std::thread::sleep(std::time::Duration::from_millis(1));
            continue;
        }
        let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
        libc::poll(&mut p, 1, wait);
    }
    let mut s = space();
    s.went(to, true);
    s.release(message);
    s.spend(to, with);
    drop(s);
    free_memory(message);
    SUCCESS
}
/// What follows a message: its form, its size, a number, the user and the group
/// of the sender, and the words of its audit token.
fn trailer(option: c_int, from: c_int) -> Vec<u32> {
    let size = match option >> 24 & 0xf {
        0 => 8,
        1 => 12,
        2 => 20,
        3 => 52,
        _ => 68, // a context and labels, which are empty
    };
    // Processes that MXE reaches are those of the same user.
    let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
    let all = [0, size, 0, uid, gid, uid, uid, gid, uid, gid, from as u32, 0, 1, 0, 0, 0, 0];
    all[..size as usize / 4].to_vec()
}
/// For an event queue that takes the message along: what came of it, and its
/// size with the trailer. None if another thread was faster.
pub unsafe fn receive_event(name: u32, [place, room]: [u64; 2], option: u32) -> Option<(c_int, u32)> {
    let out = place as *mut u8;
    let room = if out.is_null() { 0 } else { room as usize };
    let mut head = [0u8; HEADER];
    let to = if room >= HEADER { out } else { head.as_mut_ptr() };
    match receive(to, room.max(HEADER), name, option as c_int, Some(0)) {
        RECEIVE_TIMED_OUT => None,
        SUCCESS => {
            let size: u32 = get(to, 4);
            Some((SUCCESS, size + get::<u32>(to, size as usize + 4)))
        }
        other => Some((other, get(to, 4))),
    }
}
unsafe fn receive(out: *mut u8, room: usize, name: u32, option: c_int, until: Option<u64>) -> c_int {
    let (mut known, mut looked) = (false, false);
    loop {
        let mut s = space();
        if !s.ports.get(&name).is_some_and(|p| p.is_set || p.receive) {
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
                    Message { bytes: m, from: 0 }
                });
                let size = message.bytes.len().next_multiple_of(4);
                let trailer = trailer(option, message.from);
                if size + trailer.len() * 4 > room {
                    if room >= HEADER {
                        put(out, 4, size as u32);
                        put(out, 12, from);
                    }
                    if option & LARGE != 0 {
                        p.messages.push_front(message);
                    }
                    return RECEIVE_TOO_LARGE;
                }
                std::ptr::write_bytes(out, 0, size);
                std::ptr::copy_nonoverlapping(message.bytes.as_ptr(), out, message.bytes.len());
                // The receiver sees the ports from its side.
                let bits: u32 = get(out, 0);
                let reply: u32 = get(out, 12);
                put(out, 0, bits & COMPLEX | arrived(bits & 0x1f) << 8 | arrived(bits >> 8 & 0x1f));
                put(out, 4, size as u32);
                put(out, 8, reply);
                put(out, 12, from);
                std::ptr::copy_nonoverlapping(trailer.as_ptr().cast::<u8>(), out.add(size), trailer.len() * 4);
                told("from", out, from, message.from, SUCCESS);
                s.wake(from); // there is room again
                s.may_have_room(from);
                return SUCCESS;
            }
        };
        if !sleep(s, name, until, timer) {
            if looked {
                return RECEIVE_TIMED_OUT;
            }
            // The thread for ports may be behind what has already arrived.
            looked = true;
            space().look_again(name);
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
        return receive(out, room as usize, name, option, limit(option & RECEIVE_TIMEOUT != 0, timeout));
    }
    SUCCESS
}
pub unsafe extern "C" fn mach_msg_send(m: *mut u8) -> c_int {
    mach_msg(m, SEND, get(m, 4), 0, 0, 0, 0)
}
pub unsafe extern "C" fn mach_msg_receive(m: *mut u8) -> c_int {
    mach_msg(m, RECEIVE, 0, get(m, 4), get(m, 12), 0, 0)
}
/// Gives back the rights and the memory of a message.
pub unsafe extern "C" fn mach_msg_destroy(m: *mut u8) {
    let message = std::slice::from_raw_parts(m, (get::<u32>(m, 4) as usize).max(HEADER));
    let mut s = space();
    super::Space::rights(message, |name, kind| s.spend(name, kind));
    s.spend(get(m, 8), get::<u32>(m, 0) & 0x1f);
    drop(s);
    free_memory(message);
}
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
