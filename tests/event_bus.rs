//! rustc --edition 2021 --test tests/event_bus.rs -o build/event_bus && build/event_bus
//! Run the kernel bus with host locks. Record every scheduler wake and check
//! that it runs under the bus lock, and news of window hosts after it. The guest test covers actual waits.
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
            // Off the list and awake in one step: a sender can end in between.
            assert!(crate::bus::is_any_bus_locked());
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
fn bus_wakes_under_its_lock() {
    broadcast_fanout_timeouts_and_teardown();
    window_host_is_told();
    requests_stay_private();
    readers_own_their_queue();
}

const ME: u64 = 0x1000;
const OTHER: u64 = 0x2000;
const DESKTOP: u64 = 0x3000;

// Only the desktop reads what programs ask it for. Everybody reads what the
// desktop says.
fn requests_stay_private() {
    use bus::*;
    let ch = channel_create(b"compositor");
    let spy = channel_subscribe(ch, 0, OTHER, false);
    let narrow_spy = channel_subscribe(ch, 77, OTHER, false);
    let desktop = channel_subscribe(ch, 0, DESKTOP, true);
    let event = EventData::new(77, 1, 2, 3, 4);
    channel_emit(ch, ME, event);
    assert!(!channel_has_events(ch, spy, OTHER) && !channel_has_events(ch, narrow_spy, OTHER));
    assert_eq!(channel_poll(ch, desktop, DESKTOP).unwrap().words, event.words);
    for sender in [DESKTOP, KERNEL] {
        channel_emit(ch, sender, event);
        for (sub, owner) in [(spy, OTHER), (narrow_spy, OTHER), (desktop, DESKTOP)] {
            assert_eq!(channel_poll(ch, sub, owner).unwrap().words, event.words);
        }
    }
    // Without the desktop there is nobody to ask.
    space_ended(DESKTOP);
    channel_emit(ch, ME, event);
    assert!(!channel_has_events(ch, spy, OTHER));
    space_ended(OTHER);
    // Channels between programs work as before.
    let ch = channel_create(b"my own");
    let friend = channel_subscribe(ch, 0, OTHER, false);
    channel_emit(ch, ME, event);
    assert!(channel_poll(ch, friend, OTHER).is_some());
    space_ended(OTHER);
}

fn readers_own_their_queue() {
    use bus::*;
    use task::scheduler::take;
    let ch = channel_create(b"reply");
    let mine = channel_subscribe(ch, 0, ME, false);
    let event = EventData::new(77, 1, 2, 3, 4);
    channel_emit_to(ch, mine, event);
    assert!(channel_poll(ch, mine, OTHER).is_none() && !channel_has_events(ch, mine, OTHER));
    assert!(matches!(channel_register_waiter_and_block(ch, mine, OTHER, 9, 200), WaitStatus::Unavailable));
    channel_unsubscribe(ch, mine, OTHER);
    channel_destroy(ch, OTHER);
    space_ended(OTHER);
    assert_eq!(channel_poll(ch, mine, ME).unwrap().words, event.words);
    // Two readers, one leaves. The channel ends with the last one.
    let other = channel_subscribe(ch, 0, OTHER, false);
    channel_destroy(ch, ME);
    channel_emit(ch, ME, event);
    assert!(channel_poll(ch, other, OTHER).is_some());
    space_ended(OTHER);
    assert!(!channel_has_events(ch, other, OTHER));
    // Created, and gone with another reader before its creator reads.
    let late = channel_subscribe(ch, 0, ME, false);
    channel_emit(ch, OTHER, event);
    assert!(channel_poll(ch, late, ME).is_some());
    channel_destroy(ch, ME);
    assert!(take().is_empty());
}

// A window host does not wait on the bus. It is told of each event and still
// finds it in its queue.
fn window_host_is_told() {
    use bus::*;
    use syscall::windows::waits::take;
    let ch = channel_create(b"window-host");
    let host = channel_subscribe(ch, 0, ME, false);
    let event = EventData::new(77, 1, 2, 3, 4);
    channel_emit_to(ch, host, event);
    assert!(take().is_empty());
    channel_tells(ch, 500);
    let later = channel_subscribe(ch, 0, ME, false);
    channel_emit_to(ch, later, event);
    assert!(take().is_empty());
    channel_emit_to(ch, host, event);
    assert_eq!(take(), vec![500]);
    channel_emit(ch, ME, event);
    assert_eq!(take(), vec![500]);
    assert!(task::scheduler::take().is_empty());
    for _ in 0..3 {
        assert_eq!(channel_poll(ch, host, ME).unwrap().words, event.words);
    }
    assert!(!channel_has_events(ch, host, ME));
    channel_destroy(ch, ME);
    channel_emit(ch, ME, event);
    assert!(take().is_empty());
}

fn broadcast_fanout_timeouts_and_teardown() {
    use bus::*;
    use task::scheduler::take;
    let ch = channel_create(b"fan-out");
    let queue = channel_subscribe(ch, 42, ME, false);
    let mut listeners = Vec::new();
    for tid in 1..=97 {
        let sub = channel_subscribe(ch, 77, ME, false);
        listeners.push(sub);
        assert!(matches!(
            channel_register_waiter_and_block(ch, sub, ME, tid, 200),
            WaitStatus::Blocked
        ));
    }
    let register = |tid| {
        assert!(matches!(
            channel_register_waiter_and_block(ch, queue, ME, tid, 200),
            WaitStatus::Blocked
        ));
    };
    register(200);
    register(201);
    assert!(!channel_finish_wait(ch, queue, ME, 200));
    let event = EventData::new(77, 1, 2, 3, 4);
    channel_emit(ch, ME, event);
    assert_eq!(take(), (1..=97).collect::<Vec<_>>());
    assert!(!channel_has_events(ch, queue, ME));
    for sub in listeners {
        assert!(matches!(
            channel_register_waiter_and_block(ch, sub, ME, 300, 200),
            WaitStatus::Ready
        ));
        assert_eq!(channel_poll(ch, sub, ME).unwrap().words, event.words);
    }
    register(202);
    channel_emit_to(ch, queue, event);
    assert_eq!(take(), vec![201, 202]);
    assert!(channel_finish_wait(ch, queue, ME, 201));
    assert_eq!(channel_poll(ch, queue, ME).unwrap().words, event.words);
    assert!(!channel_finish_wait(ch, queue, ME, 202));

    register(203);
    channel_unsubscribe(ch, queue, ME);
    assert_eq!(take(), vec![203]);
    assert!(matches!(
        channel_register_waiter_and_block(ch, queue, ME, 203, 200),
        WaitStatus::Unavailable
    ));

    let remaining = channel_subscribe(ch, 0, ME, false);
    for tid in 204..=206 {
        channel_register_waiter_and_block(ch, remaining, ME, tid, 400);
    }
    channel_destroy(ch, ME);
    assert_eq!(take(), vec![204, 205, 206]);
    assert!(!channel_finish_wait(ch, remaining, ME, 204));
}
