//! Shared memory that the desktop still has to read. The program goes on, and
//! the memory is freed when the desktop reports that it has read it.

use core::sync::atomic::{AtomicU32, Ordering::AcqRel, Ordering::Acquire, Ordering::Release};

use crate::syscall;

/// The desktop has read the memory: [RESP, shm_id, 0, app_tid, 0]
pub const RESP_SHM_READ: u32 = 0x2003;

/// A desktop that has not answered by now started anew or refused the message.
const TIMEOUT_MS: u32 = 5000;
const EMPTY: AtomicU32 = AtomicU32::new(0);
static IDS: [AtomicU32; 8] = [EMPTY; 8];
static SINCE: [AtomicU32; 8] = [EMPTY; 8];

/// Sends a message about the memory and keeps it until the desktop has read it.
pub fn send(channel_id: u32, message: &[u32; 5], shm_id: u32) {
    let now = syscall::uptime_ms();
    for (id, since) in IDS.iter().zip(&SINCE) {
        let held = id.load(Acquire);
        if held != 0 && now.wrapping_sub(since.load(Acquire)) > TIMEOUT_MS {
            give_back(held);
        }
    }
    for (id, since) in IDS.iter().zip(&SINCE) {
        if id.load(Acquire) == 0 {
            since.store(now, Release);
            if id.compare_exchange(0, shm_id, AcqRel, Acquire).is_ok() {
                syscall::evt_chan_emit(channel_id, message);
                return;
            }
        }
    }
    // Too much at once. Two frames are usually enough for the desktop.
    send_unanswered(channel_id, message, shm_id, 32);
}

/// Without a thread that the desktop could answer.
pub fn send_unanswered(channel_id: u32, message: &[u32; 5], shm_id: u32, wait_ms: u32) {
    syscall::evt_chan_emit(channel_id, message);
    syscall::sleep(wait_ms);
    free(shm_id);
}

pub fn is_lent(shm_id: u32) -> bool {
    IDS.iter().any(|id| id.load(Acquire) == shm_id)
}

/// Whether this message was only about lent memory.
pub fn arrived(message: &[u32; 5]) -> bool {
    if message[0] != RESP_SHM_READ {
        return false;
    }
    give_back(message[1]);
    true
}

fn give_back(shm_id: u32) {
    if shm_id != 0 && IDS.iter().any(|id| id.compare_exchange(shm_id, 0, AcqRel, Acquire).is_ok()) {
        free(shm_id);
    }
}

fn free(shm_id: u32) {
    syscall::shm_unmap(shm_id);
    syscall::shm_destroy(shm_id);
}
