// SPDX-License-Identifier: MIT
//! Host harness for the kernel's actual radio management code. No device I/O.
extern crate alloc;

use libwifi::{WifiSecurity as Security, SCAN_LIMIT};
use std::sync::{Mutex, MutexGuard};
use wifi::{BssInfo, Radio, WifiState};

mod sync {
    pub mod spinlock {
        use std::sync::{Mutex, MutexGuard, TryLockError};

        pub struct Spinlock<T>(Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(Mutex::new(value))
            }
            pub fn lock(&self) -> MutexGuard<'_, T> {
                match self.0.try_lock() {
                    Ok(guard) => guard,
                    Err(TryLockError::WouldBlock) => panic!("radio callback reentered a held lock"),
                    Err(TryLockError::Poisoned(err)) => err.into_inner(),
                }
            }
        }
    }
}

mod arch {
    pub mod hal {
        use std::sync::atomic::{AtomicU32, Ordering};
        static TICKS: AtomicU32 = AtomicU32::new(0);
        pub const HZ: u32 = 137;
        pub fn timer_current_ticks() -> u32 {
            TICKS.load(Ordering::Relaxed)
        }
        pub fn timer_frequency_hz() -> u64 {
            HZ.into()
        }
        pub fn set(ticks: u32) {
            TICKS.store(ticks, Ordering::Relaxed);
        }
        pub fn advance(ticks: u32) {
            TICKS.fetch_add(ticks, Ordering::Relaxed);
        }
    }
}

#[allow(dead_code)]
#[path = "../../../kernel/src/net/wifi.rs"]
mod wifi;
use arch::hal::{advance, set, HZ};

const NAME: &[u8] = b"lab";
const AP: [u8; 6] = [2, 0, 0, 0, 0, 1];
const OTHER: [u8; 6] = [2, 0, 0, 0, 0, 2];
const TEST_INPUT: &[u8] = b"test-only";

struct Trace {
    scan: u64,
    join: u64,
    selected: Option<BssInfo>,
    cancelled: Vec<u64>,
    reject_scan: bool,
    reject_join: bool,
    synchronous: bool,
    unsupported: Option<Security>,
    on_support: Option<fn()>,
}

impl Trace {
    const EMPTY: Self = Self {
        scan: 0,
        join: 0,
        selected: None,
        cancelled: Vec::new(),
        reject_scan: false,
        reject_join: false,
        synchronous: false,
        unsupported: None,
        on_support: None,
    };
}

struct MockRadio(Mutex<Trace>);
impl MockRadio {
    fn trace(&self) -> MutexGuard<'_, Trace> {
        self.0.try_lock().expect("recursive test radio access")
    }
}

impl Radio for MockRadio {
    fn scan(&self, id: u64) -> bool {
        assert!(wifi::available());
        let mut t = self.trace();
        t.scan = id;
        let (reject, synchronous) = (t.reject_scan, t.synchronous);
        drop(t);
        if synchronous {
            wifi::report_bss(id, &beacon(AP, NAME, 6), -45, 1);
            wifi::complete_scan(id);
        }
        !reject
    }
    fn supports(&self, security: Security) -> bool {
        assert!(wifi::available());
        let t = self.trace();
        let accepted = t.unsupported != Some(security);
        let callback = t.on_support;
        drop(t);
        if let Some(callback) = callback {
            callback();
        }
        accepted
    }
    fn join(&self, id: u64, bss: &BssInfo, _: &[u8]) -> bool {
        assert!(wifi::available());
        let mut t = self.trace();
        t.join = id;
        t.selected = Some(bss.clone());
        let (reject, synchronous) = (t.reject_join, t.synchronous);
        drop(t);
        if synchronous {
            wifi::associated(id, bss.bssid);
            wifi::port_authorized(id, bss.bssid, bss.security);
        }
        !reject
    }
    fn cancel(&self, id: u64) {
        assert!(matches!(wifi::get_state(), WifiState::Disconnected));
        self.trace().cancelled.push(id);
        wifi::link_down(id);
    }
}

