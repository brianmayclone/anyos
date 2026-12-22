//! Exercise the real HCI byte stream and state machine without USB hardware.

use std::cell::RefCell;

#[path = "../../kernel/src/drivers/bluetooth/hci.rs"]
mod hci;
use hci::{Controller, State};

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {};
}

#[derive(Default, Debug, PartialEq, Clone, Copy)]
struct BdAddr([u8; 6]);
impl BdAddr {
    fn is_zero(&self) -> bool {
        self.0 == [0; 6]
    }
}
struct BtDevice {
    addr: BdAddr,
    class_of_device: u32,
    rssi: i8,
    name: [u8; 248],
    name_len: u8,
}

thread_local! {
    static RESULTS: RefCell<Vec<BtDevice>> = const { RefCell::new(Vec::new()) };
}
fn clear_discovered() {
    RESULTS.with_borrow_mut(Vec::clear);
}
fn add_discovered(dev: BtDevice) {
    RESULTS.with_borrow_mut(|devices| devices.push(dev));
}

const RESET_OK: &[u8] = &[14, 4, 1, 3, 12, 0];
const ADDRESS: &[u8] = &[14, 10, 1, 9, 16, 0, 1, 2, 3, 4, 5, 6];

fn reset() -> Controller {
    let mut c = Controller::new(0);
    assert_eq!(c.command().unwrap(), [3, 12, 0]);
    assert!(c.command().is_none());
    c
}

fn read_address() -> Controller {
    let mut c = reset();
    c.receive(RESET_OK, 1).unwrap();
    assert_eq!(c.command().unwrap(), [9, 16, 0]);
    c
}

const MASK_OK: &[u8] = &[14, 4, 1, 1, 12, 0];
const MODE_OK: &[u8] = &[14, 4, 1, 0x45, 12, 0];

fn features(byte3: u8, byte6: u8) -> [u8; 14] {
    [14, 12, 1, 3, 16, 0, 0, 0, 0, byte3, 0, 0, byte6, 0]
}

fn read_features() -> Controller {
    let mut c = read_address();
    c.receive(ADDRESS, 2).unwrap();
    assert_eq!(c.command().unwrap(), [3, 16, 0]);
    assert!(c.command().is_none());
    assert!(!c.inquiry(false, 2));
    c
}

fn check_mask(cmd: &[u8], byte3: u8, byte6: u8) {
    assert_eq!(&cmd[..3], &[1, 12, 8]);
    let bits = u64::from_le_bytes(cmd[3..].try_into().unwrap());
    // HCI event code n occupies bit n-1, little endian.
    assert_eq!(bits & 3, 3); // Inquiry Complete and Inquiry Result
    let rssi = byte3 & 0x40 != 0;
    let extended = rssi && byte6 & 1 != 0;
    assert_eq!(bits & (1 << (0x22 - 1)) != 0, rssi);
    assert_eq!(bits & (1 << (0x2f - 1)) != 0, extended);
}

fn set_mask(byte3: u8, byte6: u8) -> Controller {
    let mut c = read_features();
    c.receive(&features(byte3, byte6), 2).unwrap();
    check_mask(c.command().unwrap(), byte3, byte6);
    assert!(c.command().is_none());
    assert!(!c.inquiry(false, 2));
    c
}

#[test]
fn pairing_mask_preserves_the_configured_inquiry_events() {
    for (byte3, byte6, mode) in [(0, 0, 0), (0x40, 0, 1), (0, 1, 0), (0x40, 1, 2)] {
        let mut c = configure(byte3, byte6, mode);
        assert!(c.pair(71, PEER, 3, false));
        assert_eq!(c.command().unwrap(), [0x56, 12, 1, 1]);
        c.receive(&[14, 4, 1, 0x56, 12, 0], 4).unwrap();
        let mask = c.command().unwrap();
        check_mask(mask, byte3, byte6);
        assert_eq!(mask[7], if mode == 0 { 0xfd } else { 0xff });
        assert_eq!(mask[8], if mode == 2 { 0x5f } else { 0x1f });
        let bits = u64::from_le_bytes(mask[3..].try_into().unwrap());
        for event in 0x31..=0x36 {
            assert_ne!(bits & (1 << (event - 1)), 0);
        }
    }
}

