//! Offline UI fixture for Wi-Fi panels, never linked into the distribution.
//! No calls to radio drivers or real network configuration. All inputs are
//! public test data. Exercise delayed success, failure and auto-join.
use anyos_std::{
    net::{BssInfo, WifiRefusal, WifiSecurity as Security, WifiState, WifiStatus},
    sys::uptime_ms,
    wifi_trial::State,
    Vec,
};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

static PHASE: AtomicU32 = AtomicU32::new(0);
static START: AtomicU32 = AtomicU32::new(0);
static INDEX: AtomicU32 = AtomicU32::new(0);
static SCANS: AtomicU32 = AtomicU32::new(0);
static COUNT: AtomicU32 = AtomicU32::new(0);

pub fn wifi_detected() -> bool {
    true
}
pub fn wifi_available() -> bool {
    true
}
pub fn on_offer() -> Option<([u8; 3], State)> {
    None
}
pub fn wifi_supports(mode: Security) -> bool {
    matches!(
        mode,
        Security::Wpa2Personal | Security::Wpa3Personal | Security::Transition | Security::Open
    )
}

pub fn wifi_scan_results(_: usize) -> Vec<BssInfo> {
    if SCANS.load(Relaxed) < 2 {
        anyos_std::println!("NETMON_TEST empty scan");
        return Vec::new();
    }
    anyos_std::println!("NETMON_TEST networks visible");
    access_points()
}

fn access_points() -> Vec<BssInfo> {
    [
        ("Studio", Security::Wpa3Personal, -46),
        ("Workshop", Security::Wpa2Personal, -62),
        ("Studio", Security::Wpa3Personal, -72),
        ("Campus", Security::Wpa2Enterprise, -59),
        ("Guest", Security::Open, -74),
        ("Second floor", Security::Transition, -81),
        ("North", Security::Protected, -83),
        ("Office", Security::WpaEnterprise, -84),
    ]
    .iter()
    .enumerate()
    .map(|(i, (text, security, rssi))| {
        let mut ssid = [0; 32];
        ssid[..text.len()].copy_from_slice(text.as_bytes());
        BssInfo {
            ssid,
            ssid_len: text.len(),
            bssid: [2, 1, 1, 1, 1, i as u8],
            channel: 1 + i as u8,
            rssi: *rssi,
            security: *security,
        }
    })
    .collect()
}
pub fn wifi_scan() -> bool {
    SCANS.fetch_add(1, Relaxed);
    anyos_std::println!("NETMON_TEST scanning");
    START.store(uptime_ms(), Relaxed);
    PHASE.store(1, Relaxed);
    true
}
pub fn wifi_disconnect() {
    anyos_std::println!("NETMON_TEST disconnected");
    PHASE.store(0, Relaxed);
}
pub fn wifi_join(ap: &BssInfo, key: &[u8]) -> bool {
    if !ap.security.accepts(key) || !wifi_supports(ap.security) {
        return false;
    }
    INDEX.store(u32::from(ap.bssid[5]), Relaxed);
    START.store(uptime_ms(), Relaxed);
    PHASE.store(
        if key == b"test1234" || key.is_empty() {
            2
        } else {
            3
        },
        Relaxed,
    );
    anyos_std::println!("NETMON_TEST association requested");
    true
}
pub fn wifi_join_saved(ap: &BssInfo, key: &[u8]) -> bool {
    wifi_join(ap, key)
}
/// Another reason for every network, all with the wrong password
pub fn wifi_refusal() -> Option<WifiRefusal> {
    if PHASE.load(Relaxed) != 3 {
        return None;
    }
    Some(match INDEX.load(Relaxed) {
        0 => WifiRefusal::Handshake,
        1 => WifiRefusal::Interrupted,
        2 => WifiRefusal::Password,
        4 => WifiRefusal::Association,
        5 => WifiRefusal::Unsupported,
        _ => WifiRefusal::Name,
    })
}
pub fn wifi_status() -> WifiStatus {
    let elapsed = uptime_ms().wrapping_sub(START.load(Relaxed));
    let state = match PHASE.load(Relaxed) {
        1 if elapsed < 350 => WifiState::Scanning,
        2 | 3 if elapsed < 600 => WifiState::Authenticating,
        2 => {
            let count = COUNT.fetch_add(1, Relaxed);
            anyos_std::println!("NETMON_TEST confirmed #{}", count + 1);
            PHASE.store(4, Relaxed);
            WifiState::Connected
        }
        4 if COUNT.load(Relaxed) == 1 && elapsed >= 6500 => {
            anyos_std::println!("NETMON_TEST link lost");
            PHASE.store(0, Relaxed);
            WifiState::Disconnected
        }
        4 => WifiState::Connected,
        _ => WifiState::Disconnected,
    };
    let ap = &access_points()[INDEX.load(Relaxed) as usize];
    let connected = state == WifiState::Connected;
    WifiStatus {
        state,
        connected,
        channel: ap.channel,
        bssid: if connected { ap.bssid } else { [0; 6] },
        ssid: ap.ssid,
        ssid_len: ap.ssid_len,
    }
}