// One kernel singleton across the parallel Rust test threads.
static SERIAL: Mutex<()> = Mutex::new(());
static RADIO: MockRadio = MockRadio(Mutex::new(Trace::EMPTY));
static SECOND: MockRadio = MockRadio(Mutex::new(Trace::EMPTY));
struct Session {
    _guard: MutexGuard<'static, ()>,
}
impl Drop for Session {
    fn drop(&mut self) {
        wifi::detach(&RADIO);
        wifi::detach(&SECOND);
        if !std::thread::panicking() {
            assert!(!wifi::available(), "adapter left attached");
        }
    }
}
fn session() -> Session {
    let guard = Session {
        _guard: SERIAL.lock().unwrap_or_else(|e| e.into_inner()),
    };
    set(0);
    *RADIO.trace() = Trace::EMPTY;
    *SECOND.trace() = Trace::EMPTY;
    assert!(wifi::attach(&RADIO));
    guard
}

fn beacon(ap: [u8; 6], name: &[u8], channel: u8) -> Vec<u8> {
    let mut frame = vec![0; 36];
    frame[0] = 0x80;
    frame[10..16].copy_from_slice(&ap);
    frame[16..22].copy_from_slice(&ap);
    frame.extend([0, name.len() as u8]);
    frame.extend(name);
    if channel != 0 {
        frame.extend([3, 1, channel]);
    }
    frame
}

fn scan() -> u64 {
    assert!(wifi::start_scan());
    RADIO.trace().scan
}

fn join() -> u64 {
    let id = scan();
    wifi::report_bss(id, &beacon(AP, NAME, 6), -50, 1);
    wifi::complete_scan(id);
    assert!(wifi::connect(NAME, b""));
    RADIO.trace().join
}

#[test]
fn callbacks_can_reenter_all_radio_methods() {
    let _guard = session();
    RADIO.trace().synchronous = true;
    assert!(wifi::start_scan());
    assert!(matches!(wifi::get_state(), WifiState::Disconnected));
    assert!(wifi::connect(NAME, b""));
    assert!(wifi::is_connected());
    let id = RADIO.trace().join;
    wifi::disconnect();
    wifi::disconnect();
    assert_eq!(RADIO.trace().cancelled, [id]);
    assert!(!wifi::is_connected());
}

#[test]
fn deadline_expires_even_if_no_client_polled_state() {
    let _guard = session();
    let id = join();
    wifi::associated(id, AP);
    advance(30 * HZ);
    wifi::port_authorized(id, AP, Security::Open);
    assert!(matches!(wifi::get_state(), WifiState::Disconnected));
    assert_eq!(RADIO.trace().cancelled, [id]);
}

#[test]
fn scan_deadline_precedes_delayed_reports_and_completion() {
    let _guard = session();
    let id = scan();
    wifi::report_bss(id, &beacon([2, 0, 0, 0, 0, 9], b"early", 6), -15, 1);
    advance(15 * HZ);
    wifi::report_bss(id, &beacon(AP, NAME, 6), -15, 1);
    wifi::complete_scan(id);
    assert!(matches!(wifi::get_state(), WifiState::Disconnected));
    // What arrived in time stays, the rest does not count.
    assert_eq!(wifi::get_scan_results().len(), 1);
    assert_eq!(RADIO.trace().cancelled, [id]);
}

#[test]
fn same_static_radio_can_detach_via_a_fresh_trait_object() {
    let _guard = session();
    wifi::detach(&RADIO);
    assert!(!wifi::available());
    assert!(wifi::attach(&RADIO));
}