fn configure(byte3: u8, byte6: u8, mode: u8) -> Controller {
    let mut c = set_mask(byte3, byte6);
    c.receive(MASK_OK, 2).unwrap();
    if mode != 0 {
        assert_eq!(c.command().unwrap(), [0x45, 12, 1, mode]);
        assert!(c.command().is_none());
        assert!(!c.inquiry(false, 2));
        c.receive(MODE_OK, 2).unwrap();
    }
    assert_eq!(c.state, State::Ready);
    assert_eq!(c.addr, Some(BdAddr([1, 2, 3, 4, 5, 6])));
    assert!(c.command().is_none());
    c
}

fn ready() -> Controller {
    configure(0, 0, 0)
}

#[test]
fn inquiry_mode_follows_local_feature_bits_without_starting_discovery() {
    ready();
    configure(0x20, 2, 0); // neighbouring feature bits must not select a mode
    configure(0x40, 0, 1);
    configure(0, 1, 0); // EIR alone does not provide RSSI
    configure(0x40, 1, 2);
}

#[test]
fn rejected_or_malformed_configuration_never_reaches_ready() {
    let feature_reply = features(0x40, 1);
    for (stage, good) in [feature_reply.as_slice(), MASK_OK, MODE_OK]
        .into_iter()
        .enumerate()
    {
        for fault in 0..3 {
            let mut c = match stage {
                0 => read_features(),
                1 => set_mask(0x40, 1),
                _ => {
                    let mut c = set_mask(0x40, 1);
                    c.receive(MASK_OK, 2).unwrap();
                    assert_eq!(c.command().unwrap(), [0x45, 12, 1, 2]);
                    c
                }
            };
            let mut bad = good.to_vec();
            match fault {
                0 => bad[5] = 12, // Command Disallowed
                1 => {
                    bad.pop();
                }
                _ => bad.push(0),
            }
            bad[1] = (bad.len() - 2) as u8;
            assert!(c.receive(&bad, 3).is_err(), "accepted {bad:?}");
            assert!(!c.inquiry(false, 3));
            assert!(c.command().is_none());
        }
    }
}

#[test]
fn optional_settings_can_fall_back_to_reset_defaults() {
    for opcode in [1, 0x45] {
        for status in [1, 0x11, 0x12] {
            let mut c = set_mask(0x40, 1);
            if opcode == 0x45 {
                c.receive(MASK_OK, 3).unwrap();
                assert_eq!(c.command().unwrap(), [0x45, 12, 1, 2]);
            }
            c.receive(&[14, 4, 1, opcode, 12, status], 4).unwrap();
            assert_eq!(c.state, State::Ready);
            assert!(c.inquiry(false, 5));
            assert_eq!(c.command().unwrap()[..3], [1, 4, 5]);
        }
    }
}

#[test]
fn le_only_controller_cannot_start_classic_inquiry() {
    let mut c = read_features();
    let mut reply = features(0x40, 1);
    reply[10] = 0x60;
    assert!(c.receive(&reply, 3).is_err());
    assert!(!c.inquiry(false, 4));
    assert!(c.command().is_none());
}

#[test]
fn headers_and_payloads_can_split_at_any_byte() {
    for split in 0..ADDRESS.len() {
        let mut c = read_address();
        c.receive(&ADDRESS[..split], 5).unwrap();
        assert_eq!(c.addr, None);
        c.receive(&ADDRESS[split..], 6).unwrap();
        assert_eq!(c.command().unwrap(), [3, 16, 0]);
        c.receive(&features(0, 0), 7).unwrap();
        assert_eq!(&c.command().unwrap()[..3], &[1, 12, 8]);
        c.receive(MASK_OK, 8).unwrap();
        assert_eq!(c.addr, Some(BdAddr([1, 2, 3, 4, 5, 6])));
        assert!(c.command().is_none(), "must not enable scans or visibility");
    }
}

