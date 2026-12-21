// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/synaptics.rs -o /tmp/synaptics
#[derive(PartialEq)]
enum UsbSpeed {
    Full,
    High,
}
struct UsbEndpoint {
    address: u8,
    attributes: u8,
    max_packet_size: u16,
    interval: u8,
}
struct UsbInterface {
    number: u8,
    alternate: u8,
    class: u8,
    subclass: u8,
    protocol: u8,
    endpoints: Vec<UsbEndpoint>,
}
struct UsbDevice {
    vendor_id: u16,
    product_id: u16,
    speed: UsbSpeed,
    interfaces: Vec<UsbInterface>,
}
#[path = "../../drivers/usb/synaptics.rs"]
mod synaptics;
use synaptics::*;
fn dev() -> UsbDevice {
    let endpoints = [(0x81, 2, 64, 0), (0x83, 3, 8, 4), (1, 2, 64, 0)]
        .into_iter()
        .map(
            |(address, attributes, max_packet_size, interval)| UsbEndpoint {
                address,
                attributes,
                max_packet_size,
                interval,
            },
        )
        .collect();
    UsbDevice {
        vendor_id: 0x06cb,
        product_id: 0xbd,
        speed: UsbSpeed::Full,
        interfaces: vec![UsbInterface {
            number: 0,
            alternate: 0,
            class: 255,
            subclass: 0,
            protocol: 0,
            endpoints,
        }],
    }
}
#[test]
fn exact_interface_only() {
    let valid = |d: &UsbDevice| matches(d, &d.interfaces[0]);
    assert!(valid(&dev()));
    let changes: [fn(&mut UsbDevice); 11] = [
        |d| d.product_id = 0xbe,
        |d| d.vendor_id = 0x8086,
        |d| d.speed = UsbSpeed::High,
        |d| d.interfaces[0].number = 1,
        |d| d.interfaces[0].class = 3,
        |d| d.interfaces[0].alternate = 1,
        |d| d.interfaces[0].endpoints[1].interval = 3,
        |d| d.interfaces[0].endpoints[2].address = 0x81,
        |d| d.interfaces[0].endpoints[1].attributes = 2,
        |d| d.interfaces[0].endpoints[0].max_packet_size = 63,
        |d| d.interfaces.extend(dev().interfaces),
    ];
    for change in changes {
        let mut d = dev();
        change(&mut d);
        assert!(!valid(&d))
    }
}
#[test]
fn version_contains_no_serial() {
    assert_eq!(VERSION, 1);
    let mut packet = [0u8; 40];
    packet[6..10].copy_from_slice(&0x01020304u32.to_le_bytes());
    packet[10] = 10;
    packet[11] = 1;
    let want = Some(Firmware {
        major: 10,
        minor: 1,
        build: 0x01020304,
    });
    assert_eq!(firmware(&packet), want);
    packet[18..24].fill(0xcc);
    assert_eq!(firmware(&packet[..28]), want);
    for n in 0..28 {
        assert_eq!(firmware(&packet[..n]), None)
    }
    packet[0] = 1;
    assert_eq!(firmware(&packet), None);
    assert_eq!(firmware(&[0; 40]), None);
    assert_eq!(firmware(&[0; 41]), None);
}
#[test]
fn bounded_deadline_wrap_and_stalled_timer() {
    let mut q = Query::new(4);
    q.enter(Phase::Sending, u32::MAX - 99);
    assert!(!q.expired(899));
    assert!(q.expired(900));
    q.enter(Phase::Receiving, 901);
    for _ in 0..199 {
        assert!(!q.expired(901))
    }
    assert!(q.expired(901));
}