#[test]
fn adapter_identity_requires_nonempty_static_state() {
    struct Empty;
    impl Radio for Empty {
        fn scan(&self, _: u64) -> bool {
            unreachable!()
        }
        fn supports(&self, _: Security) -> bool {
            unreachable!()
        }
        fn join(&self, _: u64, _: &BssInfo, _: &[u8]) -> bool {
            unreachable!()
        }
        fn cancel(&self, _: u64) {
            unreachable!()
        }
    }
    let _guard = session();
    wifi::detach(&RADIO);
    let attached = wifi::attach(&Empty);
    wifi::detach(&Empty);
    assert!(!attached);
}

#[test]
fn rejected_work_never_leaves_a_busy_radio() {
    let _guard = session();
    RADIO.trace().reject_scan = true;
    assert!(!wifi::start_scan());
    assert!(matches!(wifi::get_state(), WifiState::Disconnected));
    let stale = RADIO.trace().scan;
    RADIO.trace().reject_scan = false;
    let id = scan();
    wifi::complete_scan(stale);
    assert!(matches!(wifi::get_state(), WifiState::Scanning));
    wifi::report_bss(id, &beacon(AP, NAME, 6), -20, 1);
    wifi::complete_scan(id);
    RADIO.trace().reject_join = true;
    assert!(!wifi::connect(NAME, b""));
    assert!(matches!(wifi::get_state(), WifiState::Disconnected));
    RADIO.trace().reject_join = false;
    assert!(wifi::connect(NAME, b""));
}

#[test]
fn cancellation_and_rejoin_ignore_old_generations_and_wrong_peers() {
    let _guard = session();
    let previous = join();
    assert!(!wifi::start_scan());
    assert!(!wifi::connect(NAME, b""));
    wifi::disconnect();
    assert_eq!(RADIO.trace().cancelled, [previous]);
    assert!(wifi::connect(NAME, b""));
    let current = RADIO.trace().join;
    assert_ne!(previous, current);
    wifi::associated(previous, AP);
    wifi::associated(current, OTHER);
    wifi::port_authorized(current, AP, Security::Open);
    assert!(matches!(
        wifi::get_state(),
        WifiState::Associating {
            bssid: AP,
            channel: 6,
            ..
        }
    ));
    wifi::associated(current, AP);
    assert!(!wifi::is_connected());
    wifi::port_authorized(previous, AP, Security::Open);
    wifi::port_authorized(current, OTHER, Security::Open);
    wifi::port_authorized(current, AP, Security::Wpa2Personal);
    assert!(matches!(
        wifi::get_state(),
        WifiState::Authenticating { bssid: AP, .. }
    ));
    wifi::port_authorized(current, AP, Security::Open);
    wifi::link_down(previous);
    advance(60 * HZ);
    assert!(matches!(
        wifi::get_state(),
        WifiState::Connected {
            bssid: AP,
            channel: 6,
            ssid_len: 3,
            ..
        }
    ));
    wifi::link_down(current);
    assert!(!wifi::is_connected());
}

#[test]
fn deadlines_use_the_radio_clock_and_survive_u32_wrap() {
    let _guard = session();
    set(u32::MAX - 10);
    let expired = scan();
    advance(15 * HZ - 1);
    assert!(matches!(wifi::get_state(), WifiState::Scanning));
    advance(1);
    assert!(matches!(wifi::get_state(), WifiState::Disconnected));
    wifi::disconnect();
    let id = join();
    advance(20 * HZ);
    wifi::associated(id, AP);
    advance(10 * HZ - 1);
    assert!(matches!(
        wifi::get_state(),
        WifiState::Authenticating { .. }
    ));
    advance(1);
    assert!(matches!(wifi::get_state(), WifiState::Disconnected));
    assert_eq!(RADIO.trace().cancelled, [expired, id]);
    wifi::port_authorized(id, AP, Security::Open);
    assert!(!wifi::is_connected());
}

