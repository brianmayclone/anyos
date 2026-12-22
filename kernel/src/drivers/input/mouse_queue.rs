//! Timestamp at the common enqueue boundary, including the VM pointer drivers.
//! Storage is fixed so enqueue never allocates or prints in interrupt context.
use crate::arch::x86::pit::elapsed_100ns;

const CAPACITY: usize = 256;
const MS: u64 = 10_000;
const LIMIT: u64 = 100 * MS;
const REPORT_INTERVAL: u64 = 5_000 * MS;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Delay {
    pub(crate) oldest_ms: u64,
    pub(crate) poll_gap_ms: Option<u64>,
    pub(crate) pending: usize,
}

pub(crate) struct Queue<T: Copy> {
    slots: [Option<(u64, T)>; CAPACITY],
    head: usize,
    len: usize,
    last_poll: Option<u64>,
    last_report: Option<u64>,
}

impl<T: Copy> Queue<T> {
    pub(crate) const fn new() -> Self {
        Self {
            slots: [None; CAPACITY],
            head: 0,
            len: 0,
            last_poll: None,
            last_report: None,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Keyboard events precede pointer events in a batch. Keep room for
    /// queued pointer input, but always leave at least half for typing.
    /// Single-event callers keep the existing keyboard-first semantics.
    pub(crate) fn keyboard_budget(&self, max: usize) -> usize {
        max - self.len().min(max / 2)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn push_back(&mut self, event: T) {
        if self.len == CAPACITY {
            return;
        }
        let tail = (self.head + self.len) % CAPACITY;
        self.slots[tail] = Some((elapsed_100ns(), event));
        self.len += 1;
    }

    pub(crate) fn pop_front(&mut self) -> Option<T> {
        let (_, event) = self.slots[self.head].take()?;
        self.head = (self.head + 1) % CAPACITY;
        self.len -= 1;
        Some(event)
    }

    pub(crate) fn clear(&mut self) {
        while self.pop_front().is_some() {}
        self.last_poll = None;
    }

    /// Called once per compositor poll, even if the keyboard filled the batch.
    /// A long gap alone is normal when the desktop has been idle.
    pub(crate) fn poll(&mut self) -> Option<Delay> {
        let now = elapsed_100ns();
        let previous = self.last_poll.replace(now);
        let (first, _) = self.slots[self.head]?;
        let waited = now.saturating_sub(first);
        if waited <= LIMIT
            || self
                .last_report
                .is_some_and(|t| now.saturating_sub(t) < REPORT_INTERVAL)
        {
            return None;
        }
        self.last_report = Some(now);
        Some(Delay {
            oldest_ms: waited.div_ceil(MS),
            poll_gap_ms: previous.map(|t| now.saturating_sub(t) / MS),
            pending: self.len,
        })
    }
}