#[test]
fn commands_follow_credits_and_matching_replies_only() {
    let mut c = reset();
    c.receive(ADDRESS, 1).unwrap();
    assert!(c.command().is_none());
    c.receive(&[14, 4, 0, 3, 12, 0], 2).unwrap();
    assert!(c.command().is_none());
    // Unrelated event followed by a credit-only command complete.
    c.receive(&[0xFF, 1, 42, 14, 3, 1, 0, 0], 3).unwrap();
    assert_eq!(c.command().unwrap(), [9, 16, 0]);
    assert!(c.command().is_none());
    c.receive(ADDRESS, 4).unwrap();
    assert_eq!(c.command().unwrap(), [3, 16, 0]);
    // A reply for a later initialization step cannot skip feature discovery.
    c.receive(MASK_OK, 5).unwrap();
    assert!(c.command().is_none());
    assert!(!c.inquiry(false, 5));
    let mut reply = features(0x40, 0);
    reply[2] = 0;
    c.receive(&reply, 6).unwrap();
    assert!(c.command().is_none());
    c.receive(&[14, 3, 1, 0, 0], 7).unwrap();
    check_mask(c.command().unwrap(), 0x40, 0);
    c.receive(MASK_OK, 8).unwrap();
    assert_eq!(c.command().unwrap(), [0x45, 12, 1, 1]);
    c.receive(MODE_OK, 9).unwrap();
    assert_eq!(c.state, State::Ready);
}

#[test]
fn invalid_responses_never_publish_an_address() {
    for input in [
        &[14, 4, 1, 9, 16, 0][..],
        &[14, 10, 1, 9, 16, 0, 0, 0, 0, 0, 0, 0],
        &[15, 4, 3, 1, 9, 16],
        &[16, 1, 1],
    ] {
        let mut c = read_address();
        assert!(c.receive(input, 3).is_err());
        assert_eq!(c.addr, None);
    }
    assert!(reset().receive(&[14, 4, 1, 3, 12, 1], 0).is_err());
}

#[test]
fn stalled_command_and_partial_event_expire_across_tick_wrap() {
    let mut c = Controller::new(u32::MAX - 999);
    c.command().unwrap();
    assert!(!c.expired(1999, 1000));
    assert!(c.expired(2000, 1000));
    let mut c = ready();
    assert!(!c.expired(90_000, 1000));
    c.receive(&[14], u32::MAX - 999).unwrap();
    assert!(!c.expired(999, 1000));
    assert!(c.expired(1000, 1000));
}

#[test]
fn inquiry_rssi_handles_legacy_page_scan_mode_and_shorter_records() {
    let mut c = configure(0x40, 0, 1);
    assert!(c.inquiry(false, 3));
    assert_eq!(c.command().unwrap(), [1, 4, 5, 0x33, 0x8B, 0x9E, 8, 0]);
    c.receive(&[15, 4, 0, 1, 1, 4], 4).unwrap();
    // Two 15-byte records include the legacy page-scan-mode byte at offset 8.
    let legacy = [
        0x22, 31, 2, 1, 2, 3, 4, 5, 6, 1, 0, 2, 0x12, 0x34, 0x56, 1, 2, 0xc3, 7, 8, 9, 10, 11, 12,
        1, 0, 0, 0xaa, 0xbb, 0xcc, 3, 4, 0xe9,
    ];
    c.receive(&legacy, 5).unwrap();
    c.receive(
        &[
            0x22, 15, 1, 6, 5, 4, 3, 2, 1, 1, 0, 0x88, 0x44, 0x22, 5, 6, 0xcd,
        ],
        6,
    )
    .unwrap();
    RESULTS.with_borrow(|d| {
        assert_eq!(d.len(), 3);
        assert_eq!((d[0].class_of_device, d[0].rssi), (0x563412, -61));
        assert_eq!((d[1].class_of_device, d[1].rssi), (0xccbbaa, -23));
        assert_eq!((d[2].class_of_device, d[2].rssi), (0x224488, -51));
    });
}