#[test]
fn removing_a_radio_clears_its_results_and_isolates_the_replacement() {
    let _guard = session();
    let id = join();
    assert!(!wifi::attach(&SECOND));
    wifi::detach(&SECOND);
    assert!(wifi::available());
    wifi::detach(&RADIO);
    assert!(!wifi::available());
    assert!(wifi::get_scan_results().is_empty());
    assert!(!wifi::supports(Security::Open));
    assert!(!wifi::connect(NAME, b""));
    assert!(!wifi::start_scan());
    assert!(wifi::attach(&SECOND));
    assert!(wifi::start_scan());
    let fresh = SECOND.trace().scan;
    assert_ne!(id, fresh);
    wifi::report_bss(id, &beacon(AP, NAME, 1), -5, 6);
    wifi::complete_scan(id);
    wifi::associated(id, AP);
    wifi::port_authorized(id, AP, Security::Open);
    wifi::link_down(id);
    assert!(matches!(wifi::get_state(), WifiState::Scanning));
    assert!(wifi::get_scan_results().is_empty());
    wifi::disconnect();
    assert_eq!(SECOND.trace().cancelled, [fresh]);
}

#[test]
fn an_attempt_that_cannot_begin_drops_the_old_reason() {
    use wifi::Refusal;
    let _guard = session();
    let id = join();
    wifi::associated(id, AP);
    wifi::refuse(id, Refusal::Handshake);
    wifi::link_down(id);
    assert_eq!(wifi::refusal(), Refusal::Handshake);
    // A new search finds another access point with this name.
    let id = scan();
    wifi::report_bss(id, &beacon(OTHER, NAME, 6), -50, 1);
    assert!(!wifi::join(NAME, Security::Open, Some(OTHER), b"", false));
    assert_eq!(wifi::refusal(), Refusal::Handshake, "still searching");
    wifi::complete_scan(id);
    assert!(!wifi::join(NAME, Security::Open, Some(AP), b"", false));
    assert_eq!(wifi::refusal(), Refusal::Name);
    assert!(!wifi::join(NAME, Security::Wpa2Personal, Some(OTHER), b"password", false));
    assert_eq!(wifi::refusal(), Refusal::Protection);
    RADIO.trace().unsupported = Some(Security::Open);
    assert!(!wifi::join(NAME, Security::Open, Some(OTHER), b"", false));
    assert_eq!(wifi::refusal(), Refusal::Unsupported);
}

#[test]
fn bss_updates_merge_hidden_ssids_only_for_the_same_security() {
    let _guard = session();
    let id = scan();
    let mut probe = beacon(AP, NAME, 0);
    probe[0] = 0x50;
    wifi::report_bss(id, &probe, -30, 11);
    assert_eq!(wifi::get_scan_results()[0].channel, 11);
    let mut hidden = beacon(AP, b"", 6);
    wifi::report_bss(id, &hidden, -40, 11);
    let list = wifi::get_scan_results();
    assert_eq!(list.len(), 1);
    let ap = &list[0];
    assert_eq!(&ap.ssid[..ap.ssid_len], NAME);
    assert_eq!((ap.rssi, ap.channel), (-40, 6));
    hidden[34] |= 0x10;
    wifi::report_bss(id, &hidden, -45, 11);
    let list = wifi::get_scan_results();
    assert_eq!(list[0].ssid_len, 0);
    assert_eq!(list[0].security, Security::Protected);
    wifi::complete_scan(id);
    assert!(!wifi::connect(NAME, b""));
}

