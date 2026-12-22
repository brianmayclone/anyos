//! Host tests. Also run through tests/graphics/gpu_boot.rs in x86 CI.
use super::{smbios::*, *};
use core::mem::{offset_of, size_of};

fn fix(h: &mut [u8], byte: usize) {
    h[byte] = 0;
    h[byte] = h.iter().fold(0u8, |sum, &n| sum.wrapping_sub(n));
}

fn entry2(address: u32, length: usize, records: u16) -> [u8; HEADER_V2] {
    let mut h = [0; HEADER_V2];
    h[..4].copy_from_slice(b"_SM_");
    h[5..8].copy_from_slice(&[31, 2, 8]);
    h[16..21].copy_from_slice(b"_DMI_");
    h[22..24].copy_from_slice(&(length as u16).to_le_bytes());
    h[24..28].copy_from_slice(&address.to_le_bytes());
    h[28..30].copy_from_slice(&records.to_le_bytes());
    fix(&mut h[16..], 5);
    fix(&mut h, 4);
    h
}

fn entry3(address: u64, length: usize) -> [u8; HEADER_V3] {
    let mut h = [0; HEADER_V3];
    h[..5].copy_from_slice(b"_SM3_");
    h[6..11].copy_from_slice(&[24, 3, 5, 0, 1]);
    h[12..16].copy_from_slice(&(length as u32).to_le_bytes());
    h[16..24].copy_from_slice(&address.to_le_bytes());
    fix(&mut h, 5);
    h
}

fn array(id: u8, usage: u8, slots: u8) -> Vec<u8> {
    let mut data = vec![16, 15, id, 0, 3, usage, 3];
    data.resize(17, 0);
    data[13] = slots;
    data
}

fn device(id: u8, parent: u8, size: u16, ext: u32) -> Vec<u8> {
    let mut data = vec![17, 34, id, 0, parent, 0];
    data.resize(34, 0);
    data[12..14].copy_from_slice(&size.to_le_bytes());
    data[28..32].copy_from_slice(&ext.to_le_bytes());
    data.extend_from_slice(b"DIMM\0bank\0\0");
    data
}

const END: [u8; 6] = [127, 4, 255, 255, 0, 0];

fn capacity(data: &[u8]) -> Option<u64> {
    let address = 0x1_0000_1234;
    installed_kib(&entry3(address, data.len()), |a, n| {
        assert_eq!((a, n), (address, data.len()));
        Some(data)
    })
}

#[test]
fn memory_units_empty_sockets_and_distinct_memory_arrays() {
    let data = [
        device(1, 10, 0x8200, 0),
        array(10, 3, 3),
        device(2, 10, 0, 0),
        device(3, 10, 8192, 0),
        array(11, 3, 1),
        device(4, 11, 0x7fff, 65536),
        array(12, 4, 1),
        device(5, 12, 4096, 0),
        END.to_vec(),
    ]
    .concat();
    let expected = Some(512 + (8192 + 65536) * 1024);
    assert_eq!(capacity(&data), expected);
    assert_eq!(
        installed_kib(&entry2(0x1234, data.len(), 9), |_, _| Some(&data)),
        expected
    );
    assert_eq!(
        installed_kib(&entry2(0x1234, data.len(), 8), |_, _| Some(&data)),
        None
    );
    assert_eq!(capacity(&[data, vec![0x55; 32]].concat()), expected); // v3 maximum
}

#[test]
fn checksums_and_address_limits_are_checked_before_access() {
    let mut h = entry2(0x1000, 100, 4);
    h[21] ^= 1;
    fix(&mut h, 4); // correct primary but invalid intermediate checksum
    assert_eq!(installed_kib(&h, |_, _| panic!()), None);
    let mut v3 = entry3(0x1000, 128);
    v3[5] ^= 1;
    for header in [
        v3,
        entry3(u64::MAX - 1, 64),
        entry3(0, 64),
        entry3(0x1000, usize::MAX),
    ] {
        assert_eq!(installed_kib(&header, |_, _| panic!()), None);
    }
    assert_eq!(installed_kib(&entry3(0x1000, 42), |_, _| None), None);
    assert_eq!(
        installed_kib(&entry3(0x1000, 42), |_, _| Some(&[0; 41])),
        None
    );
}

