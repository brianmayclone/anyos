// SPDX-License-Identifier: MIT
//! DXVA uses compact reference-list indices, distinct from DPB layer numbers.
use super::{Bits, Dpb, HevcReferences};
use alloc::vec;

fn bits(data: &str) -> Bits {
    let mut bytes = vec![0; data.len().div_ceil(8)];
    for (i, bit) in data.bytes().enumerate() {
        bytes[i / 8] |= (bit - b'0') << (7 - i % 8);
    }
    Bits { bytes, at: 0 }
}

fn table() -> [u8; 232] {
    let mut p = [0; 232];
    p[124..139].fill(0xff);
    p[200..224].fill(0xff);
    p
}

fn check_current(p: &[u8; 232], layer: u8, poc: i32, set_bits: u16) {
    assert_eq!(p[6], layer);
    assert_eq!(&p[20..22], &set_bits.to_le_bytes());
    assert_eq!(&p[120..124], &poc.to_le_bytes());
}

fn leading_pair() -> Dpb {
    let (dpb, _) = Dpb::default().plan(&mut bits(""), 0, 20, 2, false).unwrap();
    // CRA 2 retains POC 0 without using it for the current decode.
    let (dpb, cra) = dpb.plan(&mut bits("001010100"), 2, 21, 2, false).unwrap();
    let mut p = table();
    cra.write_dxva_refs(&mut p, 3).unwrap();
    check_current(&p, 1, 2, 8);
    assert_eq!(p[124], 0);
    assert_eq!(&p[125..139], &[0xff; 14]);
    assert_eq!(&p[200..224], &[0xff; 24]);
    dpb
}

#[test]
fn negative_then_positive_deltas_select_compact_entries_in_rps_order() {
    // At POC 1 the two negative references are 0 and -2, the positive
    // references 2 and 3. Their physical order deliberately differs.
    let mut dpb = Dpb::default();
    dpb.0[1..5].copy_from_slice(&[Some(0), Some(2), Some(-2), Some(3)]);
    let data = concat!("0", "011", "011", "11", "0101", "11", "11");
    let (_, refs) = dpb.plan(&mut bits(data), 1, 1, 4, false).unwrap();
    assert_eq!(refs.setup, Some(0));
    let mut p = table();
    refs.write_dxva_refs(&mut p, 5).unwrap();
    check_current(&p, 0, 1, 16);
    assert_eq!(&p[124..128], &[1, 3, 2, 4]);
    assert_eq!(&p[128..139], &[0xff; 11]);
    for (entry, poc) in [0i32, -2, 2, 3].into_iter().enumerate() {
        let start = 140 + entry * 4;
        assert_eq!(&p[start..start + 4], &poc.to_le_bytes());
    }
    assert_eq!(&p[156..200], &[0; 44]);
    assert_eq!(&p[200..208], &[0, 1, 255, 255, 255, 255, 255, 255]);
    assert_eq!(&p[208..216], &[2, 3, 255, 255, 255, 255, 255, 255]);
    assert_eq!(&p[216..224], &[0xff; 8]);
    // The setup layer still fits, but the last active surface does not.
    assert!(refs.write_dxva_refs(&mut table(), 4).is_err());
}

#[test]
fn inactive_pictures_follow_active_references_in_layer_order() {
    let mut dpb = Dpb::default();
    // POCs 0 and 3 are retained only. Their RPS order is opposite to
    // their layer order. Only POCs -2 and 2 have compact set indices.
    dpb.0[1..5].copy_from_slice(&[Some(3), Some(2), Some(-2), Some(0)]);
    let data = concat!("0", "011", "011", "10", "0101", "11", "10");
    let (_, refs) = dpb.plan(&mut bits(data), 1, 1, 4, false).unwrap();
    let mut p = table();
    refs.write_dxva_refs(&mut p, 5).unwrap();
    assert_eq!(&p[124..129], &[3, 2, 1, 4, 0xff]);
    for (index, poc) in [-2i32, 2, 3, 0].into_iter().enumerate() {
        let start = 140 + 4 * index;
        assert_eq!(&p[start..start + 4], &poc.to_le_bytes());
    }
    assert_eq!(&p[200..202], &[0, 0xff]);
    assert_eq!(&p[208..210], &[1, 0xff]);
    assert!(refs.write_dxva_refs(&mut table(), 4).is_err());
}

#[test]
fn temporary_reconstruction_then_reuse_of_released_layer() {
    let (dpb, leading) = leading_pair()
        .plan(&mut bits("00100101111"), 1, 8, 2, false)
        .unwrap();
    assert_eq!(leading.setup, None);
    let mut p = table();
    leading.write_dxva_refs(&mut p, 3).unwrap();
    check_current(&p, 2, 1, 10);
    assert_eq!(&p[124..126], &[0, 1]);
    assert_eq!((p[200], p[208]), (0, 1));
    assert!(leading.write_dxva_refs(&mut table(), 2).is_err());

    let (_, next) = dpb.plan(&mut bits("0010111"), 3, 1, 2, false).unwrap();
    assert_eq!(next.setup, Some(0));
    let mut p = table();
    next.write_dxva_refs(&mut p, 3).unwrap();
    check_current(&p, 0, 3, 6);
    assert_eq!(&p[124..126], &[1, 0xff]);
    assert_eq!(&p[140..144], &2i32.to_le_bytes());
    assert_eq!(p[200], 0);
    assert_eq!(&p[201..224], &[0xff; 23]);
}

#[test]
fn refuses_missing_reused_and_skipped_references() {
    let dpb = leading_pair();
    let plan = || -> HevcReferences {
        dpb.plan(&mut bits("00100101111"), 1, 9, 2, false)
            .unwrap()
            .1
    };
    for bad in [0, 2, 0xff] {
        let mut refs = plan();
        refs.after[0] = bad; // duplicate, reconstruction alias, omitted active picture
        assert!(refs.write_dxva_refs(&mut table(), 3).is_err());
    }
    let mut refs = plan();
    refs.after.swap(0, 1);
    assert!(refs.write_dxva_refs(&mut table(), 3).is_err());
    let mut refs = plan();
    core::mem::swap(&mut refs.before, &mut refs.after);
    assert!(refs.write_dxva_refs(&mut table(), 3).is_err());
    let mut refs = plan();
    refs.active[1] = None;
    assert!(refs.write_dxva_refs(&mut table(), 3).is_err());
    let (_, skipped) = dpb.plan(&mut bits(""), 1, 9, 2, true).unwrap();
    assert!(skipped.write_dxva_refs(&mut table(), 3).is_err());
}