#[test]
fn only_complete_unicast_management_frames_enter_the_bounded_cache() {
    let _guard = session();
    let id = scan();
    let good = beacon(AP, NAME, 6);
    for len in 0..36 {
        wifi::report_bss(id, &good[..len], -20, 1);
    }
    for (offset, value) in [(0, 0x08), (10, 4), (16, 4), (37, 32)] {
        let mut bad = good.clone();
        bad[offset] = value;
        wifi::report_bss(id, &bad, -25, 1);
    }
    for bad in [
        beacon([0; 6], NAME, 1),
        beacon([3; 6], NAME, 1),
        beacon(AP, &[b'a'; 33], 1),
        good[..36].to_vec(),
    ] {
        wifi::report_bss(id, &bad, -25, 1);
    }
    assert!(wifi::get_scan_results().is_empty());
    for idx in 0..SCAN_LIMIT + 2 {
        let [lo, hi] = (idx as u16).to_le_bytes();
        let ap = [2, 0, 0, 0, hi, lo];
        wifi::report_bss(id, &beacon(ap, &[b'a'; 32], 11), -50, 1);
    }
    assert_eq!(wifi::get_scan_results().len(), SCAN_LIMIT);
    wifi::report_bss(id, &good, -15, 1);
    wifi::complete_scan(id);
    wifi::report_bss(id, &good, -25, 1);
    let list = wifi::get_scan_results();
    assert_eq!(list.len(), SCAN_LIMIT);
    assert_eq!(list.iter().find(|b| b.bssid == AP).unwrap().rssi, -15);
    let fresh = scan();
    assert!(wifi::get_scan_results().is_empty());
    wifi::complete_scan(fresh);
}

fn protected(ap: [u8; 6], akm: u8, caps: u8) -> Vec<u8> {
    let mut frame = beacon(ap, NAME, 6);
    frame[34] |= 0x10;
    frame.extend([
        48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, akm, caps, 0,
    ]);
    frame
}

#[test]
fn unpinned_selection_requires_one_profile_and_chooses_strongest_rssi() {
    let _guard = session();
    let id = scan();
    for (ap, rssi) in [(AP, -62), (OTHER, -30)] {
        wifi::report_bss(id, &protected(ap, 2, 0), rssi, 1);
    }
    wifi::complete_scan(id);
    assert!(wifi::connect(NAME, TEST_INPUT));
    assert_eq!(RADIO.trace().selected.as_ref().unwrap().bssid, OTHER);
    wifi::disconnect();
    let id = scan();
    wifi::report_bss(id, &protected(AP, 2, 0), -62, 1);
    wifi::report_bss(id, &beacon(OTHER, NAME, 1), -30, 1);
    wifi::complete_scan(id);
    assert!(!wifi::connect(NAME, TEST_INPUT));
    assert!(!wifi::connect(NAME, b""));
    assert!(!wifi::join(
        NAME,
        Security::Wpa2Personal,
        Some(OTHER),
        TEST_INPUT,
        false,
    ));
    assert!(wifi::join(
        NAME,
        Security::Wpa2Personal,
        Some(AP),
        TEST_INPUT,
        false,
    ));
    assert_eq!(RADIO.trace().selected.as_ref().unwrap().bssid, AP);
}

#[test]
fn invalid_inputs_and_unsupported_modes_never_reach_the_driver() {
    let _guard = session();
    let id = scan();
    wifi::report_bss(id, &protected(AP, 8, 0xC0), -32, 1);
    wifi::complete_scan(id);
    assert!(!wifi::connect(b"", b""));
    assert!(!wifi::connect(&[b'a'; 33], TEST_INPUT));
    assert!(!wifi::connect(NAME, &[b'a'; 65]));
    assert!(!wifi::join(NAME, Security::Wpa3Personal, None, b"", false));
    assert!(!wifi::join(
        NAME,
        Security::Wpa3Personal,
        Some(OTHER),
        TEST_INPUT,
        false,
    ));
    RADIO.trace().unsupported = Some(Security::Wpa3Personal);
    assert!(!wifi::join(NAME, Security::Wpa3Personal, None, TEST_INPUT, false));
    assert!(!wifi::connect(NAME, TEST_INPUT));
    assert!(RADIO.trace().selected.is_none());
    RADIO.trace().unsupported = None;
    assert!(wifi::join(
        NAME,
        Security::Wpa3Personal,
        Some(AP),
        TEST_INPUT,
        false,
    ));
}