#[test]
fn discovery_is_opt_in_and_handles_full_size_extended_events() {
    let mut c = configure(0x40, 1, 2);
    assert!(c.inquiry(false, 3));
    assert!(!c.inquiry(false, 4));
    assert_eq!(c.command().unwrap(), [1, 4, 5, 0x33, 0x8B, 0x9E, 8, 0]);
    c.receive(&[15, 4, 0, 1, 1, 4], 5).unwrap();
    assert_eq!(c.state, State::Inquiring);
    let mut event = [0; 257];
    event[..17].copy_from_slice(&[
        0x2F, 255, 1, 1, 2, 3, 4, 5, 6, 0, 0, 0x12, 0x34, 0x56, 0, 0, 0xF9,
    ]);
    event[17..23].copy_from_slice(&[5, 9, b'T', b'e', b's', b't']);
    for fragment in event.chunks(8) {
        c.receive(fragment, 6).unwrap();
    }
    RESULTS.with_borrow(|devices| {
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].rssi, -7);
        assert_eq!(devices[0].class_of_device, 0x563412);
        assert_eq!(&devices[0].name[..devices[0].name_len as usize], b"Test");
    });
    assert!(c.inquiry(true, 7));
    assert_eq!(c.command().unwrap(), [2, 4, 0]);
    c.receive(&[14, 4, 1, 2, 4, 0], 8).unwrap();
    assert_eq!(c.state, State::Ready);
}

#[test]
fn truncated_and_unsolicited_results_are_ignored() {
    let mut c = ready();
    let result = [2, 15, 1, 1, 2, 3, 4, 5, 6, 0, 0, 0, 0xAB, 0xCD, 0xEF, 0, 0];
    c.receive(&result, 3).unwrap();
    assert!(RESULTS.with_borrow(Vec::is_empty));
    assert!(c.inquiry(false, 4));
    c.command().unwrap();
    c.receive(&[15, 4, 0, 1, 1, 4], 5).unwrap();
    c.receive(&[2, 7, 1, 1, 2, 3, 4, 5, 6], 6).unwrap();
    assert!(RESULTS.with_borrow(Vec::is_empty));
    c.receive(&result, 7).unwrap();
    RESULTS.with_borrow(|d| assert_eq!(d[0].class_of_device, 0xEFCDAB));
    assert!(c.expired(15_005, 1000));
    c.receive(&[1, 1, 0], 8).unwrap();
    assert_eq!(c.state, State::Ready);
}

#[test]
fn inquiry_errors_allow_a_new_search_without_a_power_cycle() {
    let mut c = ready();
    assert!(c.inquiry(false, 4));
    c.command().unwrap();
    c.receive(&[15, 4, 12, 1, 1, 4], 5).unwrap();
    assert_eq!(c.state, State::InquiryFailed);
    assert!(!c.expired(9000, 1000));
    assert!(c.inquiry(false, 9001));
    c.command().unwrap();
    c.receive(&[15, 4, 0, 1, 1, 4], 9002).unwrap();
    c.receive(&[1, 1, 4], 9003).unwrap();
    assert_eq!(c.state, State::InquiryFailed);
    assert!(c.inquiry(false, 9004));
}

const PEER: BdAddr = BdAddr([2, 2, 3, 4, 5, 6]);

fn pairing(allow: bool, io: u8) -> Controller {
    let mut c = ready();
    assert!(c.pair(71, PEER, 3, allow));
    assert!(!c.inquiry(false, 3));
    assert_eq!(c.command().unwrap(), [0x56, 12, 1, 1]);
    c.receive(&[14, 4, 1, 0x56, 12, 0], 4).unwrap();
    assert_eq!(&c.command().unwrap()[..3], &[1, 12, 8]);
    c.receive(&[14, 4, 1, 1, 12, 0], 5).unwrap();
    assert_eq!(&c.command().unwrap()[3..9], &PEER.0);
    c.receive(
        &[15, 4, 0, 1, 5, 4, 3, 11, 0, 1, 0, 2, 2, 3, 4, 5, 6, 1, 0],
        6,
    )
    .unwrap();
    assert_eq!(c.command().unwrap(), [17, 4, 2, 1, 0]);
    c.receive(&[15, 4, 0, 1, 17, 4, 23, 6, 2, 2, 3, 4, 5, 6], 7)
        .unwrap();
    assert_eq!(c.command().unwrap(), [12, 4, 6, 2, 2, 3, 4, 5, 6]);
    c.receive(
        &[
            14, 10, 1, 12, 4, 0, 2, 2, 3, 4, 5, 6, 49, 6, 2, 2, 3, 4, 5, 6,
        ],
        8,
    )
    .unwrap();
    assert_eq!(c.command().unwrap(), [43, 4, 9, 2, 2, 3, 4, 5, 6, 1, 0, 1]);
    c.receive(
        &[
            14, 10, 1, 43, 4, 0, 2, 2, 3, 4, 5, 6, 50, 9, 2, 2, 3, 4, 5, 6, io, 0, 1,
        ],
        9,
    )
    .unwrap();
    c
}

