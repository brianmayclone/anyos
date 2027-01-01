//! ACPI MCFG validation and segment-zero PCIe configuration addressing.
extern crate alloc;
use alloc::vec::Vec;

pub const BUS_BYTES: u64 = 1 << 20;
const WINDOW_BYTES: u64 = 16 << 20;

#[derive(Debug, Clone, Copy)]
pub struct McfgSegment {
    pub base_address: u64,
    pub segment_group: u16,
    pub start_bus: u8,
    pub end_bus: u8,
}

/// SystemMemory aliases of PCI configuration space may only expose
/// conventional registers of a single function. Never fall through to
/// writable MMIO for partial overlaps.
#[derive(Debug, PartialEq)]
pub enum AmlRegion {
    Outside,
    Denied,
    Header,
}

impl McfgSegment {
    pub fn aml_region(&self, start: u64, end: u64) -> AmlRegion {
        let first = self.phys(self.start_bus);
        let limit = self.phys(self.end_bus) + BUS_BYTES;
        if end <= start {
            AmlRegion::Denied
        } else if end <= first || start >= limit {
            AmlRegion::Outside
        } else if self.segment_group == 0 && start >= first && (end <= (start & !4095) + 256
            // RPCF declares the whole function. Accesses remain header-only.
            || (start & 4095 == 0 && end - start == 4096)) {
            AmlRegion::Header
        } else {
            AmlRegion::Denied
        }
    }

    pub fn aml_read(addr: usize, len: usize, offset: usize, width: u8) -> bool {
        matches!(width, 1 | 2 | 4)
            && offset.checked_add(width as usize).is_some_and(|end| end <= len)
            && (addr + offset) % width as usize == 0
    }

    // MCFG always gives the base for bus zero, even for a partial range.
    fn phys(&self, bus: u8) -> u64 {
        self.base_address + u64::from(bus) * BUS_BYTES
    }
}

pub fn parse(bytes: &[u8]) -> Option<Vec<McfgSegment>> {
    if bytes.len() < 60
        || (bytes.len() - 44) % 16 != 0
        || &bytes[..4] != b"MCFG"
        || u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize != bytes.len()
        || bytes[36..44] != [0; 8]
        || bytes.iter().fold(0u8, |n, b| n.wrapping_add(*b)) != 0
    {
        return None;
    }
    let mut segments = Vec::new();
    for entry in bytes[44..].chunks_exact(16) {
        let s = McfgSegment {
            base_address: u64::from_le_bytes(entry[..8].try_into().ok()?),
            segment_group: u16::from_le_bytes(entry[8..10].try_into().ok()?),
            start_bus: entry[10],
            end_bus: entry[11],
        };
        if s.start_bus > s.end_bus
            || entry[12..] != [0; 4]
            || s.base_address == 0
            || s.base_address % BUS_BYTES != 0
            || s.base_address
                .checked_add((u64::from(s.end_bus) + 1) * BUS_BYTES)?
                > (1 << 52)
        {
            return None;
        }
        segments.push(s);
    }
    segments.sort_unstable_by_key(|s| s.phys(s.start_bus));
    for pair in segments.windows(2) {
        if pair[0].phys(pair[0].end_bus) >= pair[1].phys(pair[1].start_bus) {
            return None;
        }
    }
    segments.sort_unstable_by_key(|s| (s.segment_group, s.start_bus));
    for pair in segments.windows(2) {
        if pair[0].segment_group == pair[1].segment_group && pair[0].end_bus >= pair[1].start_bus {
            return None;
        }
    }
    Some(segments)
}

// The legacy PCI API has no segment argument. Never alias another group to zero.
pub fn buses(segments: &[McfgSegment]) -> impl Iterator<Item = (u8, u64)> + '_ {
    segments
        .iter()
        .filter(|s| s.segment_group == 0)
        .flat_map(|s| (s.start_bus..=s.end_bus).map(move |bus| (bus, s.phys(bus))))
        .take((WINDOW_BYTES / BUS_BYTES) as usize)
}

pub fn offset(device: u8, function: u8, reg: u16) -> Option<u64> {
    if device >= 32 || function >= 8 || reg >= 4096 || reg % 4 != 0 {
        return None;
    }
    Some((u64::from(device) << 15) | (u64::from(function) << 12) | u64::from(reg))
}

