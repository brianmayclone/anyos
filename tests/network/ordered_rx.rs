//! Run the kernel dispatcher with a synchronous recursive poll and a competing CPU.
extern crate alloc;

use std::sync::{Barrier, Mutex, OnceLock};

static IN: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
static SEEN: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static DISPATCH_STARTED: OnceLock<Barrier> = OnceLock::new();
static CONTROL_STARTED: OnceLock<Barrier> = OnceLock::new();
static ENDED: std::sync::LazyLock<Barrier> = std::sync::LazyLock::new(|| Barrier::new(2));
/// Somebody else uses the adapter.
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ASKED: std::sync::LazyLock<Barrier> = std::sync::LazyLock::new(|| Barrier::new(2));
static NUMBERS: Mutex<Vec<u16>> = Mutex::new(Vec::new());
const STREAM: u16 = 20_000;
static CONTROL_RELEASE: OnceLock<Barrier> = OnceLock::new();

mod sync {
    pub mod spinlock {
        use std::sync::{Mutex, MutexGuard};
        pub struct Spinlock<T>(Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(Mutex::new(value))
            }
            pub fn lock(&self) -> MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
            pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
                self.0.try_lock().ok()
            }
            pub fn is_locked(&self) -> bool {
                self.try_lock().is_none()
            }
        }
    }
}

mod task {
    pub mod scheduler {
        thread_local!(pub static TID: std::cell::Cell<u32> = const { std::cell::Cell::new(1) });
        pub fn current_tid() -> u32 {
            TID.get()
        }
        pub static WOKEN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
        pub fn try_wake_thread(tid: u32) -> bool {
            WOKEN.lock().unwrap().push(tid);
            true
        }
        pub fn deferred_wake(_: u32) {}
        pub static UNTIL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        pub fn prepare_to_block_until(until: u32) {
            UNTIL.store(until, std::sync::atomic::Ordering::SeqCst);
            ASLEEP.set(true);
        }
        pub fn schedule() {}
        thread_local!(pub static ASLEEP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    }
}

mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            1000
        }
        pub fn interrupts_enabled() -> bool {
            true
        }
    }
}

mod drivers {
    pub mod network {
        pub fn refresh_primary_identity() {}
        pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) -> bool {
            if crate::BUSY.load(std::sync::atomic::Ordering::SeqCst) {
                return false;
            }
            out.append(&mut crate::IN.lock().unwrap());
            if crate::SLOW.swap(false, std::sync::atomic::Ordering::SeqCst) {
                // The adapter takes long, after it was asked for its frames.
                crate::ASKED.wait();
                crate::ASKED.wait();
            }
            true
        }
        pub fn poll_others(_: impl FnMut([u8; 6], &mut Vec<Vec<u8>>)) -> bool {
            true
        }
    }
}

#[path = "../../kernel/src/net/primary_rx.rs"]
mod primary_rx;

mod ethernet {
    use super::{primary_rx::poll_primary_rx, IN, SEEN};

    pub fn handle_frame_at(frame: &[u8], at: Option<[u8; 6]>) {
        assert_eq!(at, None);
        if frame[0] == 11 {
            // Another CPU fetches the next frame before this one is done.
            let n = u16::from_le_bytes([frame[1], frame[2]]);
            super::NUMBERS.lock().unwrap().push(n);
            if n + 1 < super::STREAM {
                IN.lock().unwrap().push([&[11], &(n + 1).to_le_bytes()[..]].concat());
                poll_primary_rx();
            }
            return;
        }
        SEEN.lock().unwrap().push(frame[0]);
        if frame[0] == 1 {
            assert!(!super::primary_rx::switch_idle(|| true));
            IN.lock().unwrap().push(vec![3]);
            std::thread::spawn(poll_primary_rx).join().unwrap();
            assert_eq!(*SEEN.lock().unwrap(), [1]);
            // ARP resolution must progress even during synchronous delivery.
            let mut arp = vec![0; 14];
            arp[0] = 4;
            arp[12..].copy_from_slice(&[0x08, 0x06]);
            IN.lock().unwrap().extend([arp, vec![5]]);
            poll_primary_rx();
            assert_eq!(*SEEN.lock().unwrap(), [1, 4]);
        } else if frame[0] == 7 {
            super::DISPATCH_STARTED.get().unwrap().wait();
            super::CONTROL_STARTED.get().unwrap().wait();
        } else if frame[0] == 9 {
            // Ended from outside: nothing after this line runs any more.
            super::ENDED.wait();
            loop {
                std::thread::park();
            }
        } else if frame[0] == 8 {
            super::CONTROL_STARTED.get().unwrap().wait();
            super::CONTROL_RELEASE.get().unwrap().wait();
        }
    }
}

