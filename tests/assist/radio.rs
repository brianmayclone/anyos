//! A radio for tests of the window in a virtual machine, which has none. Only
//! in programs built with `assist_test_radio`. Nothing is sent.
use anyos_std::{
    net::{BssInfo, WifiRefusal, WifiSecurity, WifiState},
    sys::uptime_ms,
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

const SECRET: &[u8] = b"open sesame";

/// What it does: 0 nothing, 1 searching, 2 joining, 3 joining in vain, 4 connected
static DOES: AtomicU32 = AtomicU32::new(0);
static SINCE: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);

pub struct Status {
    pub state: WifiState,
}

fn does(what: u32) -> bool {
    SINCE.store(uptime_ms(), Relaxed);
    DOES.store(what, Relaxed);
    true
}

pub fn wifi_available() -> bool {
    true
}
pub fn wifi_supports(security: WifiSecurity) -> bool {
    security != WifiSecurity::Wpa3Personal
}
pub fn wifi_scan() -> bool {
    does(1)
}
pub fn wifi_scan_results(_: usize) -> Vec<BssInfo> {
    let all = [("Guest", WifiSecurity::Open, -70), ("Studio", WifiSecurity::Wpa2Personal, -40), ("Studio", WifiSecurity::Wpa2Personal, -60),
        ("Campus", WifiSecurity::Wpa2Enterprise, -30), ("New", WifiSecurity::Wpa3Personal, -35)];
    let network = |(i, (name, security, rssi)): (usize, (&str, WifiSecurity, i8))| {
        let mut ssid = [0; 32];
        ssid[..name.len()].copy_from_slice(name.as_bytes());
        BssInfo { bssid: [2, 0, 0, 0, 0, i as u8], ssid, ssid_len: name.len(), channel: 6, rssi, security }
    };
    all.into_iter().enumerate().map(network).collect()
}
pub fn wifi_join(network: &BssInfo, secret: &[u8]) -> bool {
    // The kernel really is asked: the visit may leave a wireless network, but
    // not switch an adapter off. The name must not reach the desk.
    let name = core::str::from_utf8(&network.ssid[..network.ssid_len]).unwrap_or("");
    let leaves = anyos_std::net::wifi_disconnect();
    let adapter = anyos_std::net::disable_nic();
    anyos_std::println!("RADIO joins {name} now, leaves {leaves:?}, adapter off {adapter:?}");
    does(if network.security == WifiSecurity::Open || secret == SECRET { 2 } else { 3 })
}
pub fn wifi_refusal() -> Option<WifiRefusal> {
    (REFUSED.load(Relaxed) == 1).then_some(WifiRefusal::Password)
}
pub fn wifi_status() -> Status {
    let over = uptime_ms().wrapping_sub(SINCE.load(Relaxed)) > 1500;
    let state = match (DOES.load(Relaxed), over) {
        (1, false) => WifiState::Scanning,
        (2 | 3, false) => WifiState::Associating,
        (2 | 4, _) => WifiState::Connected,
        (3, true) => {
            REFUSED.store(1, Relaxed);
            WifiState::Disconnected
        }
        _ => WifiState::Disconnected,
    };
    Status { state }
}
