// SPDX-License-Identifier: MIT
//! Authenticated local print requests. The daemon receives the credential
//! attached by the kernel, never a UID supplied in the client's message.
use super::helpers::{copy_to_user_bytes, copy_user_bytes};
use crate::{sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

#[cfg(target_arch = "x86_64")]
#[path = "print_usb.rs"]
mod usb;
#[cfg(not(target_arch = "x86_64"))]
mod usb {
    pub fn list() -> alloc::vec::Vec<u8> {
        alloc::vec::Vec::new()
    }
    pub fn write(_: u32, _: &[u8]) -> Option<usize> {
        None
    }
}

const FAIL: u32 = u32::MAX;
const CHUNK: usize = 32768 + 5;
const REPLY: usize = 1024;
const SPOOL_IMAGE: u32 = 12;
const TTL_MS: u64 = 5000;

struct Request {
    id: u32,
    owner: u32,
    uid: u16,
    server: u32,
    started: u64,
    ready: bool,
    bytes: Vec<u8>,
}
impl Drop for Request {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}
static QUEUE: Spinlock<Vec<Request>> = Spinlock::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);

pub fn rpc(op: u32, key: u32, ptr: u64, len: usize) -> u32 {
    let uid = scheduler::current_thread_uid();
    let tid = scheduler::current_tid();
    if matches!(op, 3 | 6 | 8) && (uid != 0 || scheduler::current_system_image() != SPOOL_IMAGE) {
        return FAIL;
    }
    if op == 7 {
        let list = usb::list();
        return if list.is_empty() || copy_to_user_bytes(ptr, &list, len) {
            list.len() as u32
        } else {
            FAIL
        };
    }
    if op == 8 {
        let Some(mut bytes) = copy_user_bytes(ptr, len, 4096) else {
            return FAIL;
        };
        let result = usb::write(key, &bytes);
        bytes.fill(0);
        return result.map_or(FAIL, |n| n as u32);
    }
    let now = super::authorization::monotonic_ms();
    let input = match op {
        1 | 6 => {
            let Some(data) = copy_user_bytes(ptr, len, if op == 1 { CHUNK } else { REPLY }) else {
                return FAIL;
            };
            data
        }
        3..=5 => Vec::new(),
        _ => return FAIL,
    };
    let mut q = QUEUE.lock();
    q.retain(|r| now.saturating_sub(r.started) < TTL_MS);
    match op {
        1 => {
            if q.len() >= 32
                || q.iter().filter(|r| r.uid == uid).count() >= 8
                || q.iter().any(|r| r.owner == tid)
            {
                return FAIL;
            }
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            if id == 0 || id == FAIL || q.iter().any(|r| r.id == id) {
                return FAIL;
            }
            q.push(Request {
                id,
                owner: tid,
                uid,
                server: 0,
                started: now,
                ready: false,
                bytes: input,
            });
            id
        }
        3 => {
            let Some(r) = q
                .iter_mut()
                .filter(|r| r.server == 0)
                .min_by_key(|r| r.started)
            else {
                return 0;
            };
            if len < r.bytes.len() + 6 {
                return FAIL;
            }
            r.server = tid;
            let mut msg = Vec::with_capacity(r.bytes.len() + 6);
            msg.extend_from_slice(&r.id.to_le_bytes());
            msg.extend_from_slice(&r.uid.to_le_bytes());
            msg.extend_from_slice(&r.bytes);
            r.bytes.fill(0);
            r.bytes.clear();
            drop(q);
            let copied = copy_to_user_bytes(ptr, &msg, len);
            msg.fill(0);
            if copied {
                msg.len() as u32
            } else {
                FAIL
            }
        }
        4 | 5 => {
            let Some(i) = q
                .iter()
                .position(|r| r.id == key && r.uid == uid && r.owner == tid)
            else {
                return FAIL;
            };
            if op == 4 && !q[i].ready {
                return 0;
            }
            let r = q.remove(i);
            drop(q);
            if op == 5 {
                0
            } else if copy_to_user_bytes(ptr, &r.bytes, len) {
                r.bytes.len() as u32
            } else {
                FAIL
            }
        }
        6 => {
            let Some(r) = q
                .iter_mut()
                .find(|r| r.id == key && r.server == tid && !r.ready)
            else {
                return FAIL;
            };
            r.bytes = input;
            r.ready = true;
            1
        }
        _ => FAIL,
    }
}
