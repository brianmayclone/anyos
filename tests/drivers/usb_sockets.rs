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
    assert_eq!(s.see(false, false, 0), NOTHING);
    assert_eq!(s.see(true, true, 0), ATTACH);
    s.attached();
    assert_eq!(s.see(true, false, 0), NOTHING);
    assert_eq!(s.see(false, true, 0), REMOVE);
    assert_eq!(s.see(false, false, 0), NOTHING);
}

#[test]
fn a_swap_between_two_looks_is_seen() {
    let mut s = Socket::default();
    s.see(true, true, 0);
    s.attached();
    assert_eq!(s.see(true, true, 0), Step { remove: true, attach: true });
}

#[test]
fn a_broken_device_gets_three_tries_until_it_is_plugged_again() {
    let mut s = Socket::default();
    for _ in 0..3 {
        assert_eq!(s.see(true, false, 0), ATTACH);
    }
    assert_eq!(s.see(true, false, 0), NOTHING);
    assert_eq!(s.see(true, true, 0), ATTACH);
    for _ in 0..5 {
        s.see(true, false, 0);
    }
    s.see(false, false, 0);
    assert_eq!(s.see(true, false, 0), ATTACH);
}

#[test]
fn the_last_attempt_does_without_the_first_question() {
    let mut s = Socket::default();
    let ways = [0; 3].map(|_| {
        assert!(s.see(true, false, 0).attach);
        s.greets()
    });
    assert_eq!(ways, [true, true, false]);
    s.see(true, true, 0);
    assert!(s.greets());
}

#[test]
fn a_socket_that_does_not_get_ready_is_asked_less_often_but_never_given_up() {
    let mut s = Socket::default();
    for now in [0, 50, 100] {
        assert_eq!(s.see(true, false, now), ATTACH);
        s.not_ready();
    }
    for round in 0..100 {
        let last = 100 + round * 5000;
        assert_eq!(s.see(true, false, last + 4999), NOTHING);
        assert_eq!(s.see(true, false, last + 5000), ATTACH);
        s.not_ready();
    }
    // Then the device is ready, and has its three attempts.
    let mut now = 1_000_000;
    for _ in 0..3 {
        assert_eq!(s.see(true, false, now), ATTACH);
        now += 5000;
    }
    assert_eq!(s.see(true, false, now), NOTHING);
    // One that is plugged in again does not have to wait.
    assert_eq!(s.see(true, true, now), ATTACH);
    s.not_ready();
    assert_eq!(s.see(true, false, now + 1), ATTACH);
}

#[test]
fn the_pause_survives_the_clock_starting_over() {
    let mut s = Socket::default();
    for _ in 0..3 {
        s.see(true, false, u32::MAX - 10);
        s.not_ready();
    }
    assert_eq!(s.see(true, false, 100), NOTHING);
    assert_eq!(s.see(true, false, 5000), ATTACH);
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
