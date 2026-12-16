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

fn ready() -> Controller {
    let mut c = read_address();
    c.receive(ADDRESS, 2).unwrap();
    assert_eq!(c.state, State::Ready);
    assert!(c.command().is_none());
    c
}

#[test]
fn headers_and_payloads_can_split_at_any_byte() {
    for split in 0..ADDRESS.len() {
        let mut c = read_address();
        c.receive(&ADDRESS[..split], 5).unwrap();
        assert_eq!(c.addr, None);
        c.receive(&ADDRESS[split..], 6).unwrap();
        assert_eq!(c.addr, Some(BdAddr([1, 2, 3, 4, 5, 6])));
        assert!(c.command().is_none(), "must not enable scans or visibility");
    }
}

#[test]
fn commands_follow_credits_and_matching_replies_only() {
    let mut c = reset();
    c.receive(ADDRESS, 1).unwrap();
    assert_eq!(c.state, State::Resetting);
    c.receive(&[14, 4, 0, 3, 12, 0], 2).unwrap();
    assert_eq!(c.state, State::ReadingAddress);
    assert!(c.command().is_none());
    // Unrelated event followed by a credit-only command complete.
    c.receive(&[0xFF, 1, 42, 14, 3, 1, 0, 0], 3).unwrap();
    assert_eq!(c.command().unwrap(), [9, 16, 0]);
    assert!(c.command().is_none());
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
fn discovery_is_opt_in_and_handles_full_size_extended_events() {
    let mut c = ready();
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
