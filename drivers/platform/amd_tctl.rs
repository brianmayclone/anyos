//! Temperature of AMD processors, as the processor reports it for its cooling
//! ("Tctl"). It lies in the host bridge, not in a model specific register.

/// Host bridge registers for the system management network
pub const SMN_INDEX: u8 = 0x60;
pub const SMN_DATA: u8 = 0x64;
const ZEN_TEMPERATURE: u32 = 0x0005_9800;

/// Where the value of a processor family lies
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Place {
    /// Address in the system management network
    Smn(u32),
    /// Register of device 18h, function 3
    Northbridge(u8),
}

/// `signature` is EAX of CPUID leaf 1.
pub fn family_model(signature: u32) -> (u32, u32) {
    let family = signature >> 8 & 15;
    let family = if family == 15 { 15 + (signature >> 20 & 255) } else { family };
    (family, signature >> 4 & 15 | signature >> 12 & 0xf0)
}

pub fn place(signature: u32) -> Option<Place> {
    match family_model(signature) {
        (0x17 | 0x19 | 0x1a, _) => Some(Place::Smn(ZEN_TEMPERATURE)),
        (0x12 | 0x14 | 0x16, _) | (0x15, 0..=0x5f) => Some(Place::Northbridge(0xa4)),
        // The sensor of family 10h is unreliable, others are older.
        _ => None,
    }
}

/// Tenths of a degree. `None` if the value cannot be a temperature.
pub fn temperature(signature: u32, raw: u32) -> Option<i32> {
    if raw == 0 || raw == u32::MAX {
        return None;
    }
    let (family, _) = family_model(signature);
    // The field counts from -49 degrees if one of these is set.
    let shifted = match family {
        0x17.. => raw & 1 << 19 != 0 || raw >> 16 & 3 == 3,
        0x15 => raw >> 16 & 3 == 3,
        _ => false,
    };
    let tenths = (raw >> 21) as i32 * 10 / 8 - if shifted { 490 } else { 0 };
    (-400..=1500).contains(&tenths).then_some(tenths)
}

#[cfg(test)]
mod tests {
    use super::*;
    const RYZEN_9950X: u32 = 0x00b4_0f40;

    #[test]
    fn families() {
        assert_eq!(family_model(RYZEN_9950X), (0x1a, 0x44));
        assert_eq!(family_model(0x0080_0f82), (0x17, 0x08));
        assert_eq!(place(RYZEN_9950X), Some(Place::Smn(0x59800)));
        assert_eq!(place(0x0060_0f20), Some(Place::Northbridge(0xa4)));
        assert_eq!(place(0x0010_0f43), None);
    }
    #[test]
    fn values() {
        // 124.625 on the shifted scale is 75.6 degrees.
        assert_eq!(temperature(RYZEN_9950X, 997 << 21 | 1 << 19), Some(756));
        assert_eq!(temperature(RYZEN_9950X, 997 << 21 | 3 << 16), Some(756));
        assert_eq!(temperature(RYZEN_9950X, 400 << 21), Some(500));
        assert_eq!(temperature(0x0070_0f01, 400 << 21 | 1 << 19), Some(500));
        assert_eq!(temperature(RYZEN_9950X, u32::MAX), None);
        assert_eq!(temperature(RYZEN_9950X, 0), None);
        assert_eq!(temperature(RYZEN_9950X, 2040 << 21), None);
    }
}
