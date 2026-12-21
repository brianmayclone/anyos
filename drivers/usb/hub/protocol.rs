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
        return Some(UsbSpeed::Super);
    }
    match (status >> 9) & 3 {
        0 => Some(UsbSpeed::Full),
        1 => Some(UsbSpeed::Low),
        2 => Some(UsbSpeed::High),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use UsbSpeed::*;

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
