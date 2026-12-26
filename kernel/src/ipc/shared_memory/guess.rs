//! Slow down programs that try numbers of shared memory.
//!
//! A program that is late for a window that has gone asks for a number or two
//! that do not exist. Whoever searches for the memory of others needs millions.
use crate::arch::hal::{timer_current_ticks64, timer_frequency_hz};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use alloc::vec::Vec;

/// So many misses in a row cost nothing.
const FREE: u64 = 64;
const PER_SECOND: u64 = 10;
const LONGEST_SECONDS: u64 = 10;

/// For each account, when its misses are paid for.
static PAID: Spinlock<Vec<(u16, u64)>> = Spinlock::new(Vec::new());

/// How long to wait after one more miss, and when all of them are paid for.
pub(crate) fn charge(paid: u64, now: u64, hz: u64) -> (u64, u64) {
    let cost = (hz / PER_SECOND).max(1);
    let paid = paid.max(now) + cost;
    ((paid - now).saturating_sub(FREE * cost).min(LONGEST_SECONDS * hz), paid)
}

/// The caller asked for a region that it cannot have. Services wait for nobody.
pub(crate) fn missed(id: u32) {
    let uid = scheduler::current_thread_uid();
    if id == 0 || uid == 0 {
        return;
    }
    let (now, hz) = (timer_current_ticks64(), timer_frequency_hz());
    let wait = {
        let mut accounts = PAID.lock();
        let at = accounts.iter().position(|a| a.0 == uid).unwrap_or_else(|| {
            accounts.push((uid, 0));
            accounts.len() - 1
        });
        let (wait, paid) = charge(accounts[at].1, now, hz);
        accounts[at].1 = paid;
        wait
    };
    if wait > 0 {
        scheduler::sleep_until((now + wait) as u32);
    }
}
