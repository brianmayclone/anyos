//! Links of USB 3 ports that got stuck (xHCI 4.19.1.2, USB 3.2 section 7.5).
//! Such a port may show no device at all until it gets a warm reset.

pub(super) const WARM_RESET: u32 = 1 << 31;
/// Look for a device again. Write this together with the bit that permits it.
pub(super) const DETECT: u32 = 5 << 5 | 1 << 16;
const DISABLED: u32 = 4;
const POLLING: u32 = 7;
const COLD_ATTACH: u32 = 1 << 24;
const INACTIVE: u32 = 6;
const COMPLIANCE: u32 = 10;

pub(super) fn state(portsc: u32) -> u32 {
    (portsc >> 5) & 15
}

/// Link training failed, or a device was attached while the port had no
/// clock. A USB 2 port reports neither.
pub(super) fn stuck(portsc: u32) -> bool {
    portsc != u32::MAX && (portsc & COLD_ATTACH != 0 || matches!(state(portsc), INACTIVE | COMPLIANCE))
}

/// These two are for USB 3 ports only. A USB 2 port trains no link.
pub(super) fn switched_off(portsc: u32) -> bool {
    portsc != u32::MAX && portsc & 1 == 0 && state(portsc) == DISABLED
}

/// Some Intel controllers hang there without saying so. Good links take some
/// 100 ms at most.
pub(super) fn endless_training(portsc: u32) -> bool {
    portsc != u32::MAX && portsc & 1 == 0 && state(portsc) == POLLING
}

/// Ports of a Supported Protocol capability, if it describes USB 3
pub(super) fn usb3_ports(head: u32, range: u32) -> u32 {
    let (first, count) = (range & 0xff, range >> 8 & 0xff);
    if head & 0xff != 2 || head >> 24 != 3 || first == 0 || first > 32 {
        return 0;
    }
    ((1u64 << count.min(33 - first)) - 1 << (first - 1)) as u32
}

/// Packet size of the control endpoint as named by the device
pub(super) fn packet_size(psi: u32, descriptor: &[u8]) -> Option<u16> {
    if descriptor.len() < 8 || descriptor[1] != 1 {
        return None;
    }
    match (psi, descriptor[7]) {
        (4..=15, 9) => Some(512),
        (3, 64) => Some(64),
        (2, 8) => Some(8),
        (1, n @ (8 | 16 | 32 | 64)) => Some(u16::from(n)),
        _ => None,
    }
}

/// The reset an attempt to find the device starts with. A USB 3 device is
/// ready after link training, so its first attempt needs none.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reset {
    None,
    Port,
    Warm,
}

pub(super) fn reset(portsc: u32, enabled: bool, super_speed: bool, attempts: u8) -> Reset {
    if stuck(portsc) || (super_speed && attempts > 1) {
        Reset::Warm
    } else if enabled && super_speed {
        Reset::None
    } else {
        Reset::Port
    }
}

/// A USB 1 or 2 device first gets the question of Windows. Two of the later
/// attempts leave it out, for the devices that only know the plain way.
pub(super) fn greets(super_speed: bool, attempts: u8) -> bool {
    !super_speed && !matches!(attempts, 3 | 20)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_usb3_ports_get_a_warm_reset() {
        assert!(stuck(10 << 5) && stuck(6 << 5) && stuck(5 << 5 | COLD_ATTACH));
        // No device, a working link, and a controller that is gone
        assert!(!stuck(5 << 5) && !stuck(3) && !stuck(u32::MAX));
        assert_eq!(reset(3, true, true, 1), Reset::None);
        assert_eq!(reset(3, true, true, 2), Reset::Warm);
        assert_eq!(reset(1, false, true, 1), Reset::Port);
        assert_eq!(reset(1 | 6 << 5, false, true, 1), Reset::Warm);
        assert_eq!(reset(3, true, false, 5), Reset::Port);
    }

    #[test]
    fn usb3_ports_that_see_nothing() {
        assert!(switched_off(4 << 5 | 1 << 9) && !switched_off(5 << 5) && !switched_off(4 << 5 | 1));
        assert!(endless_training(7 << 5) && !endless_training(7 << 5 | 1) && !endless_training(u32::MAX));
        // Skylake: 16 USB 2 ports, then 10 with USB 3
        assert_eq!(usb3_ports(0x0200_0002, 0x1001), 0);
        assert_eq!(usb3_ports(0x0300_0002, 0x0a11), 0x03ff_0000);
        assert_eq!(usb3_ports(0x0310_0002, 0xff20), 1 << 31);
        assert_eq!(usb3_ports(0x0300_0002, 0x2001), u32::MAX);
        assert_eq!(usb3_ports(0x0300_0002, 0x0100), 0);
        assert_eq!(usb3_ports(0x0300_0001, 0x0a11), 0);
    }

    #[test]
    fn only_possible_packet_sizes() {
        let d = |n| [18, 1, 0, 2, 0, 0, 0, n];
        assert_eq!(packet_size(1, &d(64)), Some(64));
        assert_eq!(packet_size(1, &d(9)), None);
        assert_eq!(packet_size(3, &d(8)), None);
        assert_eq!(packet_size(4, &d(9)), Some(512));
        assert_eq!(packet_size(3, &d(64)[..7]), None);
        assert_eq!(packet_size(3, &[18, 0, 0, 2, 0, 0, 0, 64]), None);
    }

    #[test]
    fn a_usb2_device_is_asked_in_both_ways() {
        // The attempts of RootPort::scan
        let ways = [1, 2, 3, 10, 20, 40].map(|n| greets(false, n));
        assert_eq!(ways, [true, true, false, true, false, true]);
        assert!(![1, 2, 3, 10].iter().any(|&n| greets(true, n)));
    }
}