#[test]
fn confirmation_belongs_to_peer_and_owner_and_needs_encryption() {
    let mut c = pairing(false, 1);
    let mut request = [51, 10, 9, 2, 3, 4, 5, 6, 123, 0, 0, 0];
    c.receive(&request, 10).unwrap();
    assert!(!c.session.as_mut().unwrap().decide(true, 11));
    request[2] = 2;
    for part in request.chunks(3) {
        c.receive(part, 12).unwrap();
    }
    assert!(c.command().is_none());
    let session = c.session.as_mut().unwrap();
    assert!(session.snapshot(72).is_none());
    assert_eq!(
        session.snapshot(71).unwrap(),
        [2, 2, 2, 3, 4, 5, 6, 0, 123, 0, 0, 0]
    );
    assert!(session.expired(3012, 100));
    assert!(session.decide(true, 13));
    assert!(!session.decide(true, 14));
    assert_eq!(c.command().unwrap(), [44, 4, 6, 2, 2, 3, 4, 5, 6]);
    c.receive(
        &[
            14, 10, 1, 44, 4, 0, 2, 2, 3, 4, 5, 6, 54, 7, 0, 2, 2, 3, 4, 5, 6,
        ],
        15,
    )
    .unwrap();
    let mut key = [0; 25];
    key[..8].copy_from_slice(&[24, 23, 2, 2, 3, 4, 5, 6]);
    key[24] = 8;
    c.receive(&key, 16).unwrap();
    assert!(c.command().is_none());
    c.receive(&[6, 3, 0, 1, 0], 17).unwrap();
    assert_eq!(c.command().unwrap(), [19, 4, 3, 1, 0, 1]);
    assert_eq!(c.session.as_ref().unwrap().snapshot(71).unwrap()[0], 5);
    c.receive(&[15, 4, 0, 1, 19, 4, 8, 4, 0, 1, 0, 2], 18)
        .unwrap();
    assert_eq!(c.session.as_ref().unwrap().snapshot(71).unwrap()[0], 6);
    c.receive(&[8, 4, 0, 1, 0, 0], 19).unwrap();
    assert_eq!(c.command().unwrap(), [6, 4, 3, 1, 0, 19]);
}

#[test]
fn reject_legacy_and_keyboard_downgrade_and_honor_cancellation() {
    let mut c = pairing(false, 3);
    c.receive(&[51, 10, 2, 2, 3, 4, 5, 6, 0, 0, 0, 0], 10)
        .unwrap();
    assert_eq!(c.command().unwrap(), [6, 4, 3, 1, 0, 19]);
    let mut c = pairing(true, 3);
    c.receive(&[51, 10, 2, 2, 3, 4, 5, 6, 0, 0, 0, 0], 10)
        .unwrap();
    assert_eq!(c.session.as_ref().unwrap().snapshot(71).unwrap()[0], 3);
    assert!(c.session.as_mut().unwrap().decide(false, 11));
    assert_eq!(c.command().unwrap(), [45, 4, 6, 2, 2, 3, 4, 5, 6]);
    let mut c = pairing(false, 2);
    c.receive(&[59, 10, 2, 2, 3, 4, 5, 6, 42, 0, 0, 0], 10)
        .unwrap();
    let msg = c.session.as_ref().unwrap().snapshot(71).unwrap();
    assert_eq!((msg[0], msg[8]), (4, 42));
    c.receive(&[22, 6, 2, 2, 3, 4, 5, 6], 11).unwrap();
    assert_eq!(c.command().unwrap(), [6, 4, 3, 1, 0, 19]);
}

