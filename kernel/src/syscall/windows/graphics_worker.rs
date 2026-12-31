// SPDX-License-Identifier: MIT
//! The way in for the graphics service when the Vulkan driver of the card is one
//! for Windows: service 0x0344 of `drivers/gpu/service-windows`. The same jobs
//! as in linux/vulkan_service.rs, see docs/graphics-api.md.
//!
//! Only the program that the kernel has started for this may be the service. It
//! gets a number that its own workers show to join. From its first job on a
//! worker has no rights left: no files, no network, no other program, no child.
use crate::{
    drivers::gpu::{service::{self, Memory, CAPS_BYTES, COMMANDS, JOB_BYTES}, service_start},
    fs::vfs::shm::Anonymous,
    syscall::{handlers::helpers, linux::{futex_wait_word, futex_wake_addr, vulkan_service}},
    task::{restriction::{Restriction, JOB_CHILDLESS}, scheduler},
};
use core::sync::atomic::{AtomicU64, Ordering};

pub(super) const CALL: u32 = 0x0344;

/// a: capabilities, b: their size. Returns the number for the workers.
const REGISTER: u32 = 0;
/// a: where the job goes, b: room. The first one locks the worker in.
const NEXT: u32 = 1;
/// a: job, b: success, c: address of the memory or 0
const ANSWER: u32 = 2;
/// a: the number from REGISTER
const JOIN: u32 = 3;
/// a: timeline, b: number up to which it is done
const REACHED: u32 = 4;
/// a: size. Returns the address of memory that an answer can hand out.
const SHARE: u32 = 5;
/// a: address, b: size. A program that got the memory keeps it.
const UNSHARE: u32 = 6;
/// Sleep on a word of shared memory. a: address, b: what it contains, c: ms
const WAIT: u32 = 7;
/// a: address, b: how many threads
const WAKE: u32 = 8;

/// As much as one mapping of a program may have, see syscall/vulkan.rs.
const MOST: u64 = 256 << 20;

static NUMBER: AtomicU64 = AtomicU64::new(0);

/// Zero means refused, for NEXT also that there is no job now.
pub(super) fn call(op: u32, a: u64, b: u64, c: u64) -> u64 {
    match op {
        REGISTER => register(a, b).unwrap_or(0),
        JOIN => (a != 0 && a == NUMBER.load(Ordering::Acquire) && service::join()) as u64,
        _ if !service::is_worker() => 0,
        NEXT => next(a, b) as u64,
        ANSWER => answer(a, b, c) as u64,
        REACHED => service::reached(u32::try_from(a).unwrap_or(u32::MAX), b) as u64,
        SHARE => share(a).unwrap_or(0),
        UNSHARE => unshare(a, b) as u64,
        WAIT => {
            if a % 4 == 0 && helpers::is_user_range_accessible(a, 4) {
                futex_wait_word(a, b as u32, Some(c.min(1000) as u32));
            }
            1
        }
        WAKE if a % 4 == 0 && helpers::is_user_range_accessible(a, 4) => {
            futex_wake_addr(a, b as u32);
            1
        }
        _ => 0,
    }
}

fn register(at: u64, bytes: u64) -> Option<u64> {
    if !service_start::is_ours(scheduler::current_tid()) || bytes != CAPS_BYTES as u64 {
        return None;
    }
    let caps = helpers::copy_user_bytes(at, CAPS_BYTES, CAPS_BYTES)?.try_into().ok()?;
    let mut number = [0; 8];
    crate::random::fill_random(&mut number);
    let number = u64::from_le_bytes(number) | 1;
    // Before the workers of an earlier service could join this one.
    NUMBER.store(number, Ordering::Release);
    service::register(caps).then_some(number)
}

fn next(at: u64, room: u64) -> bool {
    if room != (JOB_BYTES + COMMANDS) as u64 || !helpers::is_user_range_writable(at, room) || !lock_in() {
        return false;
    }
    service::next().is_some_and(|order| {
        helpers::copy_to_user_bytes(at, order.job.bytes(), JOB_BYTES)
            && (order.data.is_empty()
                || helpers::copy_to_user_bytes(at + JOB_BYTES as u64, &order.data, order.data.len()))
    })
}

/// It cannot be taken back, so the first job is enough.
fn lock_in() -> bool {
    let tid = scheduler::current_tid();
    let locked = || {
        scheduler::thread_limits(tid)
            .is_some_and(|l| l.process == Restriction::NOTHING && l.job & JOB_CHILDLESS != 0)
    };
    if !locked() {
        let Some(space) = super::current_process_pd() else { return false };
        scheduler::restrict_job(tid, JOB_CHILDLESS);
        scheduler::restrict_process(space, Restriction::NOTHING);
    }
    locked()
}

fn answer(id: u64, good: u64, at: u64) -> bool {
    let memory = match at {
        0 => None,
        _ => match service::shared(at, false) {
            Some(file) => Some(Memory::File(file)),
            None => return false,
        },
    };
    good <= 1 && service::answer(id as u32, good == 1, memory)
}

fn unshare(at: u64, bytes: u64) -> bool {
    let Some(file) = service::shared(at, true) else { return false };
    let size = file.data.lock().object.size;
    size == bytes && vulkan_service::hide(at, bytes)
}

fn share(bytes: u64) -> Option<u64> {
    if bytes == 0 || bytes % 4096 != 0 || bytes > MOST {
        return None;
    }
    let file = Anonymous::unnamed("vulkan", bytes).ok()?;
    let at = vulkan_service::show(Memory::File(file.clone()), bytes)?;
    if service::share(at, file) {
        return Some(at);
    }
    vulkan_service::hide(at, bytes);
    None
}