/// The end of an access by a driver. Beyond 256 bytes it may only read.
pub fn access_end(offset: u32, bytes: u32, write: bool) -> Option<u32> {
    offset.checked_add(bytes).filter(|end| *end <= if write { 256 } else { 4096 })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drivers_write_to_the_first_part_only() {
        assert_eq!(access_end(252, 4, true), Some(256));
        assert_eq!(access_end(252, 5, true), None);
        assert_eq!(access_end(256, 4, true), None);
        assert_eq!(access_end(256, 4, false), Some(260));
        assert_eq!(access_end(0, 4096, false), Some(4096));
        assert_eq!(access_end(4096, 1, false), None);
        assert_eq!(access_end(u32::MAX, 2, false), None);
    }
    #[test]
    fn aml_configuration_headers_only() {
        use AmlRegion::*;
        let seg = parse(&table(&[(0xc0000000, 0, 0, 255)])).unwrap()[0];
        assert_eq!(seg.aml_region(0xc00a3000, 0xc00a3100), Header);
        assert_eq!(seg.aml_region(0xcff00000, 0xcff00030), Header);
        assert_eq!(seg.aml_region(0xbfffffff, 0xc0000001), Denied);
        assert_eq!(seg.aml_region(0xc00000ff, 0xc0000101), Denied);
        assert_eq!(seg.aml_region(0xc0000fff, 0xc0001001), Denied);
        assert_eq!(seg.aml_region(0xd0000000, 0xd0000100), Outside);
        assert!(McfgSegment::aml_read(0x3000, 256, 254, 2));
        assert!(!McfgSegment::aml_read(0x3000, 256, 256, 1));
        assert!(!McfgSegment::aml_read(0x3001, 256, 0, 4));
        assert!(!McfgSegment::aml_read(0x3000, 256, 0, 8));
        assert!(!McfgSegment::aml_read(0x3000, 256, usize::MAX, 2));
    }

    fn seal(t: &mut [u8]) {
        t[9] = 0;
        t[9] = t.iter().fold(0u8, |n, b| n.wrapping_sub(*b));
    }
    fn table(entries: &[(u64, u16, u8, u8)]) -> Vec<u8> {
        let n = 44 + 16 * entries.len();
        let mut t = alloc::vec![0;n];
        t[..4].copy_from_slice(b"MCFG");
        t[4..8].copy_from_slice(&(n as u32).to_le_bytes());
        for (e, &(base, group, start, end)) in t[44..].chunks_exact_mut(16).zip(entries) {
            e[..8].copy_from_slice(&base.to_le_bytes());
            e[8..10].copy_from_slice(&group.to_le_bytes());
            e[10] = start;
            e[11] = end;
        }
        seal(&mut t);
        t
    }
    #[test]
    fn correct_stride_and_limit() {
        let s = parse(&table(&[(0xe0000000, 0, 0, 255)])).unwrap();
        let mapped: Vec<_> = buses(&s).collect();
        assert_eq!(mapped.len(), 16);
        assert_eq!(mapped[1].1 + offset(0, 0, 256).unwrap(), 0xe0100100);
        assert_eq!(mapped[15].1 + offset(31, 7, 4092).unwrap(), 0xe0fffffc);
        for invalid in [(32, 0, 0), (0, 8, 0), (0, 0, 4096), (0, 0, 257)] {
            assert_eq!(offset(invalid.0, invalid.1, invalid.2), None);
        }
    }
    #[test]
    fn partial_ranges_and_group_filter() {
        let s = parse(&table(&[
            (0xa0000000, 1, 0, 255),
            (0xe0000000, 0, 255, 255),
            (0xe0000000, 0, 4, 4),
        ]))
        .unwrap();
        assert_eq!(
            buses(&s).collect::<Vec<_>>(),
            [(4, 0xe0400000), (255, 0xeff00000)]
        );
    }
    #[test]
    fn rejects_ambiguous_or_invalid_ranges() {
        for entry in [
            (0, 0, 0, 1),
            (0xe0000001, 0, 0, 0),
            (0xe0000000, 0, 5, 4),
            (1 << 52, 0, 0, 0),
            (u64::MAX - BUS_BYTES + 1, 0, 0, 0),
        ] {
            assert!(parse(&table(&[entry])).is_none());
        }
        for conflict in [(0xa0000000, 0, 4, 8), (0xe0000000, 1, 4, 8)] {
            assert!(parse(&table(&[(0xe0000000, 0, 0, 4), conflict])).is_none());
        }
    }
    #[test]
    fn checks_header_checksum_reserved_and_length() {
        let t = table(&[(0xe0000000, 0, 0, 1)]);
        for n in 0..t.len() {
            assert!(parse(&t[..n]).is_none());
        }
        for i in [0, 4, 36, 56, 9] {
            let mut bad = t.clone();
            bad[i] ^= 1;
            if i != 9 {
                seal(&mut bad);
            }
            assert!(parse(&bad).is_none());
        }
        let mut bad = t;
        bad.push(0);
        bad[4] = 61;
        seal(&mut bad);
        assert!(parse(&bad).is_none());
    }
}
