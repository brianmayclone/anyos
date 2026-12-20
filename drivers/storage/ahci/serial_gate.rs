//! Single-port admission for non-queued ATA commands.
use core::sync::atomic::{AtomicU64, Ordering};

// While held, the high word records the first competing thread. On release
// give it two ticks to resume before a bulk issuer can take the port again.
// A descheduled or terminated waiter must never leave the port unavailable.
// A running command, in contrast, never expires.
const HELD: u32 = u32::MAX;
const GRACE_TICKS: u32 = 2;

pub(crate) struct SerialGate(AtomicU64);

impl SerialGate {
    pub(crate) const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub(crate) fn held(&self) -> bool {
        self.0.load(Ordering::Acquire) as u32 == HELD
    }

    pub(crate) fn try_enter(&self, tid: u32, now: u32) -> bool {
        let state = self.0.load(Ordering::Acquire);
        let tag = state as u32;
        let upper = (state >> 32) as u32;
        if tag == HELD {
            if upper == 0 && tid != 0 && tid != HELD {
                let _ = self.0.compare_exchange(
                    state,
                    state | (u64::from(tid) << 32),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
            }
            return false;
        }
        if tag != 0 && tag != tid && now.wrapping_sub(upper) < GRACE_TICKS {
            return false;
        }
        self.0
            .compare_exchange(state, u64::from(HELD), Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
    }

    pub(crate) fn leave(&self, now: u32) {
        // Only a first waiter can race this transition.
        let _ = self
            .0
            .fetch_update(Ordering::Release, Ordering::Relaxed, |state| {
                let waiter = state >> 32;
                Some(if waiter == 0 {
                    0
                } else {
                    (u64::from(now) << 32) | waiter
                })
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_waiter_precedes_bulk_reentry() {
        let gate = SerialGate::new();
        assert!(gate.try_enter(1, 0));
        assert!(!gate.try_enter(2, 1));
        assert!(!gate.try_enter(3, 10));
        assert!(gate.held());
        gate.leave(20);
        assert!(!gate.try_enter(1, 20));
        assert!(!gate.try_enter(3, 21));
        assert!(gate.try_enter(2, 21));
        gate.leave(22);
        assert!(gate.try_enter(1, 22));
    }
    #[test]
    fn abandoned_preference_expires_across_wrap_but_owner_does_not() {
        let gate = SerialGate::new();
        assert!(gate.try_enter(0, 0));
        assert!(!gate.try_enter(2, 1000));
        assert!(!gate.try_enter(1, u32::MAX));
        gate.leave(u32::MAX);
        assert!(!gate.try_enter(1, 0));
        assert!(gate.try_enter(1, 1));
    }

    #[test]
    fn concurrent_issuers_never_overlap() {
        use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
        let gate = SerialGate::new();
        let occupied = AtomicU32::new(0);
        let clock = AtomicU32::new(0);
        std::thread::scope(|scope| {
            for tid in 1..=8 {
                let (gate, occupied, clock) = (&gate, &occupied, &clock);
                scope.spawn(move || {
                    for _ in 0..2000 {
                        while !gate.try_enter(tid, clock.fetch_add(1, SeqCst)) {
                            std::thread::yield_now();
                        }
                        assert_eq!(occupied.swap(tid, SeqCst), 0);
                        assert_eq!(occupied.swap(0, SeqCst), tid);
                        gate.leave(clock.load(SeqCst));
                    }
                });
            }
        });
        assert!(!gate.held());
    }
}
