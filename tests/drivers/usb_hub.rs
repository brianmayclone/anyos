// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/usb_hub.rs
#[derive(Debug, Clone, Copy, PartialEq)]
enum UsbSpeed {
    Low,
    Full,
    High,
    Super,
}

#[path = "../../drivers/usb/hub/protocol.rs"]
mod protocol;
#[path = "../../drivers/usb/xhci/topology.rs"]
mod topology;
#[path = "../../drivers/usb/xhci/link.rs"]
mod link;

#[test]
fn superspeed_reset_requires_power_and_a_usable_link() {
    use protocol::downstream;
    use UsbSpeed::{Full, High, Super};

    for link in 0..16 {
        let status = 3 | (link << 5);
        assert_eq!(downstream(Super, status), None, "unpowered link {link}");
        let expected = (link <= 2).then_some(Super);
        assert_eq!(downstream(Super, status | 0x200), expected, "link {link}");
    }
    for fault in [0x200, 0x201, 0x202, 0x20b, 0x213, 0xffff] {
        assert_eq!(downstream(Super, fault), None);
    }
    // Bit 8 is the USB 2 power bit, but belongs to the USB 3 link state.
    assert_eq!(downstream(High, 0x103), Some(Full));
    assert_eq!(downstream(Super, 0x103), None);
}

#[test]
fn usb2_reset_requires_a_powered_port_in_normal_operation() {
    use protocol::downstream;
    use UsbSpeed::{Full, High, Low};

    for hub in [Full, High] {
        let high = (hub == High).then_some(High);
        for (bits, expected) in [(0, Some(Full)), (0x200, Some(Low)), (0x400, high), (0x600, None)] {
            let ready = 0x103 | bits;
            assert_eq!(downstream(hub, ready), expected);
            assert_eq!(downstream(hub, ready | 0x1000), expected, "indicator");
            assert_eq!(downstream(hub, ready & !0x100), None, "unpowered");
            assert_eq!(downstream(hub, ready | 4), None, "suspended");
            assert_eq!(downstream(hub, ready | 0x800), None, "test mode");
        }
    }
}

#[test]
fn usb2_descriptor_allows_short_legacy_power_mask() {
    use protocol::descriptor;
    use UsbSpeed::{Full, High};

    for hub in [Full, High] {
        assert_eq!(protocol::request(hub), (0x2900, 8));
        for ports in 1..=15 {
            let minimum = if ports <= 7 { 9 } else { 10 };
            let mut prefix = [minimum, 0x29, ports, 0, 0, 10, 0, 0];
            assert_eq!(descriptor(hub, &prefix), Some((ports, 10, 0)));
            assert_eq!(descriptor(hub, &prefix[..7]), None);
            prefix[0] = if ports <= 7 { 9 } else { 11 };
            assert_eq!(descriptor(hub, &prefix), Some((ports, 10, 0)));
            prefix[0] = minimum - 1;
            assert_eq!(descriptor(hub, &prefix), None, "ports {ports}");
        }
    }
}

#[test]
fn eight_port_full_speed_descriptor_prefix() {
    let reply = [0x0a, 0x29, 8, 0x0a, 0, 1, 0, 0];
    assert_eq!(protocol::descriptor(UsbSpeed::Full, &reply), Some((8, 1, 0)));
}
