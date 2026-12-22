// SPDX-License-Identifier: MIT
//! Host-only PMT discovery fixtures. No PCI device or telemetry payload is read.
#[path = "../../bootloader/uefi/src/pmt.rs"]
mod pmt;
use pmt::Endpoint;
use std::collections::BTreeMap;

const GUID: u32 = 0x1234_abcd; // deliberately absent from known telemetry schemas
const LOCAL: u32 = (16 << 12) | 3;
const BARID: u32 = (16 << 12) | 2;
const TABLE: u64 = 0x180;
const VSEC: [u32; 4] = [0x1000b, 0x1010002, 0x04010000, 0xc02];
const DVSEC: [u32; 4] = [0x10023, 0x1018086, 0x04010002, 0xc02];

#[derive(Default)]
struct Fixture {
    config: BTreeMap<u16, u32>,
    lengths: BTreeMap<u8, u64>,
    table: BTreeMap<(u8, u64), u32>,
}

impl Fixture {
    fn new(cap: [u32; 4]) -> Self {
        let mut f = Self::default();
        for (i, v) in cap.into_iter().enumerate() {
            f.config.insert(0x100 + 4 * i as u16, v);
        }
        f.lengths.insert(2, 0x1000);
        f
    }

    fn entry(&mut self, index: u64, words: &[u32]) {
        for (i, &v) in words.iter().enumerate() {
            self.table.insert((2, TABLE + index * 16 + i as u64 * 4), v);
        }
    }

    fn run(&self) -> Result<Vec<Endpoint>, &'static str> {
        let mut endpoints = Vec::new();
        pmt::discover(
            |pos| {
                assert!((0x100..=0xffc).contains(&pos) && pos & 3 == 0);
                self.config.get(&pos).copied()
            },
            |bar| {
                assert!(bar < 6);
                self.lengths.get(&bar).copied()
            },
            |bar, off| {
                assert_eq!(off & 3, 0);
                assert!(off + 4 <= self.lengths[&bar]);
                // Fail on speculative accesses, including telemetry data and padding.
                Some(self.table[&(bar, off)])
            },
            |endpoint| endpoints.push(endpoint),
        )?;
        Ok(endpoints)
    }
}

#[test]
fn early_local_unknown_guid_uses_bar_origin_and_shifted_locator() {
    for cap in [VSEC, DVSEC] {
        let mut f = Fixture::new(cap);
        f.entry(0, &[LOCAL, GUID, 0xfc0]);
        assert_eq!(
            f.run().unwrap(),
            [Endpoint {
                guid: GUID,
                revision: 1,
                bar: 2,
                offset: 0xfc0,
                size: 64,
            }]
        );
    }
}

#[test]
fn barid_uses_separate_window_and_accepts_exact_end() {
    let mut f = Fixture::new(DVSEC);
    f.lengths.insert(2, TABLE + 16);
    f.entry(0, &[BARID, GUID, 0x184]);
    assert!(f.run().is_err()); // no BAR 4
    f.lengths.insert(4, TABLE + 63);
    assert!(f.run().is_err());
    f.lengths.insert(4, TABLE + 64);
    assert_eq!(
        f.run().unwrap(),
        [Endpoint {
            guid: GUID,
            revision: 1,
            bar: 4,
            offset: TABLE,
            size: 64,
        }]
    );
}

#[test]
fn reserved_and_aliased_entries_do_not_hide_later_endpoints() {
    let mut cap = DVSEC;
    cap[2] = 0x04050002;
    let mut f = Fixture::new(cap);
    f.entry(0, &[3]); // zero size
    f.entry(1, &[LOCAL | 15]); // reserved access
    f.entry(2, &[LOCAL | 0x20]); // fixed P-unit type
    f.entry(3, &[LOCAL, 0x1000_0000]); // overlapping fixed block
    f.entry(4, &[LOCAL, GUID, 0x400]);
    assert_eq!(
        f.run().unwrap(),
        [Endpoint {
            guid: GUID,
            revision: 1,
            bar: 2,
            offset: 0x400,
            size: 64,
        }]
    );
}

#[test]
fn invalid_discovery_geometry_never_reaches_mmio() {
    for (field, value) in [
        (1, 0x00c1_8086), // capability shorter than its locator
        (1, 0x0102_8086), // unsupported revision
        (2, 0x0400_0002), // zero entries
        (2, 0x0201_0002), // entry shorter than the three required DWORDs
        (2, 0x04ff_0002), // table extends beyond BAR
        (3, 0xc06),       // nonexistent PCI BAR index
        (3, 0xc0a),       // unaligned start after shift
    ] {
        let mut cap = DVSEC;
        cap[field] = value;
        assert!(Fixture::new(cap).run().is_err(), "{cap:x?}");
    }
    let mut f = Fixture::new(DVSEC);
    f.lengths.clear();
    assert!(f.run().is_err());
    f.lengths.insert(2, TABLE + 15);
    assert!(f.run().is_err());
}

