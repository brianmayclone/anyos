//! DMTF DSP0134, entry points and structures 16/17. Shared by the UEFI
//! loader and the legacy BIOS path. All firmware pointers stay with callers.
pub const MEMORY_TAG: u8 = 0xd1;
pub const HEADER_V2: usize = 31;
pub const HEADER_V3: usize = 24;
const MAX_TABLE: usize = 1024 * 1024;
const MAX_DEVICES: usize = 512;
pub const MAX_CAPACITY_KIB: u64 = MAX_DEVICES as u64 * 0x7fff_ffff * 1024;
pub const ROM_START: u64 = 0xf0000;

/// Legacy entry points are 16-byte aligned in the last 64 KiB below 1 MiB.
/// Never follow addresses into arbitrary reserved memory or PCI apertures.
pub fn legacy_rom(rom: &[u8]) -> Option<(u64, Location)> {
    let rom = rom.get(..0x10000)?;
    for marker in [b"_SM3_".as_slice(), b"_SM_".as_slice()] {
        for offset in (0..rom.len()).step_by(16) {
            let header = &rom[offset..];
            if header.starts_with(marker) {
                if let Some(kib) = installed_kib(header, |address, length| {
                    let start = usize::try_from(address.checked_sub(ROM_START)?).ok()?;
                    rom.get(start..start.checked_add(length)?)
                }) {
                    return Some((kib, locate(header)?));
                }
            }
        }
    }
    None
}

fn word(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn dword(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn checksum(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)) == 0
}

/// Where the structure table is, as told by a checked entry point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub address: u64,
    pub length: usize,
    /// Major, minor and DMI revision in the low three bytes.
    pub version: u32,
    count: Option<usize>,
}

/// Handoff record at the end of the boot information page, independent of the
/// tag. The loader always writes it; no signature means that there is no table.
pub const OFFSET: usize = 4096 - core::mem::size_of::<Handoff>();
const SIGNATURE: u32 = u32::from_le_bytes(*b"SMB1");

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Handoff {
    signature: u32,
    version: u32,
    address: u64,
    length: u32,
    check: u32,
}

impl Handoff {
    pub fn new(location: Option<Location>) -> Self {
        let mut record = Self { signature: 0, version: 0, address: 0, length: 0, check: 0 };
        if let Some(l) = location {
            record = Self { signature: SIGNATURE, version: l.version, address: l.address, length: l.length as u32, check: 0 };
            record.check = record.sum();
        }
        record
    }

    fn sum(&self) -> u32 {
        !(self.version ^ self.address as u32 ^ (self.address >> 32) as u32 ^ self.length.rotate_left(16))
    }

    pub fn location(&self) -> Option<Location> {
        let length = self.length as usize;
        (self.signature == SIGNATURE && self.check == self.sum() && self.address != 0
            && (6..=MAX_TABLE).contains(&length)
            && self.address.checked_add(length as u64).is_some())
            .then_some(Location { address: self.address, length, version: self.version, count: None })
    }
}

/// Validate an SMBIOS 2 or 3 entry point.
pub fn locate(header: &[u8]) -> Option<Location> {
    let (address, length, count, version) = if header.starts_with(b"_SM3_") {
        let h = header.get(..HEADER_V3)?;
        if h[6] as usize != HEADER_V3 || h[7] != 3 || !checksum(h) {
            return None;
        }
        (
            u64::from_le_bytes(h[16..24].try_into().ok()?),
            dword(h, 12)? as usize,
            None,
            [h[7], h[8], 0, 0],
        )
    } else {
        let h = header.get(..HEADER_V2)?;
        if !h.starts_with(b"_SM_")
            || h[5] as usize != HEADER_V2
            || h[6] < 2
            || !checksum(h)
            || &h[16..21] != b"_DMI_"
            || !checksum(&h[16..])
        {
            return None;
        }
        (
            dword(h, 24)? as u64,
            word(h, 22)? as usize,
            Some(word(h, 28)? as usize),
            [h[6], h[7], h[30], 0],
        )
    };
    if address == 0 || !(6..=MAX_TABLE).contains(&length) {
        return None;
    }
    address.checked_add(length as u64)?;
    Some(Location { address, length, version: u32::from_le_bytes(version), count })
}

pub fn installed_kib<'a>(
    header: &[u8],
    resolve: impl FnOnce(u64, usize) -> Option<&'a [u8]>,
) -> Option<u64> {
    let Location { address, length, count, .. } = locate(header)?;
    let table = resolve(address, length)?.get(..length)?;
    let mut arrays = [(0u16, false, 0u16); 64];
    let mut n = 0;
    // Do not assume array records precede their devices.
    visit(table, count, |record| {
        if record[0] == 16 {
            let handle = word(record, 2)?;
            if arrays[..n].iter().any(|a| a.0 == handle) || record.len() < 15 {
                return None;
            }
            // Use 03h denotes system memory. Exclude video/cache arrays.
            let system = record[5] == 3;
            let slots = word(record, 13)?;
            if system && slots == 0 {
                return None;
            }
            *arrays.get_mut(n)? = (handle, system, slots);
            n += 1;
        }
        Some(())
    })?;
    let arrays = &mut arrays[..n];
    let mut devices = [0u16; MAX_DEVICES];
    let mut used = 0;
    let mut total = 0u64;
    visit(table, count, |record| {
        if record[0] == 17 {
            let handle = word(record, 2)?;
            if devices[..used].contains(&handle) || arrays.iter().any(|a| a.0 == handle) {
                return None;
            }
            *devices.get_mut(used)? = handle;
            used += 1;
            let parent = word(record, 4)?;
            let array = arrays.iter_mut().find(|a| a.0 == parent)?;
            if array.1 {
                array.2 = array.2.checked_sub(1)?;
                total = total.checked_add(device_kib(record)?)?;
            }
        }
        Some(())
    })?;
    (total != 0 && arrays.iter().all(|a| !a.1 || a.2 == 0)).then_some(total)
}

fn device_kib(record: &[u8]) -> Option<u64> {
    if record.len() < 0x15 {
        return None;
    }
    match word(record, 12)? {
        0 => Some(0),            // empty socket
        0xffff | 0x8000 => None, // unknown or invalid
        0x7fff => {
            let mib = dword(record, 28)?;
            (0x7fff..=0x7fff_ffff)
                .contains(&mib)
                .then_some(mib as u64 * 1024)
        }
        size if size & 0x8000 != 0 => Some((size & 0x7fff) as u64),
        mib => Some(mib as u64 * 1024),
    }
}

fn visit(
    mut rest: &[u8],
    count: Option<usize>,
    mut process: impl FnMut(&[u8]) -> Option<()>,
) -> Option<()> {
    for index in 1..=u16::MAX as usize {
        let length = *rest.get(1)? as usize;
        if length < 4 {
            return None;
        }
        let (record, strings) = rest.split_at_checked(length)?;
        let end = strings.windows(2).position(|w| w == [0, 0])? + 2;
        rest = &strings[end..];
        if record[0] == 127 {
            // SMBIOS 3 advertises a maximum, SMBIOS 2 gives the exact size.
            return (length == 4
                && end == 2
                && count.is_none_or(|n| index == n && rest.is_empty()))
            .then_some(());
        }
        process(record)?;
    }
    None
}
