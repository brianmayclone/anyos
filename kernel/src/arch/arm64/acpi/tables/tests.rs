//! Run with rustc --edition 2021 --test kernel/src/arch/arm64/acpi/tables/tests.rs
#![allow(dead_code)]
extern crate alloc;

#[path = "../../../../drivers/pci_ecam.rs"]
mod ecam;
mod drivers {
    pub(crate) mod pci {
        pub(crate) use crate::ecam;
    }
}
#[path = "../tables.rs"]
mod tables;

fn put(t: &mut [u8], offset: usize, n: u32) {
    t[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
}

fn sdt(name: &[u8; 4], revision: u8, size: usize) -> Vec<u8> {
    let mut t = vec![0; size];
    t[..4].copy_from_slice(name);
    put(&mut t, 4, size as u32);
    t[8] = revision;
    t
}

fn fixture() -> [Vec<u8>; 6] {
    let mut a = sdt(b"APIC", 4, 264);
    a[44..46].copy_from_slice(&[12, 24]);
    put(&mut a, 52, 0x0800_0000);
    a[64] = 3;
    for (i, start) in [68, 148].into_iter().enumerate() {
        a[start..start + 2].copy_from_slice(&[11, 80]);
        put(&mut a, start + 8, i as u32);
        put(&mut a, start + 12, 1);
        put(&mut a, start + 68, i as u32);
    }
    a[228..230].copy_from_slice(&[14, 16]);
    put(&mut a, 232, 0x080a_0000);
    put(&mut a, 240, 0xf6_0000);
    a[244..246].copy_from_slice(&[15, 20]);
    put(&mut a, 252, 0x0808_0000);

    let mut g = sdt(b"GTDT", 3, 104);
    put(&mut g, 64, 27);
    put(&mut g, 68, 4);
    let mut s = sdt(b"SPCR", 2, 80);
    s[36] = 3;
    s[40..44].copy_from_slice(&[0, 32, 0, 3]);
    put(&mut s, 44, 0x0900_0000);
    s[52] = 8;
    put(&mut s, 54, 33);
    let mut f = sdt(b"FACP", 6, 276);
    put(&mut f, 112, 1 << 20);
    f[129] = 3;

    let mut i = sdt(b"IORT", 3, 128);
    put(&mut i, 36, 2);
    put(&mut i, 40, 48);
    i[48..52].copy_from_slice(&[0, 24, 0, 1]);
    put(&mut i, 64, 1);
    i[72..76].copy_from_slice(&[2, 56, 0, 3]);
    put(&mut i, 76, 1);
    put(&mut i, 80, 1);
    put(&mut i, 84, 36);
    put(&mut i, 88, 1);
    i[104] = 64;
    put(&mut i, 112, 65535);
    put(&mut i, 120, 48);

    let mut m = sdt(b"MCFG", 1, 60);
    m[44..52].copy_from_slice(&0x4010000000u64.to_le_bytes());
    m[55] = 255;
    m[9] = m.iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
    [a, g, s, f, i, m]
}

fn parse([a, g, s, f, i, m]: &[Vec<u8>; 6]) -> Option<tables::Facts> {
    tables::parse(a, g, s, f, i, m)
}

#[test]
fn enabled_cpus_timer_serial_and_psci() {
    let mut t = fixture();
    let f = parse(&t).unwrap();
    assert_eq!(f.cpus, [0, 1]);
    assert_eq!((f.timer_irq, f.uart_irq, f.uart), (27, 33, 0x0900_0000));
    assert!(f.psci_hvc && f.coherent && f.direct && !f.smmu);
    assert_eq!(f.its, Some(0x0808_0000));
    assert_eq!((f.ecam, f.first, f.last), (0x4010000000, 0, 255));
    assert_eq!(f.msi_map, [tables::Msi { first: 0, end: 65536, device: 0 }]);
    t[0][160] = 0;
    t[3][129] = 1;
    t[4][88] = 0;
    let f = parse(&t).unwrap();
    assert_eq!(f.cpus, [0]);
    assert!(!f.psci_hvc && !f.coherent);
}

/// As the firmware describes a virtual machine of Windows
#[test]
fn a_machine_without_its_has_no_routes() {
    let mut t = fixture();
    t[0].truncate(244);
    put(&mut t[0], 4, 244);
    let mut i = sdt(b"IORT", 5, 84);
    put(&mut i, 36, 1);
    put(&mut i, 40, 48);
    i[48..52].copy_from_slice(&[2, 36, 0, 3]);
    put(&mut i, 60, 36);
    put(&mut i, 64, 1);
    i[71] = 3;
    i[80] = 64;
    let with = std::mem::replace(&mut t[4], i);
    let f = parse(&t).unwrap();
    assert!(f.its.is_none() && f.msi_map.is_empty() && f.coherent && f.direct && !f.smmu);
    put(&mut t[4], 56, 1);
    assert!(parse(&t).is_none(), "a route without its entry");
    // Both tables have to agree.
    t[4] = with;
    assert!(parse(&t).is_none());
}

#[test]
fn reject_truncation_even_with_adjusted_lengths() {
    let original = fixture();
    for index in 0..6 {
        let mut t = original.clone();
        for n in (0..original[index].len()).rev() {
            t[index].truncate(n);
            if n >= 8 {
                put(&mut t[index], 4, n as u32);
            }
            assert!(parse(&t).is_none(), "accepted table {index} length {n}");
        }
    }
}

#[test]
fn reject_ambiguous_hardware_and_bad_routes() {
    for (index, pos, byte) in [
        (0, 45, 0), (0, 64, 2), (0, 156, 0), (0, 216, 0), (0, 242, 1),
        (1, 64, 32), (1, 68, 1), (2, 36, 0), (2, 40, 1), (2, 54, 28),
        (3, 129, 2), (4, 49, 0), (4, 68, 1), (4, 84, 16), (4, 100, 1),
        (4, 112, 254), (4, 114, 1), (4, 120, 49), (4, 124, 1), (5, 52, 1),
    ] {
        let mut t = fixture();
        t[index][pos] = byte;
        assert!(parse(&t).is_none(), "accepted table {index} offset {pos}");
    }
}

#[test]
fn split_smmu_root_disables_dma_for_all_buses() {
    let mut t = fixture();
    let i = &mut t[4];
    // Insert SMMUv3 before the root. Device IDs 0..255 are translated,
    // the other buses have a direct mapping to the same ITS.
    i.splice(72..72, [0; 88]);
    i.extend_from_slice(&[0; 20]);
    put(i, 4, 236);
    put(i, 36, 3);
    i[72..76].copy_from_slice(&[4, 88, 0, 4]);
    put(i, 76, 2);
    put(i, 80, 1);
    put(i, 84, 68);
    put(i, 88, 0x0905_0000);
    put(i, 144, 65535);
    put(i, 152, 48);
    i[161] = 76;
    put(i, 168, 2);
    put(i, 200, 255);
    put(i, 208, 72);
    put(i, 216, 256);
    put(i, 220, 65279);
    put(i, 224, 256);
    put(i, 228, 48);
    let f = parse(&t).unwrap();
    assert!(f.smmu && !f.direct && f.msi_map.is_empty());
    put(&mut t[4], 152, 72);
    assert!(parse(&t).is_none());
}

// Exercise the same RSDP, XSDT and checksum reader as both kernel targets,
// with a bounded byte array in place of physical ACPI memory.
#[macro_export]
macro_rules! serial_verbose_println { ($($t:tt)*) => {} }

mod root {
    use std::cell::RefCell;
    thread_local! { static RAM: RefCell<[u8; 256]> = RefCell::new([0; 256]); }

    fn read_physical(addr: u64, out: &mut [u8]) -> Option<()> {
        RAM.with(|ram| {
            out.copy_from_slice(ram.borrow().get(addr as usize..)?.get(..out.len())?);
            Some(())
        })
    }

    fn find_root_table(_: u32) -> Option<(u64, u64, usize)> {
        let root = root_at(0)?;
        (root.2 == 8).then_some(root)
    }

    include!("../../../acpi_tables.rs");

    fn checksum(data: &mut [u8], i: usize) {
        data[i] = 0;
        data[i] = data.iter().fold(0u8, |n, &b| n.wrapping_sub(b));
    }

    #[test]
    fn rejects_corrupt_roots_and_unmapped_tables() {
        let mut data = [0; 256];
        data[..8].copy_from_slice(b"RSD PTR ");
        data[15] = 2;
        data[20] = 36;
        data[24] = 64;
        checksum(&mut data[..20], 8);
        checksum(&mut data[..36], 32);
        data[64..68].copy_from_slice(b"XSDT");
        data[68] = 44;
        data[100] = 128;
        checksum(&mut data[64..108], 9);
        RAM.with(|m| m.replace(data));
        assert_eq!(root_entries(0), Some((0, vec![128])));
        for at in [8, 15, 20, 32, 64, 68, 73, 100] {
            let mut bad = data;
            bad[at] ^= 1;
            RAM.with(|m| m.replace(bad));
            assert!(root_entries(0).is_none());
        }
        data[24..32].copy_from_slice(&u64::MAX.to_le_bytes());
        checksum(&mut data[..36], 32);
        RAM.with(|m| m.replace(data));
        assert!(root_entries(0).is_none());
    }
}
