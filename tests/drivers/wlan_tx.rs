// SPDX-License-Identifier: MIT
//! Exercise worker-side packet selection with synchronous send callbacks.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::vec::Vec;

#[path = "../../drivers/network/wlan/tx.rs"]
mod tx;

const IN_FLIGHT: u32 = 64;
const ID: u64 = 17;
static PENDING: AtomicU32 = AtomicU32::new(0);
static FAILED: AtomicU32 = AtomicU32::new(0);
static LAST: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static LOST: AtomicBool = AtomicBool::new(false);

struct Queue {
    active: Option<u64>,
    online: bool,
    tx: VecDeque<Vec<u8>>,
}

struct Lock(Mutex<Queue>);
impl Lock {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.0.try_lock().expect("radio held during send")
    }
}

static RADIO: (Lock,) = (Lock(Mutex::new(Queue {
    active: Some(ID),
    online: true,
    tx: VecDeque::new(),
})),);

unsafe fn wlan_send(p: *const u8, n: u32, cookie: u32) -> i32 {
    let mut q = RADIO.0.lock();
    assert_eq!(n, 1);
    assert_ne!(cookie, 0);
    LAST.store(cookie, Relaxed);
    match unsafe { *p } {
        1 => LOST.store(true, Relaxed),
        2 => STOP.store(true, Relaxed),
        3 => q.active = Some(ID + 1),
        4 => return -1,
        5 => (),
        _ => panic!("unexpected send"),
    }
    0
}

#[test]
fn interrupt_transmit_batch() {
    assert_eq!(tx::next_cookie(0), 1);
    assert_eq!(tx::next_cookie(u32::MAX - 1), u32::MAX);
    assert_eq!(tx::next_cookie(u32::MAX), 1);
    tx::begin();
    assert!(tx::send(&[5]));
    let old = LAST.load(Relaxed);
    tx::begin();
    assert!(tx::send(&[5]));
    let current = LAST.load(Relaxed);
    tx::host_sent(old, false);
    assert_eq!(PENDING.load(Relaxed), 1, "late failure consumed new credit");
    assert_eq!(FAILED.load(Relaxed), 0);
    tx::host_sent(0, false);
    assert_eq!(PENDING.load(Relaxed), 1);
    tx::host_sent(current, false);
    assert_eq!(PENDING.load(Relaxed), 0);
    tx::host_sent(current, true);
    assert_eq!(FAILED.load(Relaxed), 1, "empty success cleared failure");
    assert!(tx::send(&[5]));
    tx::host_sent(old, true);
    assert_eq!(PENDING.load(Relaxed), 1);
    assert_eq!(FAILED.load(Relaxed), 1, "late success cleared new failure");
    tx::host_sent(current, true);
    assert_eq!(PENDING.load(Relaxed), 0);
    assert_eq!(FAILED.load(Relaxed), 0);
    tx::host_sent(current, false);
    assert_eq!(FAILED.load(Relaxed), 0, "empty failure changed streak");
    assert_eq!(PENDING.load(Relaxed), 0);
    for action in 1..=3 {
        RADIO.0.lock().tx = VecDeque::from([vec![action], vec![5]]);
        assert!(tx::send(&tx::next(ID).unwrap()));
        assert!(tx::next(ID).is_none(), "continued after callback {action}");
        assert_eq!(RADIO.0.lock().tx, [vec![5]]);
        if action != 3 {
            assert!(!tx::send(&[99]));
            assert!(LOST.load(Relaxed) || STOP.load(Relaxed));
        }
        assert_eq!(PENDING.swap(0, Relaxed), 1);
        LOST.store(false, Relaxed);
        STOP.store(false, Relaxed);
        RADIO.0.lock().active = Some(ID);
    }
    RADIO.0.lock().active = None;
    assert!(tx::next(ID).is_none());
    RADIO.0.lock().active = Some(ID);
    RADIO.0.lock().online = false;
    assert!(tx::next(ID).is_none());
    RADIO.0.lock().online = true;
    assert!(!tx::send(&[4]));
    assert_eq!(PENDING.load(Relaxed), 0);
    assert_eq!(FAILED.load(Relaxed), 1);
    PENDING.store(IN_FLIGHT, Relaxed);
    assert!(tx::next(ID).is_none());
    PENDING.store(IN_FLIGHT - 1, Relaxed);
    assert!(tx::send(&tx::next(ID).unwrap()));
    assert_eq!(PENDING.load(Relaxed), IN_FLIGHT);
    assert!(RADIO.0.lock().tx.is_empty());
}
