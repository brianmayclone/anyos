//! Bounded request/reply transport. Caller identity is never read from a
//! message. A worker can consume only requests destined for its own image.
use super::helpers::{copy_to_user_bytes, copy_user_bytes};
use crate::{sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;
const FAIL: u32 = u32::MAX;
const MAX: usize = 65540;
struct Request {
    key: u32,
    uid: u16,
    owner: u32,
    source: u32,
    server: u32,
    worker: u32,
    ready: bool,
    start: u64,
    bytes: Vec<u8>,
}
impl Drop for Request {
    fn drop(&mut self) {
        self.bytes.fill(0)
    }
}
static REQUESTS: Spinlock<Vec<Request>> = Spinlock::new(Vec::new());
static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

fn route(image: u32, op: u32, body: &[u8]) -> Option<u32> {
    match (image, op) {
        (7..=9, 1) if matches!(body.len(), 1 | 33) && body[0] == 1 << (image - 7) => Some(10),
        (10, 2) if !body.is_empty() => Some(11),
        _ => None,
    }
}
pub fn rpc(op: u32, key: u32, ptr: u64, len: usize) -> u32 {
    let image = scheduler::current_system_image();
    if !(7..=11).contains(&image) || len > MAX {
        return FAIL;
    }
    let tid = scheduler::current_tid();
    let uid = scheduler::current_thread_uid();
    let now = super::authorization::monotonic_ms();
    let mut input = if matches!(op, 1 | 2 | 6) {
        let Some(data) = copy_user_bytes(ptr, len, MAX) else {
            return FAIL;
        };
        data
    } else {
        Vec::new()
    };
    let mut q = REQUESTS.lock();
    q.retain(|r| now.saturating_sub(r.start) < 65000);
    match op {
        1 | 2 => {
            let Some(server) = route(image, op, &input) else {
                return FAIL;
            };
            if q.len() >= 32 || q.iter().any(|r| r.owner == tid) {
                return FAIL;
            }
            let id = NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            if id == 0 || id == FAIL || q.iter().any(|r| r.key == id) {
                return FAIL;
            }
            q.push(Request {
                key: id,
                uid,
                owner: tid,
                source: image,
                server,
                worker: 0,
                ready: false,
                start: now,
                bytes: input,
            });
            id
        }
        3 => {
            if image != 10 && !(image == 11 && uid == 0) {
                return FAIL;
            }
            let Some(r) = q
                .iter_mut()
                .find(|r| r.server == image && (image == 11 || r.uid == uid) && r.worker == 0)
            else {
                return 0;
            };
            if len < r.bytes.len() + 6 {
                return FAIL;
            }
            r.worker = tid;
            let mut data = Vec::with_capacity(r.bytes.len() + 6);
            data.extend_from_slice(&r.key.to_le_bytes());
            data.extend_from_slice(&r.uid.to_le_bytes());
            data.extend_from_slice(&r.bytes);
            drop(q);
            let ok = copy_to_user_bytes(ptr, &data, len);
            data.fill(0);
            if ok {
                data.len() as u32
            } else {
                FAIL
            }
        }
        4 | 5 => {
            let Some(i) = q
                .iter()
                .position(|r| r.key == key && r.owner == tid && r.uid == uid && r.source == image)
            else {
                return FAIL;
            };
            if op == 4 && !q[i].ready {
                return 0;
            }
            let r = q.swap_remove(i);
            drop(q);
            if op == 5 {
                return 0;
            }
            if copy_to_user_bytes(ptr, &r.bytes, len) {
                r.bytes.len() as u32
            } else {
                FAIL
            }
        }
        6 => {
            let Some(r) = q.iter_mut().find(|r| {
                r.key == key
                    && r.server == image
                    && r.worker == tid
                    && !r.ready
                    && (if image == 11 { uid == 0 } else { uid == r.uid })
            }) else {
                return FAIL;
            };
            r.bytes.fill(0);
            core::mem::swap(&mut r.bytes, &mut input);
            r.ready = true;
            1
        }
        _ => FAIL,
    }
}
