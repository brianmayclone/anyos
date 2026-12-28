// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/usb_sockets.rs
#[path = "../../drivers/usb/route.rs"]
mod route;
#[path = "../../drivers/usb/roots/socket.rs"]
mod socket;
use route::{Route, Routes};
use socket::{Socket, Step};

const NOTHING: Step = Step { remove: false, attach: false };
const ATTACH: Step = Step { remove: false, attach: true };
const REMOVE: Step = Step { remove: true, attach: false };

#[test]
fn a_device_comes_and_goes() {
    let mut s = Socket::default();
    assert_eq!(s.see(false, false), NOTHING);
    assert_eq!(s.see(true, true), ATTACH);
    s.attached();
    assert_eq!(s.see(true, false), NOTHING);
    assert_eq!(s.see(false, true), REMOVE);
    assert_eq!(s.see(false, false), NOTHING);
}

#[test]
fn a_swap_between_two_looks_is_seen() {
    let mut s = Socket::default();
    s.see(true, true);
    s.attached();
    assert_eq!(s.see(true, true), Step { remove: true, attach: true });
}

#[test]
fn a_broken_device_gets_three_tries_until_it_is_plugged_again() {
    let mut s = Socket::default();
    for _ in 0..3 {
        assert_eq!(s.see(true, false), ATTACH);
    }
    assert_eq!(s.see(true, false), NOTHING);
    assert_eq!(s.see(true, true), ATTACH);
    for _ in 0..5 {
        s.see(true, false);
    }
    s.see(false, false);
    assert_eq!(s.see(true, false), ATTACH);
}

fn set_up(r: &mut Routes) -> u8 {
    let address = r.free(|_| false).unwrap();
    r.settle(address);
    address
}

#[test]
fn every_controller_has_its_devices() {
    let mut r = Routes::new();
    r.root(0);
    let a = set_up(&mut r);
    r.root(7);
    let b = set_up(&mut r);
    assert_eq!(r.of(a).unwrap().host, 0);
    assert_eq!(r.of(b).unwrap().host, 7);
    assert_eq!(r.of(99), None);
    assert_eq!(r.of(200), None);
    r.forget(a);
    assert_eq!(r.of(a), None);
}

#[test]
fn slow_devices_use_the_translator_of_the_nearest_fast_hub() {
    let mut r = Routes::new();
    r.root(1);
    let fast_hub = set_up(&mut r);
    assert!(r.behind(fast_hub, 3, true, false));
    let slow_hub = set_up(&mut r);
    assert_eq!(r.of(slow_hub), Some(Route { host: 1, hub: fast_hub, port: 3 }));
    // The keyboard at port 2 of the slow hub is still behind port 3.
    assert!(r.behind(slow_hub, 2, false, false));
    let keyboard = set_up(&mut r);
    assert_eq!(r.of(keyboard), Some(Route { host: 1, hub: fast_hub, port: 3 }));
    assert!(r.behind(fast_hub, 4, true, true));
    let stick = set_up(&mut r);
    assert_eq!(r.of(stick), Some(Route { host: 1, hub: 0, port: 0 }));
    // A slow hub directly at a slow controller needs none.
    r.root(0);
    let hub = set_up(&mut r);
    assert!(r.behind(hub, 1, false, false));
    assert_eq!(r.of(0), Some(Route { host: 0, hub: 0, port: 0 }));
    // A hub that is gone
    r.forget(hub);
    assert!(!r.behind(hub, 1, false, false));
    assert!(!r.behind(0, 1, false, false));
}

#[test]
fn addresses_never_run_out_when_devices_are_plugged_again() {
    let mut r = Routes::new();
    r.root(0);
    let stays = set_up(&mut r);
    let mut last = stays;
    for _ in 0..1000 {
        let a = set_up(&mut r);
        assert!((1..=127).contains(&a) && a != stays && a != last);
        r.forget(a);
        last = a;
    }
    // Not one that a device at another controller has
    assert_eq!(r.free(|a| a != 77), Some(77));
    assert_eq!(r.free(|_| true), None);
}
