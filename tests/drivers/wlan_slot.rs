// SPDX-License-Identifier: MIT
//! Model the single data slot and a busy network receive path.
use std::boxed::Box;
use std::sync::Mutex;

struct Card([u8; 6]);

#[path = "../../drivers/network/wlan/slot.rs"]
mod slot;

const NAME: &str = "Wireless LAN";

#[derive(Default)]
struct State {
    name: Option<&'static str>,
    mac: Option<[u8; 6]>,
    primary: bool,
    disabled: bool,
    busy_until: u64,
    now: u64,
    switches: usize,
    removals: usize,
}

static STATE: Mutex<State> = Mutex::new(State {
    name: None,
    mac: None,
    primary: false,
    disabled: false,
    busy_until: 0,
    now: 0,
    switches: 0,
    removals: 0,
});

fn microseconds() -> u64 {
    STATE.lock().unwrap().now
}
fn pause(ticks: u32) {
    assert!(matches!(ticks, 1 | 10));
    let mut s = STATE.lock().unwrap();
    s.now += 100_000;
    assert!(s.now <= 1_500_000);
}

mod net {
    pub fn physical_wifi() -> bool {
        super::STATE.lock().unwrap().primary
    }
}

mod network {
    use super::*;
    pub struct Driver(&'static str, bool);
    impl Driver {
        pub fn is_enabled(&self) -> bool {
            !self.1
        }
        pub fn name(&self) -> &str {
            self.0
        }
    }
    pub fn with_wifi<R>(f: impl FnOnce(&mut Driver) -> R) -> Option<R> {
        let s = STATE.lock().unwrap();
        s.name.map(|name| f(&mut Driver(name, s.disabled)))
    }
    pub fn select_wifi_primary(wifi: bool) -> bool {
        assert!(!wifi);
        let mut s = STATE.lock().unwrap();
        s.switches += 1;
        if s.now < s.busy_until {
            return false;
        }
        s.primary = false;
        true
    }
    pub fn register(name: &'static str) -> bool {
        let mut s = STATE.lock().unwrap();
        if s.name.is_some() {
            return false;
        }
        s.name = Some(name);
        true
    }
    pub fn try_register_wifi(card: Box<Card>) -> bool {
        let mut s = STATE.lock().unwrap();
        assert!(s.disabled);
        assert!(s.name.is_none(), "tried to replace an occupied slot");
        s.name = Some(NAME);
        s.mac = Some(card.0);
        true
    }
    pub fn unregister_wifi(name: &str) {
        let mut s = STATE.lock().unwrap();
        s.removals += 1;
        if !s.primary && s.name == Some(name) {
            s.name = None;
            s.mac = None;
        }
    }
}

#[test]
fn release_only_the_owned_wlan_slot() {
    *STATE.lock().unwrap() = State {
        name: Some(NAME),
        primary: true,
        disabled: true,
        ..State::default()
    };
    slot::release();
    {
        let mut s = STATE.lock().unwrap();
        assert_eq!(s.name, Some(NAME), "disabled adapter disappeared");
        assert!(!s.primary);
        assert_eq!(s.removals, 0);
        // Settings can now find the adapter and enable it before a join.
        s.disabled = false;
    }
    slot::release();
    assert!(network::register(NAME));
    STATE.lock().unwrap().disabled = true;
    // Rest ends the worker. Wake starts a new one without a join.
    slot::handover();
    let mac = [2, 0, 0, 0, 0, 1];
    slot::restore_disabled(mac);
    slot::restore_disabled(mac);
    {
        let s = STATE.lock().unwrap();
        assert_eq!(s.mac, Some(mac), "disabled card missing after wake");
        assert!(s.disabled && !s.primary && s.name == Some(NAME));
    }
    slot::handover();
    assert!(network::register("Other"));
    slot::restore_disabled(mac);
    assert_eq!(STATE.lock().unwrap().name, Some("Other"));
    network::unregister_wifi("Other");
    let replacement = [2, 0, 0, 0, 0, 2];
    slot::restore_disabled(replacement);
    {
        let mut s = STATE.lock().unwrap();
        assert_eq!(s.mac, Some(replacement));
        assert!(s.disabled && !s.primary);
        s.disabled = false;
    }
    slot::release();
    assert!(network::register(NAME));

    // STOP after a normal cleanup timed out. No second join by this worker.
    *STATE.lock().unwrap() = State {
        name: Some(NAME),
        primary: true,
        busy_until: 1_200_000,
        ..State::default()
    };
    slot::release();
    assert_eq!(microseconds(), 500_000);
    assert!(!network::register("Other"));
    slot::handover();
    assert!(
        network::register("Other"),
        "successor rejected after worker exit"
    );
    assert_eq!(microseconds(), 1_200_000);
    {
        let mut s = STATE.lock().unwrap();
        assert_eq!(s.removals, 1);
        assert!(!s.primary);
        s.primary = true;
        s.switches = 0;
        s.removals = 0;
    }
    slot::handover();
    assert_eq!(STATE.lock().unwrap().name, Some("Other"));
    slot::release();
    {
        let s = STATE.lock().unwrap();
        assert!(s.primary, "switched a foreign WLAN interface");
        assert_eq!((s.switches, s.removals), (0, 0));
    }
    *STATE.lock().unwrap() = State {
        name: Some(NAME),
        primary: true,
        busy_until: 600_000,
        ..State::default()
    };
    slot::release();
    {
        let mut s = STATE.lock().unwrap();
        assert_eq!(s.now, 500_000);
        assert!(s.primary && s.name == Some(NAME));
        s.busy_until = 0;
    }
    slot::release();
    slot::release();
    {
        let s = STATE.lock().unwrap();
        assert!(s.name.is_none() && !s.primary);
        assert_eq!(s.removals, 1);
    }
    *STATE.lock().unwrap() = State {
        name: Some(NAME),
        ..State::default()
    };
    slot::release();
    let s = STATE.lock().unwrap();
    assert!(s.name.is_none());
    assert_eq!((s.switches, s.removals), (0, 1));
}