#[test]
fn acl_boot_requires_both_channels_and_protocol_handshake() {
    use hci::ssp::acl::{Input, Link};
    fn acl(cid: u8, p: &[u8]) -> Vec<u8> {
        let mut b = vec![1, 32, (4 + p.len()) as u8, 0, p.len() as u8, 0, cid, 0];
        b.extend_from_slice(p);
        b
    }
    let mouse = acl(65, &[0xa1, 2, 1, 7, 0xf1]);
    let keys = acl(65, &[0xa1, 1, 0, 0, 4, 0, 0, 0, 0, 0]);
    for kind in [1, 2, 3] {
        let mut l = Link::new(1, kind, 0);
        assert!(l.receive(&keys).is_err());
        assert!(l.expired(1001, 100));
        for n in 0..2 {
            let id = 1 + 2 * n;
            let tx = l.next().unwrap();
            assert_eq!(tx[8..16], [2, id, 4, 0, 17 + 2 * n, 0, 64 + n, 0]);
            assert!(l
                .receive(&acl(1, &[3, id, 8, 0, 128 + n, 0, 64 + n, 0, 0, 0, 0, 0]))
                .is_ok());
            l.completed(2);
            assert!(l.next().is_none());
            l.completed(1);
            assert_eq!(l.next().unwrap()[8], 4);
            l.completed(1);
            assert!(l.receive(&acl(1, &[4, 9, 4, 0, 64 + n, 0, 0, 0])).is_ok());
            assert_eq!(l.next().unwrap()[8], 5);
            l.completed(1);
            assert!(!l.ready());
            assert!(l
                .receive(&acl(1, &[5, id + 1, 6, 0, 64 + n, 0, 0, 0, 0, 0]))
                .is_ok());
        }
        assert_eq!(l.next().unwrap()[8], 0x70);
        assert!(!l.ready());
        assert!(l.receive(&acl(64, &[0])).is_ok());
        assert!(l.ready());
        assert_eq!(
            matches!(l.receive(&mouse), Ok(Some(Input::Mouse(7, -15, 0, 1)))),
            kind & 2 != 0
        );
        assert_eq!(
            matches!(l.receive(&keys),Ok(Some(Input::Keys(k))) if k[2]==4),
            kind & 1 != 0
        );
        for n in 0..keys.len() {
            assert!(l.receive(&keys[..n]).is_err());
        }
        let mut stale = keys.clone();
        stale[0] = 2;
        assert!(l.receive(&stale).is_err());
    }
}

#[test]
fn avdtp_rejects_malformed_and_unsupported_capabilities() {
    use hci::ssp::avdtp::{Sink, State};
    let mut s = Sink::new();
    assert!(s.receive(&[0x22, 1, 4, 8]).is_none()); // wrong transaction
    assert!(s.receive(&[0x12, 1, 6, 8, 8, 0]).is_none()); // busy and source
    s.receive(&[0x12, 1, 4, 8, 8, 8]).unwrap();
    assert!(s.receive(&[0x22, 2, 1, 0, 7, 6, 0]).is_none());
    s.receive(&[0x22, 2, 1, 0, 7, 6, 0, 0, 0x2f, 0xff, 2, 53])
        .unwrap();
    let mut cmd = [0; 16];
    assert_eq!(s.command(&mut cmd), Some(3));
    assert_eq!(cmd[..3], [0x30, 2, 8]);
    s.receive(&[0x32, 2, 1, 0, 7, 6, 0, 0, 0x3f, 0xff, 2, 53])
        .unwrap();
    assert!(s.state == State::Offered);
    assert_eq!(s.command(&mut cmd), None); // cannot auto-route on pairing
}

