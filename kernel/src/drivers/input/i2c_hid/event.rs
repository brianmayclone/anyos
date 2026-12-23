//! An active-low level remains asserted until the worker consumes the input.
//! Collapse repeated interrupts while masked, including a late interrupt
//! arriving after the worker took the previous pending flag.
use core::sync::atomic::{AtomicU8, Ordering};

const MASKED: u8 = 0;
const ARMED: u8 = 1;
const PENDING: u8 = 2;

pub(super) struct Line(AtomicU8);
impl Line {
    pub const fn new() -> Self {
        Self(AtomicU8::new(MASKED))
    }
    pub fn arm(&self) {
        self.0.store(ARMED, Ordering::Release);
    }
    pub fn notify(&self) {
        let _ = self
            .0
            .compare_exchange(ARMED, PENDING, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn take(&self) -> bool {
        self.0
            .compare_exchange(PENDING, MASKED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Input<'a> {
    Reset,
    Report(&'a [u8]),
}

pub(super) fn input(raw: &[u8]) -> Option<Input<'_>> {
    let n = usize::from(u16::from_le_bytes(raw.get(..2)?.try_into().ok()?));
    match n {
        0 => Some(Input::Reset),
        1 | 2 => None,
        _ => Some(Input::Report(raw.get(2..n)?)),
    }
}

/// When to ask a touchpad without an interrupt, in milliseconds. A finger is
/// followed closely, an unused touchpad hardly costs anything.
pub(super) struct Interval {
    next: u64,
    active_until: u64,
    failures: u8,
}
impl Interval {
    pub const fn new() -> Self {
        Self { next: 0, active_until: 0, failures: 0 }
    }
    pub fn due(&self, now: u64) -> bool {
        now >= self.next
    }
    /// True if the answer holds a report. An idle touchpad answers with the
    /// length zero, some with ones, and some refuse the read.
    pub fn answer(&mut self, now: u64, input: Option<&[u8]>) -> Option<bool> {
        self.failures = if input.is_some() { 0 } else { self.failures + 1 };
        if self.failures > 100 {
            return None;
        }
        let report = input.is_some_and(|raw| !matches!(raw.get(..2), None | Some(&[0, 0]) | Some(&[0xff, 0xff])));
        if report {
            self.active_until = now + 500;
        }
        self.next = now + match () {
            _ if report => 4,
            _ if now < self.active_until => 8,
            _ => 30,
        };
        Some(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_worker_per_interrupt_and_no_reset_without_input() {
        let line = Line::new();
        line.notify();
        assert!(!line.take());
        line.arm();
        assert!(!line.take());
        line.notify();
        line.notify();
        assert!(line.take());
        assert_eq!(input(&[0, 0, 9]), Some(Input::Reset));
        line.notify();
        assert!(!line.take());
        line.arm();
        line.notify();
        assert!(line.take());
        assert_eq!(input(&[4, 0, 2, 3, 7]), Some(Input::Report(&[2, 3])));
    }
    #[test]
    fn polling_follows_a_finger_and_rests_without_one() {
        let mut interval = Interval::new();
        assert!(interval.due(0));
        assert_eq!(interval.answer(0, Some(&[0, 0, 9])), Some(false));
        assert!(!interval.due(29) && interval.due(30));
        assert_eq!(interval.answer(30, Some(&[4, 0, 2, 3])), Some(true));
        assert!(!interval.due(33) && interval.due(34));
        assert_eq!(interval.answer(40, Some(&[0xff, 0xff])), Some(false));
        assert!(interval.due(48));
        assert_eq!(interval.answer(530, Some(&[0, 0])), Some(false));
        assert!(!interval.due(559));
        for _ in 0..100 {
            assert_eq!(interval.answer(600, None), Some(false));
        }
        assert_eq!(interval.answer(600, None), None);
    }
    #[test]
    fn bad_length_cannot_trigger_reset_or_motion() {
        for raw in [&[][..], &[0], &[1, 0], &[2, 0], &[4, 0, 1], &[0xff, 0xff]] {
            assert_eq!(input(raw), None);
        }
    }
}
