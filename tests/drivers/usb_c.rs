// SPDX-License-Identifier: MIT
//! Compile usb_c.asl with iasl, set USB_C_AML to the absolute .aml path,
//! then run rustc --edition 2021 --test tests/drivers/usb_c.rs.
#[allow(dead_code)]
#[path = "../../kernel/src/arch/x86/acpi_pm/battery.rs"]
mod battery;

const TABLE: &[u8] = include_bytes!(env!("USB_C_AML"));

fn records(table: &[u8]) -> Vec<u8> {
    let mut s = battery::Sources::new();
    s.discover(table);
    s.discover(table);
    let mut out = [0xff; 385];
    let n = s.connectors.inventory(&mut out);
    assert_eq!(&out[n * 12..], &vec![0xff; 385 - n * 12]);
    assert_eq!(s.connectors.inventory(&mut out[..11]), 0);
    out[..n * 12].to_vec()
}

fn change(pattern: &[u8], offset: usize, value: u8) -> Vec<u8> {
    let mut buf = TABLE.to_vec();
    let pos = buf
        .windows(pattern.len())
        .position(|s| s == pattern)
        .unwrap()
        + offset;
    buf[pos] = value;
    buf[9] = 0;
    buf[9] = buf.iter().fold(0u8, |acc, &b| acc.wrapping_sub(b));
    buf
}

#[test]
fn shared_receptacle_and_controller() {
    assert_eq!(records(TABLE), [0, 7, 0, 1, 5, 0, 9, 0x19, 2, 7, 2, 0]);
    let other = change(&[0x11, 0x80, 3, 1], 3, 2);
    let rows = records(&other);
    assert_eq!(rows.len(), 24);
    assert_eq!((rows[10], rows[22]), (4, 2));
    assert_eq!((rows[3], rows[15]), (1, 5));
}

#[test]
fn ignore_hidden_and_unsupported_ports() {
    for table in [
        change(&[0x11, 0x80, 3, 1], 0, 0x10),
        change(&[10, 9, 10, 0x19], 1, 3),
        change(&[10, 9, 10, 0x19], 3, 0x1b),
        change(&[10, 9, 10, 0x19], 3, 0x10),
        change(&[10, 9, 10, 0x19, 0], 4, 1),
    ] {
        assert_eq!(records(&table), [0, 7, 0, 5, 0, 0, 9, 0x19, 2, 7, 2, 0]);
    }
}

#[test]
fn invalid_table_and_bus_are_not_published() {
    for n in 0..TABLE.len() {
        assert!(records(&TABLE[..n]).is_empty());
    }
    let mut invalid = TABLE.to_vec();
    invalid[9] ^= 1;
    assert!(records(&invalid).is_empty());
    assert!(records(&change(b"_ADR\x0c\0\0\x07\0", 7, 32)).is_empty());
    assert!(records(&change(b"_HID\x0c\x41\xd0\x0a\x08", 8, 5)).is_empty());
}
