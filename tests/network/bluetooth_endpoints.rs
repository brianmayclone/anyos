//! rustc --test --edition 2021 tests/network/bluetooth_endpoints.rs
#[path = "../../drivers/usb/bluetooth/endpoints.rs"]
mod endpoints;
use endpoints::hci;

#[derive(Clone, Copy)]
enum UsbSpeed {
    Low,
    Full,
    High,
    Super,
}

#[derive(Clone, Copy)]
struct UsbEndpoint {
    address: u8,
    attributes: u8,
    max_packet_size: u16,
    interval: u8,
}

struct UsbInterface {
    class: u8,
    subclass: u8,
    protocol: u8,
    alternate: u8,
    endpoints: Vec<UsbEndpoint>,
}

fn interface() -> UsbInterface {
    let endpoint = |address, attributes, max_packet_size, interval| UsbEndpoint {
        address,
        attributes,
        max_packet_size,
        interval,
    };
    UsbInterface {
        class: 0xe0,
        subclass: 1,
        protocol: 1,
        alternate: 0,
        endpoints: vec![
            endpoint(0x82, 2, 64, 0),
            endpoint(2, 2, 64, 0),
            endpoint(0x81, 3, 8, 1),
        ],
    }
}

#[test]
fn accepts_full_and_single_transaction_high_speed_hci() {
    let mut i = interface();
    let (event, rx, tx) = hci(&i, UsbSpeed::Full).unwrap();
    assert_eq!((event.address, rx, tx), (0x81, 0x82, 2));
    assert!(hci(&i, UsbSpeed::Low).is_none());
    assert!(hci(&i, UsbSpeed::Super).is_none());
    i.endpoints[2].max_packet_size = 1024;
    assert!(hci(&i, UsbSpeed::Full).is_none());
    i.endpoints[0].max_packet_size = 512;
    i.endpoints[1].max_packet_size = 512;
    assert!(hci(&i, UsbSpeed::High).is_some());
    i.endpoints[2].interval = 17;
    assert!(hci(&i, UsbSpeed::High).is_none());
    i.endpoints[2].interval = 1;
    i.endpoints[2].max_packet_size = 0x840;
    assert!(hci(&i, UsbSpeed::High).is_none());
}

#[test]
fn refuses_non_hci_classes_and_alternates() {
    for (class, protocol, alternate) in [(0xff, 1, 0), (0xe0, 3, 0), (0xe0, 1, 1)] {
        let i = UsbInterface {
            class,
            protocol,
            alternate,
            ..interface()
        };
        assert!(hci(&i, UsbSpeed::Full).is_none());
    }
}

#[test]
fn refuses_incomplete_ambiguous_and_invalid_endpoints() {
    let mut i = interface();
    i.endpoints.pop();
    assert!(hci(&i, UsbSpeed::Full).is_none());
    for address in [0x82, 0x80, 1, 0x91] {
        let mut i = interface();
        i.endpoints[2].address = address;
        assert!(hci(&i, UsbSpeed::Full).is_none());
    }
    let mut i = interface();
    i.endpoints[0].max_packet_size = 23;
    assert!(hci(&i, UsbSpeed::Full).is_none());
    let mut i = interface();
    i.endpoints.push(i.endpoints[0]);
    assert!(hci(&i, UsbSpeed::Full).is_none());
}
