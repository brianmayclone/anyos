//! Sending and receiving messages.
use super::super::{get, put, sync, time::mach_absolute_time};
use super::{codes::*, new_port, space, Bell, Lock};
use std::ffi::{c_int, c_void};
use std::sync::Arc;

const SEND: c_int = 1;
const RECEIVE: c_int = 2;
const LARGE: c_int = 4;
const SEND_TIMEOUT: c_int = 0x10;
const RECEIVE_TIMEOUT: c_int = 0x100;
const HEADER: usize = 24;
const TRAILER: usize = 8;
const COMPLEX: u32 = 0x8000_0000;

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
