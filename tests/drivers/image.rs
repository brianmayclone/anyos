//! Exercise the real KDRV header/parser without loading or calling a driver.
#[allow(dead_code)]
#[path = "../../kernel/src/drivers/kdrv/abi.rs"]
mod abi;
#[path = "../../kernel/src/drivers/kdrv/image.rs"]
mod image;
use image::{prepare, PAGE};

const BASE: u64 = 0xffff_ffff_b000_0000;
const END: u64 = BASE + 64 * PAGE as u64;
const EXPORTS: usize = 2 * PAGE;
const POINTERS: [usize; 6] = [0, 16, 24, 32, 40, 48];

fn field(b: &mut [u8], at: usize, n: u64) {
    b[at..at + 8].copy_from_slice(&n.to_le_bytes());
}

fn sample(version: u32) -> Vec<u8> {
    let mut b = vec![0; PAGE * 3];
    b[..4].copy_from_slice(b"KDRV");
    b[4..8].copy_from_slice(&version.to_le_bytes());
    b[8] = 1;
    field(&mut b, 16, EXPORTS as u64);
    b[24] = 1;
    b[28] = 1;
    b[32] = 2;
    b[PAGE..PAGE + 4].copy_from_slice(b"name");
    for idx in POINTERS {
        let abs = if version == 1 { BASE } else { 0 };
        field(&mut b, EXPORTS + idx, abs + (PAGE + idx) as u64);
    }
    b
}

#[test]
fn legacy_absolute_exports_must_match_their_image() {
    let mut b = sample(1);
    let unchanged = b.clone();
    prepare(&mut b, BASE, END).unwrap();
    assert_eq!(b, unchanged);
    assert!(prepare(&mut b, BASE + PAGE as u64, END).is_err());
}

#[test]
fn relocates_only_pointer_fields() {
    for base in [BASE, BASE + 9 * PAGE as u64] {
        let mut b = sample(2);
        let mut expected = b.clone();
        let layout = prepare(&mut b, base, END).unwrap();
        assert_eq!(layout.pages, 5);
        assert_eq!(layout.code_pages, 1);
        assert_eq!(layout.exports, EXPORTS);
        assert_eq!(&b[layout.name.unwrap()], b"name");
        for idx in POINTERS {
            field(&mut expected, EXPORTS + idx, base + (PAGE + idx) as u64);
        }
        assert_eq!(b, expected);
    }
}

#[test]
fn rejects_partial_unknown_and_oversize_images() {
    let b = sample(2);
    for n in [0, 1, PAGE - 1, PAGE, 2 * PAGE, b.len() - 1] {
        assert!(prepare(&mut b[..n].to_vec(), BASE, END).is_err());
    }
    for i in [0, 4, 8, 12, 24, 28, 32] {
        let mut malformed = b.clone();
        malformed[i..i + 4].fill(0xff);
        assert!(prepare(&mut malformed, BASE, END).is_err());
    }
    assert!(prepare(&mut sample(2), BASE, BASE + 4 * PAGE as u64).is_err());
}

#[test]
fn checks_table_alignment_name_and_callback_ranges() {
    for addr in [0, 1, 4095, 8193, 12240, u64::MAX] {
        let mut b = sample(2);
        field(&mut b, 16, addr);
        assert!(prepare(&mut b, BASE, END).is_err());
    }
    for idx in &POINTERS[1..] {
        for addr in [0, 4095, 8192, 12288, u64::MAX] {
            let mut b = sample(2);
            field(&mut b, EXPORTS + *idx, addr);
            assert!(prepare(&mut b, BASE, END).is_err());
        }
    }
    let mut b = sample(2);
    b[PAGE..PAGE + 65].fill(b'X');
    assert!(prepare(&mut b, BASE, END).is_err());
}

#[test]
fn abi_two_requires_relative_exports_and_preserves_legacy_support() {
    for version in [1, 2] {
        assert_eq!(prepare(&mut sample(version), BASE, END).unwrap().abi, 1);
        let mut b = sample(version);
        b[8] = 2;
        assert_eq!(prepare(&mut b, BASE, END).is_ok(), version == 2);
    }
    for abi in [0, 3, 255] {
        let mut b = sample(2);
        b[8] = abi;
        assert!(prepare(&mut b, BASE, END).is_err());
    }
}
