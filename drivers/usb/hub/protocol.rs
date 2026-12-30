// SPDX-License-Identifier: MIT
//! Hub class descriptor and port state shared by USB 2 and SuperSpeed.
use super::UsbSpeed;

pub(super) fn request(speed: UsbSpeed) -> (u16, u16) {
    if speed == UsbSpeed::Super {
        (0x2a00, 12)
    } else {
        (0x2900, 8)
    }
}

pub(super) fn descriptor(speed: UsbSpeed, data: &[u8]) -> Option<(u8, u8, u8)> {
    let (kind, len) = request(speed);
    if data.len() < len as usize
        || data[0] < len as u8
        || data[1] != (kind >> 8) as u8
        || !(1..=15).contains(&data[2])
    {
        return None;
    }
    if speed != UsbSpeed::Super {
        // Require space for DeviceRemovable including bit zero. Some hubs
        // declare only one byte for the trailing legacy PortPwrCtrlMask.
        // We use neither map and request only the eight-byte prefix.
        let removable_bytes = 1 + data[2] / 8;
        if data[0] < 7 + removable_bytes + 1 {
            return None;
        }
    }
    Some((data[2], data[5], (data[3] >> 5) & 3))
}

pub(super) fn downstream(speed: UsbSpeed, status: u16) -> Option<UsbSpeed> {
    // Must still be connected and enabled, out of reset, no over-current.
    if status & 0x1b != 3 {
        return None;
    }
    // SuperSpeed hubs expose a separate USB 2 companion. Bit 9 is
    // power on this side, not a Low-Speed indication.
    if speed == UsbSpeed::Super {
        // USB 3 wPortStatus (Table 10-10). Only U0 and its two shallow
        // low-power states allow traffic without an explicit resume.
        let powered = status & 0x0200 != 0;
        let link = (status >> 5) & 0xf;
        return (powered && link <= 2).then_some(UsbSpeed::Super);
    }
    // USB 2 wPortStatus uses bit 8 for power. A suspended port or
    // a port in test mode cannot serve normal control transfers.
    let powered = status & 0x0100 != 0;
    let suspended_or_testing = status & (0x0004 | 0x0800) != 0;
    if !powered || suspended_or_testing {
        return None;
    }
    match (status >> 9) & 3 {
        0 => Some(UsbSpeed::Full),
        1 => Some(UsbSpeed::Low),
        2 if speed == UsbSpeed::High => Some(UsbSpeed::High),
        _ => None,
    }
}

/// Packet size of the control endpoint, from the first bytes of the device
/// descriptor. None if this speed does not allow it.
pub(super) fn packet_size(speed: UsbSpeed, descriptor: &[u8]) -> Option<u16> {
    if descriptor.len() < 8 || descriptor[1] != 1 {
        return None;
    }
    match (speed, descriptor[7]) {
        (UsbSpeed::High, 64) | (UsbSpeed::Low, 8) | (UsbSpeed::Full, 8 | 16 | 32 | 64) => Some(descriptor[7].into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use UsbSpeed::*;

    #[test]
    fn the_packet_size_has_to_fit_the_speed() {
        let named = |speed, size| packet_size(speed, &[18, 1, 0, 2, 0, 0, 0, size]);
        assert_eq!([8, 16, 32, 64].map(|n| named(Full, n)), [Some(8), Some(16), Some(32), Some(64)]);
        assert_eq!((named(High, 64), named(Low, 8)), (Some(64), Some(8)));
        assert_eq!((named(High, 8), named(Low, 64), named(Full, 9), named(Full, 0)), (None, None, None, None));
        assert_eq!(packet_size(Full, &[18, 1, 0, 2, 0, 0, 0]), None);
        assert_eq!(packet_size(Full, &[9, 2, 0, 2, 0, 0, 0, 8]), None);
    }

    #[test]
    fn companion_ports_use_distinct_descriptors_and_speed_bits() {
        let ss = [12, 0x2a, 4, 0, 0, 20, 0, 0, 0, 0, 0, 0];
        let hs = [9, 0x29, 7, 0x60, 0, 50, 0, 0];
        assert_eq!(descriptor(Super, &ss), Some((4, 20, 0)));
        assert_eq!(descriptor(High, &hs), Some((7, 50, 3)));
        assert_eq!(descriptor(High, &ss), None);
        for n in 0..ss.len() {
            assert_eq!(descriptor(Super, &ss[..n]), None);
        }
        assert_eq!(downstream(Super, 0x203), Some(Super));
        assert_eq!(downstream(High, 0x303), Some(Low));
        assert_eq!(downstream(High, 0x503), Some(High));
        assert_eq!(downstream(Full, 0x103), Some(Full));
    }

    #[test]
    fn reject_invalid_ports_and_failed_resets() {
        for ports in [0, 16, 255] {
            assert_eq!(descriptor(High, &[9, 0x29, ports, 0, 0, 50, 0, 0]), None);
        }
        for state in [0, 1, 2, 0x13, 0xb, 0x603] {
            assert_eq!(downstream(High, state), None);
        }
    }
}