#[test]
fn polling_reentry_and_concurrent_handoff() {
    IN.lock().unwrap().extend([vec![1], vec![2]]);
    primary_rx::poll_primary_rx();
    assert_eq!(*SEEN.lock().unwrap(), [1, 4, 2, 3, 5]);
    IN.lock().unwrap().push(vec![6]);
    primary_rx::poll_primary_rx();
    assert_eq!(*SEEN.lock().unwrap(), [1, 4, 2, 3, 5, 6]);
    assert!(primary_rx::switch_idle(|| true));

    // A second CPU may still be handling a nested ARP after the main
    // dispatcher has drained its queue. It must finish before link selection.
    DISPATCH_STARTED.set(Barrier::new(2)).unwrap();
    CONTROL_STARTED.set(Barrier::new(2)).unwrap();
    CONTROL_RELEASE.set(Barrier::new(2)).unwrap();
    IN.lock().unwrap().push(vec![7]);
    let main = std::thread::spawn(primary_rx::poll_primary_rx);
    DISPATCH_STARTED.get().unwrap().wait();
    let mut arp = vec![0; 14];
    arp[0] = 8;
    arp[12..].copy_from_slice(&[0x08, 0x06]);
    IN.lock().unwrap().push(arp);
    let nested = std::thread::spawn(primary_rx::poll_primary_rx);
    main.join().unwrap();
    assert!(!primary_rx::switch_idle(|| true));
    CONTROL_RELEASE.get().unwrap().wait();
    nested.join().unwrap();
    assert!(primary_rx::switch_idle(|| true));

    // A program is ended while it delivers. The next frames wait until the
    // worker takes the role back, then they arrive without a further one.
    SEEN.lock().unwrap().clear();
    let end_while_delivering = |tid: u32, frame: Vec<u8>| {
        IN.lock().unwrap().push(frame);
        std::thread::spawn(move || {
            task::scheduler::TID.set(tid);
            primary_rx::poll_primary_rx();
        });
        ENDED.wait();
    };
    end_while_delivering(70, vec![9]);
    let mut arp = vec![0; 14];
    arp[0] = 9;
    arp[12..].copy_from_slice(&[0x08, 0x06]);
    end_while_delivering(71, arp);
    IN.lock().unwrap().push(vec![10]);
    primary_rx::poll_primary_rx();
    assert_eq!(primary_rx::recover(|_| false), 0);
    primary_rx::poll_primary_rx();
    assert_eq!(*SEEN.lock().unwrap(), [9, 9]);
    assert_eq!(primary_rx::recover(|tid| tid == 70 || tid == 71), 2);
    assert!(primary_rx::poll_primary_rx());
    assert_eq!(*SEEN.lock().unwrap(), [9, 9, 10]);
    assert!(primary_rx::switch_idle(|| true));
    assert_eq!(primary_rx::recover(|_| true), 0);

    // Frames come faster than they are delivered. Whoever polls, perhaps an
    // interrupt, is let go, and the worker goes on in the same order.
    let begin = || {
        NUMBERS.lock().unwrap().clear();
        IN.lock().unwrap().push(vec![11, 0, 0]);
        assert!(primary_rx::poll_primary_rx());
        NUMBERS.lock().unwrap().len()
    };
    assert_eq!(begin(), STREAM as usize, "there is no worker yet");
    task::scheduler::TID.set(90);
    primary_rx::become_worker();
    task::scheduler::TID.set(1);
    let first = begin();
    assert!(first <= 256, "held up for {first} frames");
    assert_eq!(*task::scheduler::WOKEN.lock().unwrap(), [90]);
    // An interrupt meanwhile only fetches, also on top of the worker.
    task::scheduler::TID.set(90);
    IN.lock().unwrap().push(vec![12]);
    assert!(primary_rx::poll_primary_rx());
    assert_eq!(NUMBERS.lock().unwrap().len(), first);
    assert!(!primary_rx::switch_idle(|| true));
    let mut turns = 0;
    loop {
        primary_rx::rest(0);
        if task::scheduler::ASLEEP.take() {
            break;
        }
        assert!(primary_rx::poll_as_worker());
        assert_eq!(primary_rx::recover(|tid| tid != 90), 0);
        turns += 1;
    }
    assert!(turns > 1, "the worker has other work, too");
    assert!(NUMBERS.lock().unwrap().iter().copied().eq(0..STREAM), "each once and in order");
    assert_eq!(SEEN.lock().unwrap().last(), Some(&12));
    assert!(primary_rx::switch_idle(|| true));
    assert!(!primary_rx::poll_as_worker());

    // An adapter that takes long only holds up the one who asks it. A frame
    // that somebody else came for meanwhile still arrives, without a further
    // look at the adapter.
    SEEN.lock().unwrap().clear();
    SLOW.store(true, std::sync::atomic::Ordering::SeqCst);
    let slow = std::thread::spawn(primary_rx::poll_primary_rx);
    ASKED.wait();
    IN.lock().unwrap().push(vec![13]);
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send((primary_rx::poll_primary_rx(), primary_rx::state())));
    let other = wait.recv_timeout(std::time::Duration::from_secs(5));
    ASKED.wait();
    assert_eq!(other, Ok((false, (false, 0))), "the second CPU waits for the adapter");
    assert!(slow.join().unwrap());
    assert_eq!(*SEEN.lock().unwrap(), [13]);
    assert!(primary_rx::switch_idle(|| true));

    // While somebody else uses the adapter, nobody waits for it. The worker is
    // woken once and looks again soon instead of late.
    use std::sync::atomic::Ordering::SeqCst;
    let rests = || {
        primary_rx::rest(5000);
        assert!(task::scheduler::ASLEEP.take());
        task::scheduler::UNTIL.load(SeqCst)
    };
    assert_eq!(rests(), 5000);
    task::scheduler::WOKEN.lock().unwrap().clear();
    BUSY.store(true, SeqCst);
    IN.lock().unwrap().push(vec![14]);
    assert!(!primary_rx::poll_primary_rx() && !primary_rx::poll_primary_rx());
    assert_eq!(*task::scheduler::WOKEN.lock().unwrap(), [90]);
    assert!(!primary_rx::poll_as_worker());
    assert_eq!(rests(), 1001);
    BUSY.store(false, SeqCst);
    assert!(primary_rx::poll_as_worker());
    assert_eq!(SEEN.lock().unwrap().last(), Some(&14));
    assert_eq!(rests(), 5000);

    // Many at once: when all have left and the worker rests, nothing is left
    // at the adapter, and the frames of each came in order.
    for _ in 0..20 {
        SEEN.lock().unwrap().clear();
        std::thread::scope(|scope| {
            for who in 0..4 {
                scope.spawn(move || {
                    task::scheduler::TID.set(100 + who as u32);
                    for n in 0..50 {
                        IN.lock().unwrap().push(vec![20 + who * 50 + n]);
                        primary_rx::poll_primary_rx();
                    }
                });
            }
        });
        task::scheduler::TID.set(90);
        while {
            primary_rx::rest(0);
            !task::scheduler::ASLEEP.take()
        } {
            primary_rx::poll_as_worker();
        }
        assert!(IN.lock().unwrap().is_empty());
        let seen = SEEN.lock().unwrap();
        assert_eq!(seen.len(), 200);
        for who in 0..4 {
            let own = seen.iter().copied().filter(|n| (n - 20) / 50 == who);
            assert!(own.eq((0..50).map(|n| 20 + who * 50 + n)));
        }
    }
}
