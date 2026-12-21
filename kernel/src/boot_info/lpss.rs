//! Read-only LPSS resource observation at UEFI handoff.
//! The kernel must independently check ownership and resource conflicts
//! before restoring a BAR that firmware clears during ExitBootServices.
pub const TAG: u8 = 0xd3;
pub const OFFSET: usize = 256;
const SIGNATURE: u32 = u32::from_le_bytes(*b"LPB1");
const DEVICE_ID: u32 = 0x51e8_8086;
const BDF: u32 = 0x15 << 3;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    signature: u32,
    id: u32,
    bdf: u32,
    command_status: u32,
    low: u32,
    high: u32,
}

const _: () = assert!(OFFSET + core::mem::size_of::<Snapshot>() <= 4096);

impl Snapshot {
    pub fn sample(mut read: impl FnMut(u8) -> Option<u32>) -> Option<Self> {
        let mut sample = || Some(Self {
            signature: SIGNATURE,
            id: read(0)?,
            bdf: BDF,
            command_status: read(4)?,
            low: read(0x10)?,
            high: read(0x14)?,
        });
        let first = sample()?;
        if first != sample()? {
            return None;
        }
        first.address()?;
        Some(first)
    }

    pub fn address(&self) -> Option<u64> {
        if self.signature != SIGNATURE
            || self.id != DEVICE_ID
            || self.bdf != BDF
            || self.command_status == u32::MAX
            || self.command_status as u16 == u16::MAX
            || self.low & 15 != 4
        {
            return None;
        }
        let address = (u64::from(self.high) << 32) | u64::from(self.low & !15);
        (address >= 0x100000 && address & 4095 == 0 && address < 1 << 52)
            .then_some(address)
    }
}

/// EFI PCI I/O GetBarAttributes returns an ACPI QWORD address-space
/// descriptor for BAR0 followed by an End Tag. Require a single memory
/// window of the expected size with identity host/PCI address translation.
pub fn resource_matches(descriptor: &[u8], address: u64) -> bool {
    if descriptor.len() != 48
        || descriptor[..4] != [0x8a, 0x2b, 0, 0]
        || descriptor[46] != 0x79
    {
        return false;
    }
    let read = |offset: usize| {
        u64::from_le_bytes(descriptor[offset..offset + 8].try_into().unwrap())
    };
    read(14) == address && read(30) == 0 && read(38) == 4096
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_config(off: u8) -> Option<u32> {
        match off {
            0 => Some(DEVICE_ID),
            4 => Some(0x0010_0002),
            0x10 => Some(0xfe04_0004),
            0x14 => Some(1),
            _ => None,
        }
    }

    #[test]
    fn resource_must_describe_exact_memory_window() {
        let mut descriptor = [0u8; 48];
        descriptor[..4].copy_from_slice(&[0x8a, 0x2b, 0, 0]);
        descriptor[14..22].copy_from_slice(&0x1_fe04_0000u64.to_le_bytes());
        descriptor[38..46].copy_from_slice(&4096u64.to_le_bytes());
        descriptor[46] = 0x79;
        assert!(resource_matches(&descriptor, 0x1_fe04_0000));
        assert!(!resource_matches(&descriptor, 0xfe04_0000));
        for byte in [0, 1, 3, 30, 39, 46] {
            let mut bad = descriptor;
            bad[byte] ^= 1;
            assert!(!resource_matches(&bad, 0x1_fe04_0000));
        }
        assert!(!resource_matches(&descriptor[..46], 0x1_fe04_0000));
    }

    #[test]
    fn captures_stable_64_bit_bar() {
        let snapshot = Snapshot::sample(read_config).unwrap();
        assert_eq!(snapshot.address(), Some(0x1_fe04_0000));
    }

    #[test]
    fn rejects_changing_invalid_or_unassigned_bar() {
        for low in [4, 0xfe04_0000, 0xfe04_0104, 0xffff_ffff] {
            assert!(Snapshot::sample(|off| match off {
                0x10 => Some(low),
                0x14 => Some(0),
                _ => read_config(off),
            }).is_none());
        }
        let mut count = 0;
        assert!(Snapshot::sample(|off| {
            if off == 0x10 {
                count += 1;
                return Some(0xfe04_0004 + count * 4096);
            }
            read_config(off)
        }).is_none());
    }

    #[test]
    fn rejects_wrong_identity_or_command() {
        for off in [0, 4] {
            assert!(Snapshot::sample(|r| if r == off {
                Some(u32::MAX)
            } else {
                read_config(r)
            }).is_none());
        }
        let mut snapshot = Snapshot::sample(read_config).unwrap();
        snapshot.signature = 0;
        assert_eq!(snapshot.address(), None);
    }
}
