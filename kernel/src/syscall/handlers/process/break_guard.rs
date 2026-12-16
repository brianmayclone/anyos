// Serialize heap changes by page directory. The scheduler's two individual
// brk accesses cannot serialize the page work between them. Only protect the
// small ownership records with spinlocks, never faults, allocation or waits.
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    pd: u64,
    tid: u32,
}

const FREE: Owner = Owner { pd: 0, tid: 0 };
const SLOTS: usize = 8;
type Bucket = Spinlock<[Owner; SLOTS]>;
static OWNERS: [Bucket; 64] = [const { Spinlock::new([FREE; SLOTS]) }; 64];

struct Guard {
    bucket: &'static Bucket,
    index: usize,
    owner: Owner,
}

impl Guard {
    fn acquire() -> Option<Self> {
        // Obtain the matching TID and address space in one scheduler snapshot.
        let (tid, pd, _) = scheduler::current_exit_info();
        let pd = pd?.as_u64();
        if tid == 0 || pd == 0 {
            return None;
        }
        let owner = Owner { pd, tid };
        let bucket = &OWNERS[((pd >> 12) ^ (pd >> 18)) as usize % OWNERS.len()];
        let mut attempts = 0;
        loop {
            let (index, holder) = {
                let mut slots = bucket.lock();
                let index = if let Some(i) = slots.iter().position(|s| s.pd == pd) {
                    i
                } else if let Some(index) = slots.iter().position(|s| *s == FREE) {
                    slots[index] = owner;
                    return Some(Self {
                        bucket,
                        index,
                        owner,
                    });
                } else {
                    // More simultaneous address spaces than slots. Inspect
                    // each in turn, including abandoned entries for other PDs.
                    attempts as usize % SLOTS
                };
                (index, slots[index])
            };

            // A killed thread may never return through Drop. Its scheduler
            // state can already be Terminated while the syscall is still
            // executing on a remote CPU. Don't reclaim it during that window.
            if !scheduler::thread_exists(holder.tid)
                && !(0..crate::arch::hal::MAX_CPUS)
                    .any(|cpu| scheduler::per_cpu_current_tid(cpu) == holder.tid)
            {
                let mut slots = bucket.lock();
                if slots[index] == holder {
                    slots[index] = FREE;
                }
                continue;
            }
            scheduler::contention_backoff(&mut attempts);
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut slots = self.bucket.lock();
        if slots[self.index] == self.owner {
            slots[self.index] = FREE;
        }
    }
}

pub(super) enum Request {
    Increment(i64),
    Absolute(u64),
}

/// Native sbrk returns the previous break or -1. Linux brk returns the
/// resulting break, which is the unchanged value on failure.
pub(super) fn update(request: Request, apply: impl FnOnce(u64, i64) -> u64) -> u64 {
    let Some(_guard) = Guard::acquire() else {
        return match request {
            Request::Increment(_) => u64::MAX,
            Request::Absolute(_) => 0,
        };
    };
    let current = scheduler::current_thread_brk();
    match request {
        Request::Increment(delta) => apply(current, delta),
        Request::Absolute(target) => {
            if target == 0 || target == current {
                return current;
            }
            // Both are user addresses. Reject an unrepresentable signed
            // difference rather than wrapping a large request into a shrink.
            let Ok(delta) = i64::try_from(target as i128 - current as i128) else {
                return current;
            };
            if apply(current, delta) == u64::MAX {
                current
            } else {
                target
            }
        }
    }
}
