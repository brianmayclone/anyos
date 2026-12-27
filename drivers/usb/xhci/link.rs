//! Links of USB 3 ports that got stuck (xHCI 4.19.1.2, USB 3.2 section 7.5).
//! Such a port may show no device at all until it gets a warm reset.

pub(super) const WARM_RESET: u32 = 1 << 31;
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

/// Every second attempt first asks a USB 1 or 2 device in the way of Windows.
pub(super) fn greets(super_speed: bool, attempts: u8) -> bool {
    !super_speed && attempts != 0 && attempts % 2 == 0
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
    fn a_usb2_device_is_asked_in_both_ways() {
        // The attempts of RootPort::scan
        let ways = [1, 2, 3, 10, 20, 40].map(|n| greets(false, n));
        assert_eq!(ways, [false, true, false, true, true, true]);
        assert!(![1, 2, 3, 10].iter().any(|&n| greets(true, n)));
    }
}
