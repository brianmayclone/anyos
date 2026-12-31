// SPDX-License-Identifier: MIT
//! Host test for the single shared WLAN station.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

static STOP: AtomicBool = AtomicBool::new(false);
static LOST: AtomicBool = AtomicBool::new(false);

#[path = "../../drivers/network/wlan/transition.rs"]
mod transition;

const ID: u64 = 41;
const PEER: [u8; 6] = [2, 0, 0, 0, 0, 7];
const AID: u16 = 37;

struct Station {
    active: Option<u64>,
    online: bool,
}

struct Lock(Mutex<Station>);

impl Lock {
    fn lock(&self) -> MutexGuard<'_, Station> {
        self.0.try_lock().expect("station lock already held")
    }
}

static RADIO: (Lock,) = (Lock(Mutex::new(Station {
    active: None,
    online: false,
})),);

#[derive(Default)]
struct Probe {
    signal: Option<&'static AtomicBool>,
    result: i32,
    after: Option<u64>,
    calls: Vec<&'static str>,
    published: Vec<(u64, [u8; 6])>,
}

static PROBE: Mutex<Probe> = Mutex::new(Probe {
    signal: None,
    result: 0,
    after: None,
    calls: Vec::new(),
    published: Vec::new(),
});

fn callback(action: &'static str) -> i32 {
    let mut station = RADIO.0.lock();
    assert_eq!(station.active, Some(ID));
    assert!(!station.online);
    let mut probe = PROBE.lock().unwrap();
    assert!(probe.published.is_empty());
    probe.calls.push(action);
    if let Some(signal) = probe.signal {
        signal.store(true, Relaxed);
    }
    station.active = probe.after;
    probe.result
}

struct Bss([u8; 6]);

unsafe fn wlan_join(target: *const Bss) -> i32 {
    assert_eq!(unsafe { (*target).0 }, PEER);
    callback("join")
}

fn send(frame: &[u8]) -> bool {
    assert_eq!(frame, [1, 2]);
    callback("send") == 0
}

unsafe fn wlan_associated(aid: u16) -> i32 {
    assert_eq!(aid, AID);
    callback("associate")
}

unsafe fn wlan_authorized() -> i32 {
    callback("authorize")
}

mod wifi {
    pub fn associated(id: u64, peer: [u8; 6]) {
        super::PROBE.lock().unwrap().published.push((id, peer));
    }
}

fn run(action: &str) -> transition::Step {
    match action {
        "join" => transition::join(ID, &Bss(PEER)),
        "send" => transition::request(ID, &[1, 2]),
        "authorize" => transition::authorize(ID),
        "associate" => transition::associate(ID, PEER, AID),
        _ => unreachable!(),
    }
}

static CLOCK: Mutex<u64> = Mutex::new(0);
static ACCEPT_AT: Mutex<u64> = Mutex::new(0);
static CANCEL_IN_SELECT: AtomicBool = AtomicBool::new(false);
static CANCEL_IN_POLL: AtomicBool = AtomicBool::new(false);

fn microseconds() -> u64 {
    *CLOCK.lock().unwrap()
}

fn pause(ticks: u32) {
    assert_eq!(ticks, 1);
    let mut time = CLOCK.lock().unwrap();
    *time += 100_000;
    assert!(*time <= 500_000);
}

unsafe fn wlan_poll() {
    if CANCEL_IN_POLL.swap(false, Relaxed) {
        LOST.store(true, Relaxed);
    }
}

mod network {
    use super::*;
    pub fn select_wifi_primary(wifi: bool) -> bool {
        assert!(wifi);
        let mut station = RADIO.0.lock();
        assert_eq!(station.active, Some(ID));
        assert!(station.online);
        if CANCEL_IN_SELECT.swap(false, Relaxed) {
            station.active = Some(ID + 1);
        }
        microseconds() >= *ACCEPT_AT.lock().unwrap()
    }
}

#[test]
fn publish_only_after_acceptance_for_the_same_station() {
    use transition::Step::{Accepted, Cancelled, Refused};

    let current = Some(ID);
    let replacement = Some(ID + 1);
    for action in ["join", "send", "associate", "authorize"] {
        let authorize = action == "authorize";
        for (before, after, result, expected) in [
            (None, None, 0, Cancelled),
            (replacement, replacement, 0, Cancelled),
            (current, None, 0, Cancelled),
            (current, replacement, 0, Cancelled),
            (current, None, -16, Cancelled),
            (current, replacement, -16, Cancelled),
            (current, current, -16, Refused),
            (current, current, 0, Accepted),
        ] {
            *RADIO.0.lock() = Station {
                active: before,
                online: false,
            };
            *PROBE.lock().unwrap() = Probe {
                result,
                after,
                ..Probe::default()
            };
            let step = run(action);
            assert_eq!(
                step, expected,
                "action={action}, before={before:?}, after={after:?}"
            );
            let station = RADIO.0.lock();
            assert_eq!(station.active, after);
            assert_eq!(station.online, authorize && step == Accepted);
            let probe = PROBE.lock().unwrap();
            if before == current {
                assert_eq!(probe.calls, [action]);
            } else {
                assert!(probe.calls.is_empty());
            }
            if action == "associate" && step == Accepted {
                assert_eq!(probe.published, [(ID, PEER)]);
            } else {
                assert!(probe.published.is_empty());
            }
        }

        for signal in [&STOP, &LOST] {
            for before in [false, true] {
                *RADIO.0.lock() = Station {
                    active: current,
                    online: false,
                };
                signal.store(before, Relaxed);
                *PROBE.lock().unwrap() = Probe {
                    after: current,
                    signal: Some(signal),
                    ..Probe::default()
                };
                assert_eq!(run(action), Cancelled, "ignored worker signal in {action}");
                assert!(signal.swap(false, Relaxed));
                assert!(!RADIO.0.lock().online);
                let probe = PROBE.lock().unwrap();
                assert!(probe.published.is_empty());
                assert_eq!(probe.calls.len(), usize::from(!before));
            }
        }
    }

    // A successful driver authorization still needs network acceptance.
    for (accept_at, cancel_select, cancel_poll, expected, elapsed) in [
        (600_000, false, false, Refused, 500_000),
        (0, false, false, Accepted, 0),
        (200_000, false, false, Accepted, 200_000),
        (500_000, false, false, Accepted, 500_000),
        (0, true, false, Cancelled, 0),
        (200_000, false, true, Cancelled, 100_000),
    ] {
        *RADIO.0.lock() = Station {
            active: current,
            online: true,
        };
        *CLOCK.lock().unwrap() = 0;
        *ACCEPT_AT.lock().unwrap() = accept_at;
        CANCEL_IN_SELECT.store(cancel_select, Relaxed);
        CANCEL_IN_POLL.store(cancel_poll, Relaxed);
        assert_eq!(
            transition::select(ID),
            expected,
            "network selection mismatch"
        );
        assert_eq!(microseconds(), elapsed);
        assert_eq!(LOST.swap(false, Relaxed), cancel_poll);
    }
}
