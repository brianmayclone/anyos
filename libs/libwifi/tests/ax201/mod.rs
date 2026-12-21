// SPDX-License-Identifier: MIT
//! Real AX201 station adapter against published libwifi offline fixtures.
#[path = "../../../../drivers/network/iwl_wifi/softmac.rs"]
mod softmac;
use super::wifi::{open_station::Event, BssInfo};
use libwifi::{wpa_core::EntropyError, Beacon, WifiSecurity};
use softmac::Session;
const LOCAL: [u8; 6] = [2, 0xca, 0x11, 0xab, 0x1e, 1];
const AP: [u8; 6] = [6, 0xde, 0xca, 0xfb, 0xad, 2];

fn hex(key: &str) -> &'static str {
    include_str!("../../src/station-vectors.txt")
        .lines()
        .filter_map(|s| s.split_once(' '))
        .find(|(k, _)| *k == key)
        .unwrap()
        .1
}
fn fixture(key: &str) -> Vec<u8> {
    let s = hex(key);
    (0..s.len())
        .step_by(2)
        .map(|p| u8::from_str_radix(&s[p..p + 2], 16).unwrap())
        .collect()
}
fn entropy(dst: &mut [u8; 32]) -> Result<(), EntropyError> {
    dst.copy_from_slice(&fixture("snonce"));
    Ok(())
}
fn target() -> BssInfo {
    let mut ssid = [0; 32];
    ssid[..4].copy_from_slice(b"IEEE");
    BssInfo {
        ssid,
        ssid_len: 4,
        rssi: -42,
        security: WifiSecurity::Wpa2Personal,
        bssid: AP,
        channel: 6,
    }
}
fn ies() -> Vec<u8> {
    let mut bytes = b"\x00\x04IEEE".to_vec();
    bytes.extend(fixture("ccmp_ie"));
    bytes
}
fn reply(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut f = vec![0; 24];
    f[0] = kind;
    f[4..10].copy_from_slice(&LOCAL);
    f[10..16].copy_from_slice(&AP);
    f[16..22].copy_from_slice(&AP);
    if kind == 8 {
        f[1] = 2;
        f.extend([0xaa, 0xaa, 3, 0, 0, 0, 0x88, 0x8e])
    }
    f.extend(body);
    f
}
fn tx(s: &mut Session) -> Vec<u8> {
    let Some(Event::Associate(f)) = s.next() else {
        panic!("missing station transmission")
    };
    f
}
#[test]
fn association_needs_completed_exchange_before_ip() {
    let ies = ies();
    let bss = Beacon::parse(16, &ies).unwrap();
    let mut s =
        Session::start(1, LOCAL, &target(), &bss, hex("pmk").as_bytes(), entropy, 0).unwrap();
    assert_eq!(tx(&mut s)[0], 0xb0);
    s.receive(&reply(0xb0, &[0, 0, 2, 0, 0, 0]), 1).unwrap();
    assert_eq!(tx(&mut s)[50], 48);
    s.receive(&reply(0x10, &[0x11, 4, 0, 0, 42, 0xc0]), 2)
        .unwrap();
    assert!(matches!(s.next(), Some(Event::Associated(42))));
    let ip = fixture("ccmp_eth_tx");
    for (time, m, r) in [(3, "ccmp_m1", "ccmp_m2"), (4, "ccmp_m3", "ccmp_m4")] {
        assert!(!s.ready());
        assert!(s.transmit(&ip).is_none());
        assert!(s.receive(&reply(8, &fixture(m)), time).unwrap().is_none());
        assert!(!s.ready());
        assert_eq!(&tx(&mut s)[32..], fixture(r));
    }
    assert!(s.tick(5) && s.ready());
    let f = s.transmit(&ip).unwrap();
    assert_eq!(f[1], 0x41);
    assert_eq!(&f[24..], &fixture("ccmp_frame_tx")[24..]);
    let frame = fixture("ccmp_frame_rx");
    assert_eq!(
        s.receive(&frame, 6).unwrap().unwrap(),
        fixture("ccmp_eth_rx")
    );
    assert!(s.receive(&frame, 7).unwrap().is_none());
    assert!(s.receive(&reply(0xc0, &[3, 0]), 8).is_err());
    assert!(!s.ready() && s.transmit(&ip).is_none());
}
#[test]
fn cannot_reuse_open_beacon_or_empty_credential() {
    let open = Beacon::parse(0, b"\x00\x04IEEE").unwrap();
    let ies = ies();
    let protected = Beacon::parse(16, &ies).unwrap();
    let key = hex("pmk").as_bytes();
    assert!(Session::start(1, LOCAL, &target(), &open, key, entropy, 0).is_none());
    assert!(Session::start(1, LOCAL, &target(), &protected, b"", entropy, 0).is_none());
    let mut s = Session::start(1, LOCAL, &target(), &protected, key, entropy, 0).unwrap();
    assert!(!s.tick(10_000));
    assert!(!s.ready() && s.next().is_none());
}

#[test]
fn reconnect_uses_a_new_exchange_and_requires_entropy() {
    let ies = ies();
    let bss = Beacon::parse(16, &ies).unwrap();
    let key = hex("pmk").as_bytes();
    let mut first = Session::start(1, LOCAL, &target(), &bss, key, entropy, 0).unwrap();
    assert!(!first.tick(10_000));
    drop(first);
    let mut next = Session::start(
        2,
        LOCAL,
        &target(),
        &bss,
        key,
        |_| Err(EntropyError),
        12_000,
    )
    .unwrap();
    assert_eq!(tx(&mut next)[0], 0xb0);
    next.receive(&reply(0xb0, &[0, 0, 2, 0, 0, 0]), 12_001)
        .unwrap();
    assert_eq!(tx(&mut next)[0], 0);
    next.receive(&reply(0x10, &[0x11, 4, 0, 0, 42, 0xc0]), 12_002)
        .unwrap();
    assert!(matches!(next.next(), Some(Event::Associated(42))));
    assert!(next
        .receive(&reply(8, &fixture("ccmp_m1")), 12_003)
        .is_err());
    assert!(!next.ready() && next.next().is_none());
}
