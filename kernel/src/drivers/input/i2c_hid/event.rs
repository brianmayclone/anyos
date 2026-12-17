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
    fn bad_length_cannot_trigger_reset_or_motion() {
        for raw in [&[][..], &[0], &[1, 0], &[2, 0], &[4, 0, 1], &[0xff, 0xff]] {
            assert_eq!(input(raw), None);
        }
    }
}
