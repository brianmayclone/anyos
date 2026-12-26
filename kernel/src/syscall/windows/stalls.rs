//! Report window threads that stop taking messages, like the "not
//! responding" state of Windows, together with the service they are in.
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// Time without a message after which a window counts as not responding.
const LIMIT_MS: u32 = 10_000;
/// Interval between two looks at the windows of a process.
const LOOK_MS: u32 = 5_000;
const THREADS: usize = 4096;
const PROCESSES: usize = 64;

/// What a thread did last. Threads whose numbers share a place overwrite
/// each other; `tid` tells whom the entry belongs to.
struct Entry {
    tid: AtomicU32,
    polled: AtomicU32,
    begun: AtomicU32,
    service: AtomicU32,
    args: [AtomicU64; 2],
    reported: AtomicU32,
    pd: AtomicU64,
    /// Handle of the latest wait for a single object.
    waited: AtomicU64,
    /// The latest eight services without direct repetitions, 16 bits each.
    recent: [AtomicU64; 2],
}

static ENTRIES: [Entry; THREADS] = [const {
    Entry {
        tid: AtomicU32::new(0), polled: AtomicU32::new(0), begun: AtomicU32::new(0),
        service: AtomicU32::new(0), args: [const { AtomicU64::new(0) }; 2], reported: AtomicU32::new(0),
        pd: AtomicU64::new(0), waited: AtomicU64::new(0),
        recent: [const { AtomicU64::new(0) }; 2],
    }
}; THREADS];

fn entry(tid: u32) -> &'static Entry {
    &ENTRIES[tid as usize % THREADS]
}

/// Another processor may have noted `then` a moment after `now` was read.
fn elapsed(then: u32, now: u32) -> u32 {
    let passed = now.wrapping_sub(then);
    if passed > u32::MAX / 2 { 0 } else { passed }
}

/// Whether the thread has taken no message for so long that it is reported.
fn silent(polled: u32, now: u32) -> bool {
    elapsed(polled, now) >= LIMIT_MS
}

/// Note the service that the current thread enters.
pub(super) fn enter(pd: u64, nr: u32, a1: u64, a2: u64) {
    let tid = crate::task::scheduler::current_tid();
    let now = crate::syscall::handlers::sys_uptime_ms();
    let own = entry(tid);
    if own.tid.swap(tid, Relaxed) != tid {
        own.polled.store(now, Relaxed);
        own.reported.store(0, Relaxed);
        own.waited.store(0, Relaxed);
    }
    own.pd.store(pd, Relaxed);
    if nr == super::handles::WAIT {
        own.waited.store(a1, Relaxed);
    }
    if nr == libwxeui::TRY_MESSAGE {
        let last = own.polled.swap(now, Relaxed);
        if own.reported.swap(0, Relaxed) != 0 {
            crate::serial_println!("wxe: window thread T{} takes messages again after {} ms", tid, now.wrapping_sub(last));
        }
    }
    if own.service.swap(nr, Relaxed) != nr {
        let [new, old] = push([own.recent[0].load(Relaxed), own.recent[1].load(Relaxed)], nr);
        own.recent[0].store(new, Relaxed);
        own.recent[1].store(old, Relaxed);
    }
    own.args[0].store(a1, Relaxed);
    own.args[1].store(a2, Relaxed);
    own.begun.store(now, Relaxed);

    static LOOKED: [AtomicU32; PROCESSES] = [const { AtomicU32::new(0) }; PROCESSES];
    let looked = &LOOKED[(pd >> 12) as usize % PROCESSES];
    let last = looked.load(Relaxed);
    if elapsed(last, now) >= LOOK_MS && looked.compare_exchange(last, now, Relaxed, Relaxed).is_ok() {
        look(pd, now);
    }
}

/// Put a service before the others, the oldest one drops out.
fn push([new, old]: [u64; 2], nr: u32) -> [u64; 2] {
    [new << 16 | u64::from(nr as u16), old << 16 | new >> 48]
}

fn look(pd: u64, now: u32) {
    let mut owners: Vec<u32> = super::ui::window_threads(pd);
    owners.sort_unstable();
    owners.dedup();
    for tid in owners {
        let e = entry(tid);
        if e.tid.load(Relaxed) != tid || !silent(e.polled.load(Relaxed), now) || e.reported.swap(1, Relaxed) != 0 {
            continue;
        }
        let waited = e.waited.load(Relaxed);
        crate::serial_println!(
            "wxe: window thread T{} takes no messages for {} ms, {}, last wait {:#x} {}, before {:016x} {:016x}",
            tid, elapsed(e.polled.load(Relaxed), now), Service(e, now),
            waited, super::handles::describe(waited), e.recent[0].load(Relaxed), e.recent[1].load(Relaxed),
        );
        // It may wait for another thread that is held up in a service or that
        // is busy with something long.
        let awaited = super::handles::thread_id(waited);
        for other in ENTRIES.iter().filter(|o| o.pd.load(Relaxed) == pd) {
            let id = other.tid.load(Relaxed);
            if id != tid && (awaited == Some(id) || elapsed(other.begun.load(Relaxed), now) >= LOOK_MS)
                && crate::task::scheduler::thread_exists(id)
            {
                let waited = other.waited.load(Relaxed);
                crate::serial_println!("wxe:   T{}{} {}, last wait {:#x} {}, before {:016x} {:016x}", id,
                    if awaited == Some(id) { " (awaited)" } else { "" }, Service(other, now), waited,
                    super::handles::describe(waited), other.recent[0].load(Relaxed), other.recent[1].load(Relaxed));
            }
        }
    }
}

/// The service of an entry with its first arguments and its duration.
struct Service<'a>(&'a Entry, u32);

impl core::fmt::Display for Service<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self(e, now) = self;
        write!(f, "service {:#06x} a1={:#x} a2={:#x} since {} ms", e.service.load(Relaxed),
            e.args[0].load(Relaxed), e.args[1].load(Relaxed), elapsed(e.begun.load(Relaxed), *now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_services_stand_first() {
        let all = (1..=9).fold([0, 0], push);
        assert_eq!(all, [0x0006_0007_0008_0009, 0x0002_0003_0004_0005]);
    }

    #[test]
    fn a_thread_is_silent_after_the_limit_and_across_the_wrap() {
        assert!(!silent(1_000, 1_000 + LIMIT_MS - 1));
        assert!(silent(1_000, 1_000 + LIMIT_MS));
        assert!(!silent(u32::MAX - 10, 100));
        assert!(!silent(1_001, 1_000));
        assert!(silent(u32::MAX - 10, LIMIT_MS));
    }
}
