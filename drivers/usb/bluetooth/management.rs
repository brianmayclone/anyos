// SPDX-License-Identifier: MIT
//! One privileged desktop agent and the settings client exchange metadata
//! and actions only. No link keys are exposed to Settings or other users.
use crate::sync::spinlock::Spinlock;
use crate::task::{capabilities::CAP_SYSTEM, scheduler};

pub const PAGE: usize = 8 * 80;
struct Inbox {
    owner: u32,
    uid: u16,
    inventory: [u8; PAGE],
    request: [u8; 7],
}
static BOX: Spinlock<Inbox> = Spinlock::new(Inbox {
    owner: 0,
    uid: 0,
    inventory: [0; PAGE],
    request: [0; 7],
});
fn identity(tid: u32, name: &[u8]) -> Option<u16> {
    let (id, uid, caps, _) = scheduler::thread_app_identity(tid)?;
    let len = id.iter().position(|b| *b == 0).unwrap_or(id.len());
    (caps & CAP_SYSTEM != 0 && &id[..len] == name).then_some(uid)
}
pub fn manager(tid: u32) -> bool {
    identity(tid, b"btmon").is_some()
}

pub fn publish(tid: u32, rows: &[u8]) -> bool {
    let Some(uid) = identity(tid, b"btmon") else {
        return false;
    };
    if rows.len() != PAGE {
        return false;
    }
    let mut m = BOX.lock();
    if m.owner != tid || m.uid != uid {
        m.request.fill(0);
        m.owner = tid;
        m.uid = uid;
    }
    m.inventory.copy_from_slice(rows);
    true
}
pub fn read(tid: u32, rows: &mut [u8]) -> bool {
    let Some(uid) = identity(tid, b"com.anyos.settings") else {
        return false;
    };
    let owner = BOX.lock().owner;
    if owner == 0 || !scheduler::thread_exists(owner) {
        return false;
    }
    let m = BOX.lock();
    if m.uid != uid || owner != m.owner || rows.len() != PAGE {
        return false;
    }
    rows.copy_from_slice(&m.inventory);
    true
}
pub fn request(tid: u32, data: &[u8]) -> bool {
    let Some(uid) = identity(tid, b"com.anyos.settings") else {
        return false;
    };
    let mut m = BOX.lock();
    if m.uid != uid
        || m.owner == 0
        || m.request[0] != 0
        || data.len() != 7
        || !(1..=7).contains(&data[0])
    {
        return false;
    }
    m.request.copy_from_slice(data);
    true
}
pub fn take(tid: u32) -> Option<[u8; 7]> {
    let mut m = BOX.lock();
    if m.owner != tid || m.request[0] == 0 {
        return None;
    }
    Some(core::mem::take(&mut m.request))
}
