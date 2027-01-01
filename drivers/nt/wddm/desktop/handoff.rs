// SPDX-License-Identifier: MIT
//! Only reset the confirmed owner of the firmware picture. NVIDIA can
//! drive the monitor directly even with a second display controller.
type Place = (u8, u8, u8);
pub(crate) fn candidate(
    vendor: u16,
    at: Place,
    owner: Option<Place>,
    displays: usize,
    mapped: bool,
) -> bool {
    mapped
        && owner == Some(at)
        && match vendor {
            0x10de => displays != 0,
            0x1002 | 0x8086 => displays == 1,
            _ => false,
        }
}

use core::sync::atomic::{AtomicU8, Ordering};
const LOADING: u8 = 0;
const READY: u8 = 1;
const GO: u8 = 2;
const ABORT: u8 = 3;

/// One permit per driver job. Cancellation also catches a worker that
/// finishes loading after the desktop has already gone back to firmware.
pub(crate) struct Permit<'a>(AtomicU8, Option<&'a Boot>);
impl<'a> Permit<'a> {
    pub(crate) fn new(boot: Option<&'a Boot>) -> Self {
        Self(AtomicU8::new(LOADING), boot)
    }
    pub(crate) fn ready(&self) -> bool {
        self.0.load(Ordering::Acquire) == READY
    }
    pub(crate) fn release(&self, allow: bool) {
        self.0
            .store(if allow { GO } else { ABORT }, Ordering::Release);
    }
    pub(crate) fn before_entry(&self, pause: impl Fn()) -> bool {
        if self
            .0
            .compare_exchange(LOADING, READY, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        while self.ready() {
            pause();
        }
        // The worker can wake after init has already committed to restart.
        // Claim entry here, not on the thread releasing the permit.
        self.0.load(Ordering::Acquire) == GO && self.1.is_none_or(Boot::enter)
    }
}

/// Only init can request a restart, and only while it is still holding
/// back login. A late start cannot reopen this window. A late first frame
/// cannot erase the recovery record after init has committed to restarting.
pub(crate) struct Boot(AtomicU8);
const OPEN: u8 = 0;
const WAITING: u8 = 1;
const CLOSED: u8 = 2;
const RESTART: u8 = 3;
const ENTERED: u8 = 4;
const FAILED: u8 = 5;
impl Boot {
    pub(crate) const fn new() -> Self {
        Self(AtomicU8::new(OPEN))
    }
    pub(crate) fn waiting(&self) -> bool {
        self.0.load(Ordering::Acquire) == WAITING
    }
    pub(crate) fn open(&self) -> bool {
        self.0.load(Ordering::Acquire) == OPEN
    }
    pub(crate) fn begin(&self) -> bool {
        self.0
            .compare_exchange(OPEN, WAITING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    fn enter(&self) -> bool {
        self.0
            .compare_exchange(WAITING, ENTERED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub(crate) fn picture(&self) -> bool {
        self.0
            .compare_exchange(ENTERED, CLOSED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub(crate) fn in_progress(&self) -> bool {
        matches!(self.0.load(Ordering::Acquire), WAITING | ENTERED)
    }
    pub(crate) fn failed(&self) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                matches!(state, WAITING | ENTERED).then_some(FAILED)
            });
    }
    /// Close an idle window atomically with respect to begin(). Once a
    /// driver owns the display, let its first-picture deadline decide.
    pub(crate) fn finish_after(&self, wait: impl FnOnce()) -> bool {
        if self
            .0
            .compare_exchange(OPEN, CLOSED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return false;
        }
        if self.in_progress() {
            wait();
        }
        self.finish()
    }
    pub(crate) fn recovering(&self) -> bool {
        matches!(
            self.0.load(Ordering::Acquire),
            WAITING | ENTERED | FAILED | RESTART
        )
    }
    pub(crate) fn finish(&self) -> bool {
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| match state {
                OPEN => Some(CLOSED),
                WAITING | ENTERED | FAILED => Some(RESTART),
                _ => None,
            })
            .is_ok_and(|state| matches!(state, WAITING | ENTERED | FAILED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_missing_first_picture_requests_one_restart() {
        let boot = Boot::new();
        assert!(boot.open() && boot.begin());
        assert!(!boot.begin());
        assert!(boot.finish());
        assert!(!boot.finish() && !boot.begin() && !boot.picture());
        assert!(boot.recovering() && !boot.waiting());
        let next = Boot::new();
        assert!(!next.finish());
        assert!(!next.begin());
        let good = Boot::new();
        assert!(good.begin() && good.enter() && good.picture());
        assert!(!good.finish());
    }

    #[test]
    fn restart_between_release_and_worker_wakeup_stops_entry() {
        let boot = Boot::new();
        assert!(boot.begin());
        let job = Permit::new(Some(&boot));
        assert!(!job.before_entry(|| {
            job.release(true);
            assert!(boot.finish());
        }));
        assert!(boot.recovering());
    }

    #[test]
    fn cancelled_job_cannot_enter_after_timeout() {
        let permit = Permit::new(None);
        permit.release(false);
        assert!(!permit.before_entry(|| panic!("cancelled job waited")));
        for allow in [true, false] {
            let permit = Permit::new(None);
            assert!(!permit.ready());
            assert_eq!(
                permit.before_entry(|| {
                    assert!(permit.ready());
                    permit.release(allow);
                }),
                allow
            );
        }
    }

    #[test]
    fn only_a_known_firmware_owner_after_remapping() {
        let gpu = (0, 8, 0);
        for vendor in [0x10de, 0x1002, 0x8086] {
            assert!(candidate(vendor, gpu, Some(gpu), 1, true));
            assert!(!candidate(vendor, gpu, None, 1, true));
            assert!(!candidate(vendor, gpu, Some((0, 2, 0)), 1, true));
            assert!(!candidate(vendor, gpu, Some(gpu), 1, false));
        }
        assert!(!candidate(0x1234, gpu, Some(gpu), 1, true));
    }

    #[test]
    fn nvidia_firmware_owner_with_an_integrated_adapter() {
        let gpu = (1, 0, 0);
        assert!(candidate(0x10de, gpu, Some(gpu), 2, true));
        assert!(!candidate(0x10de, gpu, None, 2, true));
        assert!(!candidate(0x10de, gpu, Some(gpu), 2, false));
        assert!(!candidate(0x1002, gpu, Some(gpu), 2, true));
    }

    #[test]
    fn service_timeout_does_not_cancel_a_healthy_handoff() {
        let boot = Boot::new();
        assert!(boot.begin() && boot.enter());
        // The driver draws after the service deadline, within its own limit.
        assert!(!boot.finish_after(|| assert!(boot.picture())));
        assert!(!boot.begin());
        let idle = Boot::new();
        assert!(!idle.finish_after(|| panic!("no handoff to wait for")));
        assert!(!idle.begin());
        let failed = Boot::new();
        assert!(failed.begin() && failed.enter());
        failed.failed();
        assert!(failed.finish_after(|| panic!("driver already failed")));
        assert!(!failed.picture() && !failed.finish());
        let hung = Boot::new();
        assert!(hung.begin());
        assert!(hung.finish_after(|| {}));
        assert!(!hung.enter() && !hung.finish());
    }

    #[test]
    fn both_functions_of_a_hybrid_machine_keep_their_state() {
        let panel = (0, 2, 0);
        assert!(!candidate(0x8086, panel, Some(panel), 2, true));
        assert!(!candidate(0x10de, (1, 0, 0), Some(panel), 2, true));
    }
}
