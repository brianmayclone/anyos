// SPDX-License-Identifier: MIT
#[path = "../../drivers/usb/cdc_ecm/layout.rs"]
mod cdc;
#[path = "../../drivers/usb/hid/held.rs"]
mod held;
#[path = "../../kernel/src/drivers/input/pointer.rs"]
mod pointer;

const CONTROL: &[u8] = &[9, 4, 0, 0, 1, 2, 2, 1, 0];
const UNION: &[u8] = &[5, 36, 6, 0, 3];
const INPUT: &[u8] = &[7, 5, 129, 2, 64, 0, 0];
const OUTPUT: &[u8] = &[7, 5, 2, 2, 64, 0, 0];
const DATA: &[u8] = &[9, 4, 1, 0, 2, 10, 0, 0, 0];
const OTHER: &[u8] = &[9, 4, 3, 1, 2, 10, 0, 0, 0];

#[test]
fn acm_uses_its_own_union_and_alternate() {
    let raw = [CONTROL, UNION, DATA, INPUT, OUTPUT, OTHER, INPUT, OUTPUT].concat();
    let f = cdc::serial(&raw, 0).unwrap();
    assert_eq!((f.data, f.alternate), (3, 1));
    assert!(cdc::select(&raw, 0).is_none());
    for end in 0..raw.len() {
        assert!(cdc::serial(&raw[..end], 0).is_none());
    }
    assert!(cdc::serial(&[CONTROL, UNION, UNION, OTHER, INPUT, OUTPUT].concat(), 0).is_none());
}

#[test]
fn acm_only_unambiguous_fallback_and_valid_endpoints() {
    let raw = [CONTROL, DATA, INPUT, OUTPUT].concat();
    assert_eq!(cdc::serial(&raw, 0).unwrap().data, 1);
    assert!(cdc::serial(&raw, 2).is_none());
    for ep in [
        &[7, 5, 0x80, 2, 64, 0, 0][..],
        &[7, 5, 0xa1, 2, 64, 0, 0],
        &[7, 5, 0x81, 2, 0, 0, 0],
        &[7, 5, 0x81, 2, 1, 4, 0],
    ] {
        assert!(cdc::serial(&[CONTROL, DATA, ep, OUTPUT].concat(), 0).is_none());
    }
}

#[test]
fn acm_advertises_optional_class_controls() {
    for bits in 0..=3 {
        let d = [CONTROL, &[4, 36, 2, bits], DATA, INPUT, OUTPUT].concat();
        assert_eq!(cdc::serial(&d, 0).unwrap().line_control, bits & 2 != 0);
    }
}

#[test]
fn rndis_does_not_bind_serial_even_with_union() {
    let mut rndis = CONTROL.to_vec();
    rndis[7] = 255;
    assert!(cdc::serial(&[&rndis[..], UNION, OTHER, INPUT, OUTPUT].concat(), 0).is_none());
}
