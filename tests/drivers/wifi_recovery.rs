// SPDX-License-Identifier: MIT
//! Shared station callbacks only. No vendor firmware, air traffic or DHCP.
use super::{arch::hal::TICKS, wifi, Air, WifiSecurity, CANCELLED};
use std::sync::atomic::Ordering::Relaxed;

// Run in the existing management test because the kernel has one station.
pub(super) fn exercise(radio: &'static Air, beacon: &[u8], peer: [u8; 6]) {
    let id = || radio.0.load(Relaxed);
    let start = || wifi::join(b"net", WifiSecurity::Open, Some(peer), b"", false);
    let finish = |generation| {
        wifi::associated(generation, peer);
        wifi::port_authorized(generation, peer, WifiSecurity::Open);
    };
    let retry = |old| {
        assert!(start());
        assert_ne!(id(), old);
        finish(old);
        assert!(matches!(
            wifi::get_state(),
            wifi::WifiState::Associating { .. }
        ));
        finish(id());
        wifi::link_down(old);
        assert!(wifi::is_connected());
    };

    // The preceding attempt was cancelled during association.
    assert_eq!(CANCELLED.load(Relaxed), id());
    retry(id());
    wifi::link_down(id());
    assert!(!wifi::is_connected());
    retry(id());
    wifi::disconnect();

    // A late authorization at the deadline must expire the old request.
    TICKS.store(u32::MAX - 100, Relaxed);
    assert!(start());
    wifi::associated(id(), peer);
    TICKS.fetch_add(29_999, Relaxed);
    assert!(matches!(
        wifi::get_state(),
        wifi::WifiState::Authenticating { .. }
    ));
    TICKS.fetch_add(1, Relaxed);
    wifi::port_authorized(id(), peer, WifiSecurity::Open);
    assert_eq!(CANCELLED.load(Relaxed), id());
    assert_eq!(wifi::refusal(), wifi::Refusal::Interrupted);
    assert!(!wifi::is_connected());
    retry(id());

    // Simulate a driver restart. Old scan results and callbacks must not
    // restore the previous link. A fresh scan and explicit join are needed.
    let old = id();
    wifi::detach(radio);
    assert!(!wifi::is_connected());
    assert!(wifi::attach(radio));
    finish(old);
    assert!(!start());
    assert!(wifi::start_scan());
    let timed_out = id();
    TICKS.fetch_add(15_000, Relaxed);
    wifi::complete_scan(timed_out);
    assert_eq!(CANCELLED.load(Relaxed), timed_out);
    assert!(wifi::start_scan());
    wifi::report_bss(timed_out, beacon, -40, 6);
    wifi::complete_scan(timed_out);
    assert!(wifi::get_scan_results().is_empty());
    wifi::report_bss(id(), beacon, -40, 6);
    wifi::complete_scan(id());
    retry(old);
    wifi::detach(radio);
}
