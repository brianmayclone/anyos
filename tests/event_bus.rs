//! rustc --edition 2021 --test tests/event_bus.rs -o build/event_bus && build/event_bus
//! Run the kernel bus with host locks. Record every scheduler wake and check
//! that it runs after dropping the bus lock. The guest test covers actual waits.
#![allow(dead_code)]
extern crate alloc;

mod sync {
    pub mod spinlock {
        use std::sync::{Mutex, MutexGuard};

        pub struct Spinlock<T>(Mutex<T>);

        impl<T> Spinlock<T> {
            pub const fn new(data: T) -> Self {
                Self(Mutex::new(data))
            }

            pub fn lock(&self) -> MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }

            pub fn is_locked(&self) -> bool {
                self.0.try_lock().is_err()
            }
        }
    }
}

mod syscall {
    pub mod handlers {
        pub fn wake_compositor_if_blocked() {}
    }
    pub mod windows {
        pub mod waits {
            use std::sync::Mutex;

            static TOLD: Mutex<Vec<u32>> = Mutex::new(Vec::new());

            pub fn tell_thread(tid: u32) {
                assert!(!crate::bus::is_any_bus_locked());
                TOLD.lock().unwrap().push(tid);
            }

            pub fn take() -> Vec<u32> {
                std::mem::take(&mut *TOLD.lock().unwrap())
            }
        }
    }
}

mod task {
    pub mod scheduler {
        use std::sync::Mutex;

        static WOKEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

        pub fn wake_thread(tid: u32) {
            assert!(!crate::bus::is_any_bus_locked());
            WOKEN.lock().unwrap().push(tid);
        }

        pub fn prepare_to_block_until(_: u32) {
            assert!(crate::bus::is_any_bus_locked());
        }

        pub fn take() -> Vec<u32> {
            std::mem::take(&mut *WOKEN.lock().unwrap())
        }
    }
}

#[path = "../kernel/src/ipc/event_bus.rs"]
mod bus;

// One test, since the lock checks see every bus of this process.
#[test]
fn bus_wakes_without_its_lock() {
    broadcast_fanout_timeouts_and_teardown();
    window_host_is_told();
}

// A window host does not wait on the bus. It is told of each event and still
// finds it in its queue.
fn window_host_is_told() {
    use bus::*;
    use syscall::windows::waits::take;
    let ch = channel_create(b"window-host");
    let host = channel_subscribe(ch, 0);
    let event = EventData::new(77, 1, 2, 3, 4);
    channel_emit_to(ch, host, event);
    assert!(take().is_empty());
    channel_tells(ch, 500);
    let later = channel_subscribe(ch, 0);
    channel_emit_to(ch, later, event);
    assert!(take().is_empty());
    channel_emit_to(ch, host, event);
    assert_eq!(take(), vec![500]);
    channel_emit(ch, event);
    assert_eq!(take(), vec![500]);
    assert!(task::scheduler::take().is_empty());
    for _ in 0..3 {
        assert_eq!(channel_poll(ch, host).unwrap().words, event.words);
    }
    assert!(!channel_has_events(ch, host));
    channel_destroy(ch);
    channel_emit(ch, event);
    assert!(take().is_empty());
}

fn broadcast_fanout_timeouts_and_teardown() {
    use bus::*;
    use task::scheduler::take;
    let ch = channel_create(b"fan-out");
    let queue = channel_subscribe(ch, 42);
    let mut listeners = Vec::new();
    for tid in 1..=97 {
        let sub = channel_subscribe(ch, 77);
        listeners.push(sub);
        assert!(matches!(
            channel_register_waiter_and_block(ch, sub, tid, 200),
            WaitStatus::Blocked
        ));
    }
    let register = |tid| {
        assert!(matches!(
            channel_register_waiter_and_block(ch, queue, tid, 200),
            WaitStatus::Blocked
        ));
    };
    register(200);
    register(201);
    assert!(!channel_finish_wait(ch, queue, 200));
    let event = EventData::new(77, 1, 2, 3, 4);
    channel_emit(ch, event);
    assert_eq!(take(), (1..=97).collect::<Vec<_>>());
    assert!(!channel_has_events(ch, queue));
    for sub in listeners {
        assert!(matches!(
            channel_register_waiter_and_block(ch, sub, 300, 200),
            WaitStatus::Ready
        ));
        assert_eq!(channel_poll(ch, sub).unwrap().words, event.words);
    }
    register(202);
    channel_emit_to(ch, queue, event);
    assert_eq!(take(), vec![201, 202]);
    assert!(channel_finish_wait(ch, queue, 201));
    assert_eq!(channel_poll(ch, queue).unwrap().words, event.words);
    assert!(!channel_finish_wait(ch, queue, 202));

    register(203);
    channel_unsubscribe(ch, queue);
    assert_eq!(take(), vec![203]);
    assert!(matches!(
        channel_register_waiter_and_block(ch, queue, 203, 200),
        WaitStatus::Unavailable
    ));

    let remaining = channel_subscribe(ch, 0);
    for tid in 204..=206 {
        channel_register_waiter_and_block(ch, remaining, tid, 400);
    }
    channel_destroy(ch);
    assert_eq!(take(), vec![204, 205, 206]);
    assert!(!channel_finish_wait(ch, remaining, 204));
}
