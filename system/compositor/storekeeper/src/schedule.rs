//! When a source is asked again.

const EVERY: u64 = 6 * 3600;
const FIRST_RETRY: u64 = 2 * 60;

pub struct Schedule {
    next: u64,
    failures: u32,
}
impl Schedule {
    pub const fn new() -> Self {
        Self { next: 0, failures: 0 }
    }
    pub fn due(&self, now: u64) -> bool {
        now >= self.next
    }
    /// Without a network the pauses double until they are as long as usual.
    pub fn done(&mut self, now: u64, ok: bool) {
        self.failures = if ok { 0 } else { (self.failures + 1).min(16) };
        let pause = if ok { EVERY } else { (FIRST_RETRY << (self.failures - 1)).min(EVERY) };
        self.next = now + pause;
    }
}

#[test]
fn pauses_grow_and_start_again() {
    let mut s = Schedule::new();
    assert!(s.due(0));
    s.done(10, false);
    assert!(!s.due(10 + FIRST_RETRY - 1) && s.due(10 + FIRST_RETRY));
    s.done(1000, false);
    assert!(!s.due(1000 + 2 * FIRST_RETRY - 1) && s.due(1000 + 2 * FIRST_RETRY));
    for _ in 0..100 {
        s.done(5000, false);
    }
    assert!(!s.due(5000 + EVERY - 1) && s.due(5000 + EVERY));
    s.done(9000, true);
    assert!(!s.due(9000 + EVERY - 1) && s.due(9000 + EVERY));
    s.done(9000, false);
    assert!(s.due(9000 + FIRST_RETRY));
}
