//! Single-object event waits. The owning object's lock serializes registration,
//! SetEvent, ResetEvent and timeout. A reset affects future acquisitions only.
extern crate alloc;
use alloc::collections::VecDeque;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

pub(super) struct Event {
    manual: bool,
    signaled: bool,
    pending: VecDeque<Weak<AtomicBool>>,
}

impl Event {
    pub(super) fn new(manual: bool, signaled: bool) -> Self {
        Self {
            manual,
            signaled,
            pending: VecDeque::new(),
        }
    }

    pub(super) fn is_signaled(&self) -> bool {
        self.signaled
    }

    /// Returns the addresses of the tickets that got the signal.
    pub(super) fn set(&mut self, value: bool) -> Vec<usize> {
        let mut granted = Vec::new();
        self.signaled = value;
        if !value {
            return granted;
        }
        while let Some(ticket) = self.pending.pop_front() {
            if let Some(waiter) = ticket.upgrade() {
                waiter.store(true, Ordering::Release);
                granted.push(Arc::as_ptr(&waiter) as usize);
                if !self.manual {
                    self.signaled = false;
                    break;
                }
            }
        }
        granted
    }

    pub(super) fn is_manual(&self) -> bool {
        self.manual
    }

    /// Probe and optionally queue in one critical section. A zero timeout
    /// never allocates a ticket or leaves a waiter behind.
    pub(super) fn acquire(&mut self, ticket: Option<&Arc<AtomicBool>>) -> bool {
        if self.signaled {
            self.signaled = self.manual;
            return true;
        }
        if let Some(ticket) = ticket {
            self.pending.push_back(Arc::downgrade(ticket));
        }
        false
    }

    /// A signal already assigned before the timeout wins the race.
    pub(super) fn cancel(&mut self, ticket: &Arc<AtomicBool>) -> bool {
        self.pending
            .retain(|w| w.as_ptr() != Arc::as_ptr(ticket) && w.strong_count() != 0);
        ticket.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ticket() -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(false))
    }

    #[test]
    fn reset_preserves_manual_grants() {
        let mut e = Event::new(true, false);
        let (a, b) = (ticket(), ticket());
        assert!(!e.acquire(Some(&a)));
        assert!(!e.acquire(Some(&b)));
        e.set(true);
        assert!(e.acquire(None));
        e.set(false);
        assert!(e.cancel(&a) && e.cancel(&b));
        assert!(!e.acquire(None));
    }

    #[test]
    fn auto_reset_wakes_one_even_if_immediately_reset() {
        let mut e = Event::new(false, false);
        let (a, b) = (ticket(), ticket());
        assert!(!e.acquire(Some(&a)));
        assert!(!e.acquire(Some(&b)));
        e.set(true);
        e.set(false);
        assert!(a.load(Ordering::Acquire));
        assert!(!b.load(Ordering::Acquire));
        assert!(!e.acquire(None));
        e.set(true);
        assert!(b.load(Ordering::Acquire));
        assert!(!e.acquire(None));
    }

    #[test]
    fn cancelled_wait_does_not_consume_later_signal() {
        let mut e = Event::new(false, true);
        assert!(e.acquire(None));
        let a = ticket();
        assert!(!e.acquire(Some(&a)));
        assert!(!e.cancel(&a));
        assert!(!e.acquire(Some(&ticket())));
        e.set(true);
        e.set(true);
        assert!(e.acquire(None));
        assert!(!e.acquire(None));
        assert!(!a.load(Ordering::Acquire));
        assert!(e.pending.is_empty());
    }
}
