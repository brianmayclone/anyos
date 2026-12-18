//! rustc --edition 2021 --test tests/amdvi.rs
extern crate alloc;
#[path = "../kernel/src/arch/x86/amdvi/ivrs.rs"]
mod ivrs;
#[path = "../kernel/src/arch/x86/amdvi/layout.rs"]
mod layout;
use layout::*;
fn finish(mut b: Vec<u8>) -> Vec<u8> {
    let len = b.len() as u32;
    b[4..8].copy_from_slice(&len.to_le_bytes());
    b[9] = 0;
    b[9] = b.iter().fold(0u8, |n, x| n.wrapping_sub(*x));
    b
}
fn block(tag: u8, entries: &[u8]) -> Vec<u8> {
    let mut b = vec![0; if tag == 0x10 { 24 } else { 40 }];
    b[0] = tag;
    b[4] = 2;
    b[6] = 0x40;
    b[8..16].copy_from_slice(&0xfed80000_u64.to_le_bytes());
    b.extend_from_slice(entries);
    let len = b.len() as u16;
    b[2..4].copy_from_slice(&len.to_le_bytes());
    b
}
fn ivrs(entries: &[u8]) -> Vec<u8> {
    let mut b = vec![0; 48];
    b[..4].copy_from_slice(b"IVRS");
    b.extend_from_slice(&block(0x10, entries));
    b.extend_from_slice(&block(0x11, entries));
    finish(b)
}
#[test]
fn matching_headers_preserve_exclusions() {
    let table = ivrs(&[
        3, 3, 0, 0, 4, 0xfe, 0xff, 0, 0x43, 0, 0xff, 0, 0, 0xa5, 0, 0, 4, 0xff, 0xff, 0, 0x48, 0,
        0, 0, 0, 0xa0, 0, 2,
    ]);
    let scope = ivrs::parse(&table).unwrap();
    for id in [0x100, 0xc00, 0x1234] {
        assert!(scope.covers(id));
    }
    for id in [0, 2, 0xa0, 0xa5, 0xff00, 0xffff] {
        assert!(!scope.covers(id));
    }
}
#[test]
fn malformed_firmware_never_claims() {
    let mut d = ivrs(&[2, 0, 1, 0]);
    for i in 0..d.len() {
        assert!(ivrs::parse(&d[..i]).is_err());
    }
    d[81] ^= 1;
    assert!(ivrs::parse(&d).is_err());
    assert!(ivrs::parse(&finish(d)).is_err());
    for x in [
        &[3, 0, 1, 0][..],
        &[4, 0, 1, 0],
        &[0x43, 0, 0, 0],
        &[3, 4, 0, 0, 4, 3, 0, 0],
        &[0xff, 0, 0, 0],
    ] {
        assert!(ivrs::parse(&ivrs(x)).is_err());
    }
    let mut d = ivrs(&[1, 0, 0, 0]);
    d.extend_from_slice(&[0x20, 0, 4, 0]);
    assert!(ivrs::parse(&finish(d)).is_err());
}
#[test]
fn real_table_if_provided() {
    if let Some(path) = std::env::var_os("TEST_AMD_IVRS") {
        let s = ivrs::parse(&std::fs::read(path).unwrap()).unwrap();
        for arg in std::env::var("TEST_AMD_IDS").unwrap().split(',') {
            assert!(s.covers(u16::from_str_radix(arg, 16).unwrap()));
        }
    }
}
const CONTROL: u64 = 0x800000;
fn walk(m: &[u64], id: usize, iova: u64) -> u64 {
    let mut w = m[4 * id];
    for level in (1..=3).rev() {
        if w == 0 {
            return 0;
        }
        assert_eq!((w >> 9) & 7, level);
        let addr = w & 0x000f_ffff_ffff_f000;
        let index = (iova >> (12 + 9 * (level - 1))) & 511;
        w = m[((addr - CONTROL) / 8 + index) as usize];
    }
    w
}
#[test]
fn discontiguous_pages_and_permissions() {
    let d = Layout::new(0xc00, 1 << 29, 47, 4096).unwrap();
    let mut mem = vec![!0; d.pages * 512];
    d.init(&mut mem, CONTROL).unwrap();
    for i in 0..982 {
        let io = BASE + i * 16 * PAGE;
        let phys = 0x2000000 + i * 32 * PAGE;
        d.map(&mut mem, CONTROL, phys, io, 16 * PAGE, i % 2 == 1)
            .unwrap();
        for n in 0..16 {
            let p = walk(&mem, 0xc00, io + n * PAGE);
            assert_eq!(p, (phys + n * PAGE) | 1 | (3 << 60) | ((i % 2) << 62));
        }
    }
    assert_eq!(walk(&mem, 0xc00, BASE - 4096), 0);
    assert_eq!(walk(&mem, 0xc00, BASE + d.bytes), 0);
    assert_eq!(mem[4 * 0x100], 3 | (3 << 61));
}
#[test]
fn map_failure_is_atomic() {
    let d = Layout::new(24, 8192, 47, 4096).unwrap();
    let mut mem = vec![0; d.pages * 512];
    d.init(&mut mem, CONTROL).unwrap();
    d.map(&mut mem, CONTROL, 0x8000, BASE + PAGE, PAGE, false)
        .unwrap();
    for (pa, io, n) in [
        (0x4000, BASE, 8192),
        (CONTROL, BASE, PAGE),
        (0x4000, BASE + 1, PAGE),
        (0x4000, BASE, 0),
        (0x4000, BASE + 8192, PAGE),
        (u64::MAX - 4095, BASE, PAGE),
    ] {
        assert!(d.map(&mut mem, CONTROL, pa, io, n, true).is_err());
        assert_eq!(walk(&mem, 24, BASE), 0);
    }
    assert!(Layout::new(0, 1 << 31, 47, PAGE).is_err());
    assert!(Layout::new(0, 4096, 30, PAGE).is_err());
}
#[test]
fn invalidate_then_complete() {
    assert_eq!(
        commands(0x100, CONTROL, 2),
        [
            0x2000_0000_0000_0100,
            0,
            0x3000_0001_0000_0000,
            0x7fff_ffff_ffff_f003,
            0x1000_0000_0080_0001,
            2
        ]
    );
    assert_eq!((CMD, EVENT, FENCE), (512, 513, 514));
}

#[test]
fn peer_entries_deny_dma_without_changing_other_slots() {
    let d = Layout::new(0x100, 4096, 47, 4096).unwrap();
    let mut m = vec![0; d.pages * 512];
    d.init(&mut m, CONTROL).unwrap();
    let main = m[4 * 0x100];
    let other = m[4 * 0x108];
    assert!(d.block_peers(&mut m, 1).is_err());
    d.block_peers(&mut m, 0x82).unwrap();
    assert_eq!(m[4 * 0x100], main);
    assert_eq!(m[4 * 0x101], 1);
    assert_eq!(m[4 * 0x102], other);
    assert_eq!(m[4 * 0x107], 1);
    assert_eq!(m[4 * 0x108], other);
}
