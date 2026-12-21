//! Validate the Bluetooth USB HCI command/event and ACL transport.
//! Never infer HCI from a laptop model, vendor, or a bulk endpoint alone.
use super::{UsbEndpoint, UsbInterface, UsbSpeed};

pub(super) fn hci(iface: &UsbInterface, speed: UsbSpeed) -> Option<(UsbEndpoint, u8, u8)> {
    if (iface.class, iface.subclass, iface.protocol, iface.alternate) != (0xe0, 1, 1, 0)
        || !matches!(speed, UsbSpeed::Full | UsbSpeed::High)
        || iface.endpoints.len() != 3
    {
        return None;
    }
    let mut event = None;
    let mut input = None;
    let mut output = None;
    for &ep in &iface.endpoints {
        if ep.address & 0x70 != 0 || ep.address & 0x0f == 0 {
            return None;
        }
        let bytes = ep.max_packet_size;
        match (ep.attributes & 3, ep.address & 0x80) {
            (3, 0x80)
                if ep.interval > 0
                    && match speed {
                        UsbSpeed::Full => (1..=64).contains(&bytes),
                        // Single transaction only. High-bandwidth multipliers are
                        // encoded in bits 11..12 and need a different scheduling model.
                        UsbSpeed::High => ep.interval <= 16 && (1..=1024).contains(&bytes),
                        _ => false,
                    } =>
            {
                event = Some(ep)
            }
            (2, dir)
                if match speed {
                    UsbSpeed::Full => matches!(bytes, 8 | 16 | 32 | 64),
                    UsbSpeed::High => bytes == 512,
                    _ => false,
                } =>
            {
                if dir == 0 {
                    output = Some(ep.address)
                } else {
                    input = Some(ep.address)
                }
            }
            _ => return None,
        }
    }
    let event = event?;
    (event.address != input?).then_some((event, input?, output?))
}