#[test]
fn incomplete_or_ambiguous_capacity_never_returns_a_partial_sum() {
    let mut data = [array(3, 3, 1), device(1, 3, 8192, 0), END.to_vec()].concat();
    for n in 0..data.len() {
        assert_eq!(capacity(&data[..n]), None);
    }
    data[1] = 3;
    assert_eq!(capacity(&data), None);
    for bad in [
        device(2, 3, 0xffff, 0),
        device(2, 3, 0x7fff, 0),
        device(2, 3, 0x7fff, 0x80000000),
        device(2, 4, 2048, 0),
        device(1, 3, 2048, 0),
        array(3, 3, 1),
    ] {
        let data = [array(3, 3, 2), device(1, 3, 4096, 0), bad, END.to_vec()].concat();
        assert_eq!(capacity(&data), None);
    }
    for slots in [0, 2] {
        assert_eq!(
            capacity(&[array(3, 3, slots), device(1, 3, 1024, 0), END.to_vec()].concat()),
            None
        );
    }
}

#[test]
fn bios_never_follows_tables_outside_the_rom() {
    let mut rom = vec![0u8; 65536];
    let data = [array(3, 3, 1), device(1, 3, 4096, 0), END.to_vec()].concat();
    rom[128..128 + data.len()].copy_from_slice(&data);
    for address in [0xefff0, 0xffff0, 0x12345678, 0xf0080] {
        rom[16..16 + HEADER_V2].copy_from_slice(&entry2(address, data.len(), 3));
        assert_eq!(
            legacy_rom(&rom).map(|(kib, _)| kib),
            (address == 0xf0080).then_some(4096 * 1024)
        );
    }
}

#[test]
fn capacity_handoff_preserves_the_legacy_prefix_and_rejects_bad_tags() {
    assert_eq!(size_of::<BootInfo>(), 248);
    assert_eq!(offset_of!(BootInfo, _padding), 31);
    assert_eq!(offset_of!(BootInfo, framebuffer_addr64), 240);
    let mut block = [0u8; 4096];
    block[..4].copy_from_slice(&BOOT_INFO_MAGIC.to_le_bytes());
    block[30] = 1;
    for (tag, value, expected) in [
        (0, 32, None),
        (MEMORY_TAG, 0, None),
        (MEMORY_TAG, 8192, Some(8192)),
        (MEMORY_TAG, u64::MAX, None),
    ] {
        block[31] = tag;
        block[248..256].copy_from_slice(&value.to_le_bytes());
        unsafe { capture_installed_memory(block.as_ptr() as u64) };
        assert_eq!(installed_memory_kib(), expected);
        assert_eq!(lpss_bar(), None);
    }
    let snapshot = lpss::Snapshot::sample(|offset| match offset {
        0 => Some(0x51e8_8086),
        4 => Some(2),
        0x10 => Some(0xfe04_0004),
        0x14 => Some(1),
        _ => None,
    }).unwrap();
    block[31] = lpss::TAG;
    block[248..256].copy_from_slice(&8192u64.to_le_bytes());
    unsafe {
        (block.as_mut_ptr().add(lpss::OFFSET) as *mut lpss::Snapshot)
            .write_unaligned(snapshot);
        capture_installed_memory(block.as_ptr() as u64);
    }
    assert_eq!(installed_memory_kib(), Some(8192));
    assert_eq!(lpss_bar(), Some(0x1_fe04_0000));
    block[31] = pmt::WITH_LPSS;
    unsafe { capture_installed_memory(block.as_ptr() as u64) };
    assert_eq!(lpss_bar(), Some(0x1_fe04_0000));
    assert_eq!(installed_memory_kib(), Some(8192));
    block[31] = pmt::TAG;
    unsafe { capture_installed_memory(block.as_ptr() as u64) };
    assert_eq!(lpss_bar(), None);
    assert_eq!(installed_memory_kib(), Some(8192));
    block[31] = MEMORY_TAG;
    unsafe { capture_installed_memory(block.as_ptr() as u64) };
    assert_eq!(lpss_bar(), None);
}

#[test]
fn table_location_survives_the_handoff() {
    let l = locate(&entry3(0x7f00_1234_5000, 900)).unwrap();
    assert_eq!((l.address, l.length, l.version), (0x7f00_1234_5000, 900, 0x0005_03));
    let record = Handoff::new(Some(l));
    assert_eq!(record.location(), Some(l));
    assert_eq!(Handoff::new(None).location(), None);
    let bytes: [u8; size_of::<Handoff>()] = unsafe { core::mem::transmute(record) };
    for at in 0..20 {
        let mut bad = bytes;
        bad[at] ^= 0x10;
        let bad: Handoff = unsafe { core::mem::transmute(bad) };
        assert_eq!(bad.location(), None, "byte {at}");
    }
    let old = locate(&entry2(0xf1000, 70, 3)).unwrap();
    assert_eq!((old.address, old.length, old.version & 0xffff), (0xf1000, 70, 0x0802));
}