#[test]
fn invalid_capability_links_and_truncated_config_are_rejected() {
    for next in [0x080, 0x100, 0x103, 0x140, 0xff8, 0xffc] {
        let mut f = Fixture::default();
        f.config.insert(0x100, next << 20 | 0x10001);
        if next == 0x140 {
            f.config.insert(0x140, 0x1001_0001); // back to 0x100
        } else if next >= 0xff8 {
            f.config.insert(next as u16, VSEC[0]);
            f.config.insert(next as u16 + 4, VSEC[1]);
        }
        assert!(f.run().is_err());
    }
    let mut f = Fixture::new(DVSEC);
    f.config.insert(0x100, 0x10c0_0000 | DVSEC[0]); // points inside descriptor
    assert!(f.run().is_err());
    f.config.insert(0x100, DVSEC[0]);
    f.config.remove(&0x10c);
    assert!(f.run().is_err());
}

#[test]
fn unsupported_capabilities_are_skipped_before_mmio() {
    let mut f = Fixture::new(DVSEC);
    f.config.insert(0x100, 0x1200_0000 | DVSEC[0]);
    f.config.insert(0x104, 0x0101_1234); // foreign vendor
    f.config.insert(0x120, 0x1400_0000 | DVSEC[0]);
    f.config.insert(0x124, 0x00c1_8086); // short non-telemetry DVSEC
    f.config.insert(0x128, 0x0401_0003); // Watcher
    for (i, word) in VSEC.into_iter().enumerate() {
        f.config.insert(0x140 + i as u16 * 4, word);
    }
    f.entry(0, &[LOCAL, GUID, 0x800]);
    assert_eq!(f.run().unwrap().len(), 1);
}

#[test]
fn invalid_windows_and_faulted_discovery_entries_are_rejected() {
    for entry in [
        [LOCAL, GUID, 0xfc8], // end exceeds BAR
        [LOCAL, GUID, 0x148], // overlaps start of table
        [BARID, GUID, 0x18a], // overlaps end of table
        [LOCAL, GUID, 0x801], // local with explicit BAR bits
        [BARID, GUID, 0x806],
        [LOCAL, 0, 0x800],
        [LOCAL, u32::MAX, 0x800],
        [u32::MAX, GUID, 0x800],
    ] {
        let mut f = Fixture::new(VSEC);
        f.entry(0, &entry);
        assert!(f.run().is_err(), "{entry:x?}");
    }
}

#[test]
fn unavailable_mapping_never_publishes_an_endpoint() {
    let f = Fixture::new(DVSEC);
    for unavailable in [TABLE, TABLE + 4, TABLE + 8] {
        assert!(pmt::discover(
            |off| f.config.get(&off).copied(),
            |bar| f.lengths.get(&bar).copied(),
            |bar, off| {
                assert_eq!(bar, 2);
                assert!(off <= unavailable);
                (off != unavailable).then_some([LOCAL, GUID, 0x800][((off - TABLE) / 4) as usize])
            },
            |_| panic!("incomplete entry"),
        )
        .is_err());
    }
}

#[test]
fn firmware_resource_must_match_the_full_bar_and_its_low_slot() {
    let mut desc = [0; 48];
    desc[0] = 0x8a;
    desc[1] = 0x2b;
    desc[46] = 0x79;
    desc[14..22].copy_from_slice(&0x4_8000_0000u64.to_le_bytes());
    desc[22..30].copy_from_slice(&0x4_8000_0fffu64.to_le_bytes());
    desc[38..46].copy_from_slice(&4096u64.to_le_bytes());
    let bars = [0, 0, 0x8000_0004, 4, 0, 0];
    assert_eq!(pmt::resource(&bars, 2, &desc), Some(4096));
    assert_eq!(pmt::resource(&bars, 2, &desc[..47]), None);
    assert_eq!(pmt::resource(&bars, 6, &desc), None);
    let high_alias = [0, 0x8000_0004, 0x8000_0004, 4, 0, 0];
    assert_eq!(pmt::resource(&high_alias, 2, &desc), None);
    for byte in [0, 3, 18, 30, 38, 46] {
        let mut bad = desc;
        bad[byte] ^= 1;
        assert_eq!(pmt::resource(&bars, 2, &bad), None);
    }
}

#[path = "../../kernel/src/boot_info/pmt.rs"]
mod handoff;

#[test]
fn report_requires_valid_signature_count_and_all_entries() {
    let mut report = handoff::Report::default();
    report.count = 1;
    report.records[0] = handoff::Record {
        guid: GUID, size: 64, revision: 1, bar: 2, reserved: 0,
    };
    assert!(report.entries().is_none());
    report.signature = u32::from_le_bytes(*b"PMT1");
    assert_eq!(report.entries().unwrap()[0].guid, GUID);
    report.count = 2;
    assert!(report.entries().is_none());
    report.count = 33;
    assert!(report.entries().is_none());
}
