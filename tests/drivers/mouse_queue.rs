//! rustc --edition 2021 --test tests/drivers/mouse_queue.rs
#[path = "../../system/compositor/compositor/src/app/input_budget.rs"]
mod input_budget;
mod arch {
    pub mod x86 {
        pub mod pit {
            use std::cell::Cell;
            thread_local! { static NOW: Cell<u64> = const { Cell::new(0) }; }
            pub fn elapsed_100ns() -> u64 {
                NOW.with(Cell::get)
            }
            pub fn at(ms: u64) {
                NOW.with(|now| now.set(ms * 10_000));
            }
        }
    }
}
#[path = "../../kernel/src/drivers/input/mouse_queue.rs"]
mod mouse_queue;
use arch::x86::pit::at;
use mouse_queue::{Delay, Queue};

#[test]
fn idle_polls_and_fresh_input_after_idle_are_quiet() {
    let mut q = Queue::new();
    assert_eq!(q.poll(), None);
    at(25_000);
    assert_eq!(q.poll(), None);
    at(60_000);
    q.push_back(1);
    at(60_003);
    assert_eq!(q.poll(), None);
    assert_eq!(q.pop_front(), Some(1));
    at(85_000);
    assert_eq!(q.poll(), None);
}

#[test]
fn strict_threshold_oldest_event_and_keyboard_pressure() {
    let mut q = Queue::new();
    at(10);
    q.push_back(1);
    at(90);
    q.push_back(2);
    at(110);
    assert_eq!(q.poll(), None);
    // A keyboard-only batch exhausted the requested event count.
    at(111);
    assert_eq!(
        q.poll(),
        Some(Delay {
            oldest_ms: 101,
            poll_gap_ms: Some(1),
            pending: 2
        })
    );
    assert_eq!(q.pop_front(), Some(1));
    assert_eq!(q.pop_front(), Some(2));
    assert!(q.is_empty());
}

#[test]
fn partial_drain_uses_actual_next_timestamp_and_rate_limits() {
    let mut q = Queue::new();
    q.push_back(7);
    at(190);
    q.push_back(8);
    at(200);
    assert_eq!(
        q.poll(),
        Some(Delay {
            oldest_ms: 200,
            poll_gap_ms: None,
            pending: 2
        })
    );
    assert_eq!(q.pop_front(), Some(7));
    at(5199);
    assert_eq!(q.poll(), None);
    at(5200);
    assert_eq!(
        q.poll(),
        Some(Delay {
            oldest_ms: 5010,
            poll_gap_ms: Some(1),
            pending: 1
        })
    );
    assert_eq!(q.pop_front(), Some(8));
}

#[test]
fn splash_takeover_drops_old_timing_and_events() {
    let mut q = Queue::new();
    q.push_back(1);
    q.poll();
    at(4000);
    q.clear();
    assert!(q.is_empty());
    assert_eq!(q.pop_front(), None);
    q.push_back(2);
    at(4200);
    assert_eq!(
        q.poll(),
        Some(Delay {
            oldest_ms: 200,
            poll_gap_ms: None,
            pending: 1
        })
    );
    assert_eq!(q.pop_front(), Some(2));
}

#[test]
fn full_and_wrapped_queue_preserves_fifo_and_timestamps() {
    let mut q = Queue::new();
    for i in 0..256 {
        at(i);
        q.push_back(i);
    }
    q.push_back(9999);
    assert_eq!(q.len(), 256);
    for i in 0..250 {
        assert_eq!(q.pop_front(), Some(i));
    }
    for i in 256..506 {
        at(i);
        q.push_back(i);
    }
    assert_eq!(
        q.poll(),
        Some(Delay {
            oldest_ms: 255,
            poll_gap_ms: None,
            pending: 256
        })
    );
    for i in 250..506 {
        assert_eq!(q.pop_front(), Some(i));
    }
    assert!(q.is_empty());
}

#[test]
fn backwards_clock_does_not_invent_delay() {
    let mut q = Queue::new();
    at(200);
    q.push_back(0);
    at(180);
    assert_eq!(q.poll(), None);
    at(301);
    assert_eq!(
        q.poll(),
        Some(Delay {
            oldest_ms: 101,
            poll_gap_ms: Some(121),
            pending: 1
        })
    );
}

#[test]
fn keyboard_flood_cannot_exclude_queued_pointer_events() {
    let mut q = Queue::new();
    assert_eq!(q.keyboard_budget(256), 256);
    q.push_back(0);
    assert_eq!(q.keyboard_budget(0), 0);
    assert_eq!(q.keyboard_budget(1), 1);
    assert_eq!(q.keyboard_budget(256), 255);
    for n in 1..256 {
        q.push_back(n);
    }
    let mut next = 0;
    for limit in [2, 3, 5, 64, 256, 256] {
        let keys = q.keyboard_budget(limit);
        assert!(keys >= limit.div_ceil(2));
        let pointers = limit - keys;
        assert_eq!(pointers, (limit / 2).min(q.len()));
        for _ in 0..pointers {
            assert_eq!(q.pop_front(), Some(next));
            next += 1;
        }
    }
    assert!(q.is_empty());
    assert_eq!(q.keyboard_budget(64), 64);
}

#[test]
fn unused_keyboard_slots_remain_available_to_pointer_events() {
    let mut q = Queue::new();
    for n in 1..=8 {
        q.push_back(n);
    }
    for keys in [1, 0] {
        let limit = 5;
        let key_count = q.keyboard_budget(limit).min(keys);
        for _ in key_count..limit {
            if q.pop_front().is_none() {
                break;
            }
        }
        assert_eq!(q.len(), if keys == 1 { 4 } else { 0 });
    }
}