#[test]
fn association_limits_apply_to_the_raw_ssid_and_negotiated_elements() {
    let station = [2, 0, 0, 0, 1, 1];
    let bss = protected(AP, 8, 0xC0);
    let ies = libwifi::Beacon::parse(0x10, &bss[36..])
        .unwrap()
        .rsn
        .unwrap();
    let frame = wifi::build_assoc_request(&AP, &station, &[b'a'; 32], ies, 6, 0).unwrap();
    assert!(frame.ends_with(ies));
    assert_eq!(frame[24] & 0x10, 0x10);
    let five = wifi::build_assoc_request(&AP, &station, NAME, &[], 36, 0).unwrap();
    assert_eq!(five[24..26], [1, 0]); // neither short slot nor preamble
    let rates = five.windows(2).position(|w| w == [1, 8]).unwrap();
    assert_eq!(five[rates + 2..rates + 10], [0x8c, 18, 0x98, 36, 0xb0, 72, 96, 108]);
    assert_eq!(five.len(), rates + 10);
    let open = wifi::build_assoc_request(&AP, &station, NAME, &[], 6, 0).unwrap();
    assert_eq!(open[24] & 0x10, 0);
    for name in [&[][..], &[b'a'; 33]] {
        assert!(wifi::build_assoc_request(&AP, &station, name, &[], 6, 0).is_none());
    }
    assert!(wifi::build_assoc_request(&AP, &station, NAME, &[0; 513], 6, 0).is_none());
}

#[test]
fn replacing_a_radio_during_capability_check_does_not_transfer_a_join() {
    let _guard = session();
    RADIO.trace().synchronous = true;
    assert!(wifi::start_scan());
    // Simulate hotplug during the callback outside the management lock.
    // The replacement can see the same AP but rejects the requested mode.
    SECOND.trace().synchronous = true;
    SECOND.trace().unsupported = Some(Security::Open);
    RADIO.trace().on_support = Some(|| {
        wifi::detach(&RADIO);
        assert!(wifi::attach(&SECOND));
        assert!(wifi::start_scan());
    });
    assert!(!wifi::connect(NAME, b""));
    assert!(SECOND.trace().selected.is_none());
}

#[test]
fn same_radio_rescanning_during_capability_check_invalidates_a_join() {
    let _guard = session();
    RADIO.trace().synchronous = true;
    let previous = scan();
    RADIO.trace().on_support = Some(|| assert!(wifi::start_scan()));
    assert!(!wifi::connect(NAME, b""));
    assert_ne!(RADIO.trace().scan, previous);
    assert!(RADIO.trace().selected.is_none());
    RADIO.trace().on_support = None;
    assert!(wifi::connect(NAME, b""));
}

#[test]
fn unpolled_timeout_releases_scan_slot_for_the_next_request() {
    let _guard = session();
    let stale = scan();
    wifi::report_bss(stale, &beacon(AP, NAME, 1), -32, 1);
    advance(15 * HZ);
    let next = scan();
    assert_ne!(stale, next);
    assert_eq!(RADIO.trace().cancelled, [stale]);
    wifi::report_bss(stale, &beacon(OTHER, NAME, 1), -12, 1);
    wifi::complete_scan(stale);
    assert!(matches!(wifi::get_state(), WifiState::Scanning));
    assert!(wifi::get_scan_results().is_empty());
}

#[cfg(feature = "station")]
mod net {
    pub(crate) use super::wifi;
}
#[cfg(feature = "station")]
mod ax201;

#[path = "../../../drivers/network/wlan/cache.rs"]
mod cache;
use std::vec::Vec;
struct Frame {
    mpdu: Vec<u8>,
    dbm: i8,
}