#[test]
fn avdtp_requires_consent_before_streaming_and_tracks_credits() {
    use hci::ssp::acl::{Link, AUDIO};
    use hci::ssp::avdtp::State;
    let mut l = Link::new(1, AUDIO, 0);
    let response = |l: &mut Link, cid: u8, data: &[u8]| {
        let mut p = vec![1, 32, data.len() as u8 + 4, 0, data.len() as u8, 0, cid, 0];
        p.extend_from_slice(data);
        assert!(l.receive(&p).is_ok());
    };
    let channel = |l: &mut Link, i: u8| {
        let id = 1 + 2 * i;
        assert_eq!(l.next().unwrap()[12], 25);
        l.completed(1);
        response(l, 1, &[3, id, 8, 0, 128 + i, 0, 64 + i, 0, 0, 0, 0, 0]);
        assert_eq!(l.next().unwrap()[8], 4);
        l.completed(1);
        response(l, 1, &[5, id + 1, 6, 0, 64 + i, 0, 0, 0, 0, 0]);
        response(l, 1, &[4, 9, 4, 0, 64 + i, 0, 0, 0]);
        assert_eq!(l.next().unwrap()[8], 5);
        l.completed(1);
    };
    channel(&mut l, 0);
    assert_eq!(l.next().unwrap()[9], 1);
    l.completed(1);
    response(&mut l, 64, &[0x12, 1, 8, 8]);
    assert_eq!(l.next().unwrap()[9], 2);
    l.completed(1);
    response(&mut l, 64, &[0x22, 2, 1, 0, 7, 6, 0, 0, 0x3f, 0xff, 2, 53]);
    assert!(l.audio_state() == Some(State::Offered));
    assert!(l.next().is_none() && l.media(10).is_none());
    assert!(l.start_audio(11));
    assert!(!l.start_audio(12));
    assert_eq!(l.next().unwrap()[9], 3);
    l.completed(1);
    response(&mut l, 64, &[0x32, 3]);
    assert_eq!(l.next().unwrap()[9], 6);
    l.completed(1);
    response(&mut l, 64, &[0x42, 6]);
    channel(&mut l, 1);
    assert_eq!(l.next().unwrap()[9], 7);
    l.completed(1);
    assert!(l.media(12).is_none());
    response(&mut l, 64, &[0x52, 7]);
    assert_eq!(l.media(13), Some((1, 129)));
    l.completed(2);
    assert!(l.media(14).is_none());
    assert!(l.expired(2014, 1000));
    l.completed(1);
    assert!(!l.expired(2015, 1000));
    assert_eq!(l.media(2016), Some((1, 129)));
}

#[test]
fn reconnect_uses_only_the_saved_peer_and_requires_fresh_controller_authentication() {
    use hci::ssp::Session;
    let local = BdAddr([1, 2, 3, 4, 5, 6]);
    let remote = BdAddr([2, 2, 3, 4, 5, 6]);
    let mut s = Session::new(73, remote, 0, false);
    assert!(!s.restore(1, false, &[1; 16])); // no keyboard downgrade
    assert!(!s.restore(1, true, &[0; 16]));
    assert!(s.restore(1, true, &[7; 16]));
    let mut out = [0u8; 30];
    assert!(!s.export(73, local, &mut out));
    assert_eq!(s.command().unwrap(), [86, 12, 1, 1]);
    s.response(0x0c56, true, &[1, 86, 12, 0], 1);
    s.command().unwrap();
    s.response(0x0c01, true, &[1, 1, 12, 0], 2);
    s.command().unwrap();
    s.response(0x0405, false, &[0, 1, 5, 4], 3);
    s.event(3, &[0, 1, 0, 2, 2, 3, 4, 5, 6, 1, 0], 4);
    s.command().unwrap();
    s.response(0x0411, false, &[0, 1, 17, 4], 5);
    s.event(0x17, &[9; 6], 6);
    assert!(s.command().is_none());
    s.event(0x17, &remote.0, 7);
    let response = s.command().unwrap();
    assert_eq!(response[..3], [11, 4, 22]);
    assert!(response[3..9] == remote.0 && response[9..] == [7; 16]);
    s.response(0x040b, true, &[1, 11, 4, 0, 2, 2, 3, 4, 5, 6], 8);
    assert!(s.command().is_none());
    s.event(6, &[0, 1, 0], 9);
    assert_eq!(s.command().unwrap(), [19, 4, 3, 1, 0, 1]);
    s.response(0x0413, false, &[0, 1, 19, 4], 10);
    s.event(8, &[0, 1, 0, 2], 11);
    assert_eq!(s.command().unwrap(), [8, 20, 2, 1, 0]);
    assert!(!s.export(73, local, &mut out));
    s.response(0x1408, true, &[1, 8, 20, 0, 1, 0, 16], 12);
    assert!(!s.export(74, local, &mut out));
    assert!(s.export(73, local, &mut out));
    assert!(out[..6] == local.0 && out[6..12] == remote.0 && out[14..] == [7; 16]);
    s.close(13);
    assert!(!s.export(73, local, &mut out));
}

#[test]
fn switch_never_uses_the_local_controller_as_a_peer() {
    let mut c = ready();
    assert!(!c.pair(71, c.addr.unwrap(), 3, false));
    assert!(c.session.is_none());
    assert!(c.command().is_none());
    assert!(c.pair(71, BdAddr([9, 2, 3, 4, 5, 6]), 4, false));
}
