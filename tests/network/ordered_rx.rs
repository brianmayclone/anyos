//! Run the kernel dispatcher with a synchronous recursive poll and a competing CPU.
extern crate alloc;

use std::sync::{Barrier, Mutex, OnceLock};

static IN: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
static SEEN: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static DISPATCH_STARTED: OnceLock<Barrier> = OnceLock::new();
static CONTROL_STARTED: OnceLock<Barrier> = OnceLock::new();
static ENDED: std::sync::LazyLock<Barrier> = std::sync::LazyLock::new(|| Barrier::new(2));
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
        }
    }
}

mod task {
    pub mod scheduler {
        thread_local!(pub static TID: std::cell::Cell<u32> = const { std::cell::Cell::new(1) });
        pub fn current_tid() -> u32 {
            TID.get()
        }
    }
}

mod drivers {
    pub mod network {
        pub fn refresh_primary_identity() {}
        pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) {
            out.append(&mut crate::IN.lock().unwrap());
        }
        pub fn poll_others(_: impl FnMut([u8; 6], &mut Vec<Vec<u8>>)) {}
    }
}

#[path = "../../kernel/src/net/primary_rx.rs"]
mod primary_rx;

mod ethernet {
    use super::{primary_rx::poll_primary_rx, IN, SEEN};

    pub fn handle_frame_at(frame: &[u8], at: Option<[u8; 6]>) {
        assert_eq!(at, None);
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
}