#[test]
fn retain_accepted_beacon() {
    let _guard = session();
    let id = scan();
    let mut heard = Vec::new();
    let good = beacon(AP, NAME, 6);
    let frame = |mpdu| Frame { mpdu, dbm: -33 };
    cache::remember(id, &mut heard, frame(good.clone()), 6);
    let mut bad = good.clone();
    bad[10] ^= 2;
    cache::remember(id, &mut heard, frame(bad), 6);
    assert_eq!(heard[0].mpdu, good, "rejected frame replaced beacon");
    for idx in 1..SCAN_LIMIT {
        let [lo, hi] = (idx as u16).to_le_bytes();
        let other = [2, 1, 0, 0, hi, lo];
        cache::remember(id, &mut heard, frame(beacon(other, NAME, 1)), 1);
    }
    assert_eq!(heard.len(), SCAN_LIMIT);
    let update = beacon(AP, NAME, 11);
    cache::remember(id, &mut heard, frame(update.clone()), 11);
    assert_eq!(wifi::get_scan_results()[0].channel, 11);
    assert_eq!(heard[0].mpdu, update);
    wifi::complete_scan(id);
    cache::remember(id, &mut heard, frame(good), 6);
    assert_eq!(heard[0].mpdu, update);
    assert_eq!(heard.len(), SCAN_LIMIT);
}

#[test]
fn keep_on_channel_observation() {
    let _guard = session();
    let id = scan();
    let mut heard = Vec::new();
    let frame = |channel, dbm| Frame {
        mpdu: beacon(AP, NAME, channel),
        dbm,
    };
    cache::remember(id, &mut heard, frame(6, -45), 6);
    cache::remember(id, &mut heard, frame(6, -80), 5);
    assert_eq!(heard[0].dbm, -45, "adjacent report replaced usable frame");
    assert_eq!(wifi::get_scan_results()[0].rssi, -45);
    cache::remember(id, &mut heard, frame(11, -60), 6);
    assert_eq!(wifi::get_scan_results()[0].channel, 6);
    cache::remember(id, &mut heard, frame(11, -61), 11);
    assert_eq!(wifi::get_scan_results()[0].channel, 11);
    assert_eq!(heard[0].dbm, -61);
    cache::remember(id, &mut heard, frame(0, -55), 1);
    assert_eq!(wifi::get_scan_results()[0].channel, 1);
    assert_eq!(heard[0].dbm, -55);
    wifi::report_bss(id, &beacon(OTHER, NAME, 6), -40, 5);
    assert_eq!(wifi::get_scan_results()[1].channel, 6);
}

#[test]
fn exact_receive_frequency_grid() {
    // Invert the channel mapping independently for the two supported ranges.
    // Whether the device permits a join is checked separately.
    let mut expected = vec![None; 1 << 16];
    for ch in 1..=13 {
        expected[2407 + 5 * ch] = Some(ch as u8);
    }
    expected[2484] = Some(14);
    for ch in 36..=177 {
        expected[5000 + 5 * ch] = Some(ch as u8);
    }
    for (mhz, channel) in expected.into_iter().enumerate() {
        assert_eq!(cache::channel(mhz as u16), channel, "frequency mismatch at {mhz}");
    }
}

#[test]
fn rssi_follows_the_network_name() {
    let _guard = session();
    let id = scan();
    let mut heard = Vec::new();
    let mut report = |name: &[u8], dbm| {
        let frame = Frame { mpdu: beacon(AP, name, 6), dbm };
        cache::remember(id, &mut heard, frame, 6);
        wifi::get_scan_results()[0].rssi
    };
    assert_eq!(report(b"lab\0", -25), -25);
    assert_eq!(report(b"", i8::MIN), -25);
    assert_eq!(report(b"lab\0", i8::MIN), -25);
    assert_eq!(report(NAME, i8::MIN), i8::MIN, "inherited another SSID's signal");
    assert_eq!(report(b"lap", -30), -30);
    assert_eq!(report(NAME, i8::MIN), i8::MIN);
    wifi::report_bss(id, &beacon(OTHER, NAME, 6), -60, 6);
    wifi::complete_scan(id);
    assert!(wifi::connect(NAME, b""));
    assert_eq!(RADIO.trace().selected.as_ref().unwrap().bssid, OTHER);
}
