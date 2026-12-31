// SPDX-License-Identifier: MIT
//! Host tests for the same read-only decoders as the x86 kernel.
#[allow(dead_code)]
#[path = "../../kernel/src/arch/x86/acpi_pm/battery.rs"]
mod battery;
#[path = "../../drivers/platform/tpm2.rs"]
mod tpm2;

fn table(signature: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut t = vec![0u8; 36];
    t[..4].copy_from_slice(signature);
    t[4..8].copy_from_slice(&((36 + body.len()) as u32).to_le_bytes());
    t.extend_from_slice(body);
    t[9] = t.iter().fold(0u8, |a, b| a.wrapping_sub(*b));
    t
}

fn fan(body: &[u8]) -> Vec<u8> {
    assert!(body.len() < 63);
    table(
        b"SSDT",
        &[&[0x5b, 0x82, body.len() as u8 + 1][..], body].concat(),
    )
}

#[test]
fn tpm_requires_valid_table_and_method() {
    let mut body = [0; 16];
    assert_eq!(tpm2::start_method(&table(b"TPM2", &body)), None);
    body[12] = 7;
    let mut valid = table(b"TPM2", &body);
    assert_eq!(tpm2::start_method(&valid), Some(7));
    assert!(!tpm2::standard_crb(&valid));
    body[4..12].copy_from_slice(&0xfed4_0040u64.to_le_bytes());
    assert!(tpm2::standard_crb(&table(b"TPM2", &body)));
    body[12] = 6;
    assert!(!tpm2::standard_crb(&table(b"TPM2", &body)));
    assert!(!tpm2::standard_fifo(&table(b"TPM2", &body)));
    body[4..12].fill(0);
    assert!(tpm2::standard_fifo(&table(b"TPM2", &body)));
    assert_eq!(tpm2::start_method(&table(b"TEST", &body)), None);
    for n in 0..valid.len() {
        assert_eq!(tpm2::start_method(&valid[..n]), None);
    }
    valid[40] ^= 1;
    assert_eq!(tpm2::start_method(&valid), None);
}

#[test]
fn present_stopped_unknown_and_absent_are_distinct() {
    let mut s = battery::Sources::new();
    s.discover(&fan(
        b"FAN0\x08_HID\x0dPNP0C0B\0\x08_FST\x12\x07\x03\x00\x00\x0b\x34\x12",
    ));
    s.discover(&fan(
        b"FAN1\x08_HID\x0c\x41\xd0\x0c\x0b\x08_FST\x12\x05\x03\x00\x00\x00",
    ));
    s.discover(&fan(b"FAN2\x08_HID\x0dPNP0C0B\0"));
    s.discover(&fan(b"FAN3\x08_HID\x0dPNP0C0B\0\x08_STA\x00"));
    let mut out = [0; 16];
    assert_eq!(s.fans(&mut out, |_| panic!()), 3);
    assert_eq!(&out[..3], &[0x1234, 0, u32::MAX]);
}

#[test]
fn fan_presence_controls_a_valid_speed() {
    for (status, expected) in [(0, None), (1, Some(3000))] {
        let mut sources = battery::Sources::new();
        let mut body = b"FAN2\x08_HID\x0dPNP0C0B\0\x08_STA".to_vec();
        body.push(status);
        body.extend_from_slice(b"\x08_FST\x12\x07\x03\x00\x00\x0b\xb8\x0b");
        sources.discover(&fan(&body));
        let mut out = [0; 16];
        let count = sources.fans(&mut out, |_| panic!());
        assert_eq!(&out[..count], expected.as_slice());
    }
}

#[test]
fn invalid_checksum_and_unrelated_device_ignored() {
    let mut s = battery::Sources::new();
    let mut invalid = fan(b"FAN0\x08_HID\x0dPNP0C0B\0");
    invalid[9] ^= 1;
    s.discover(&invalid);
    s.discover(&fan(b"FAN0\x08_HID\x0dPNP0C00\0"));
    assert_eq!(s.fans(&mut [0; 16], |_| None), 0);
}

#[test]
fn fan_compatible_id_accepts_only_complete_literal_lists() {
    let mut s = battery::Sources::new();
    s.discover(&fan(b"FAN0\x08_HID\x0dVEND0001\0\x08_CID\x0dPNP0C0B\0\x08_FST\x12\x07\x03\x00\x00\x0b\x34\x12"));
    s.discover(&fan(b"FAN1\x08_HID\x0dVEND0002\0\x08_CID\x12\x11\x02\x0dVEND0003\0\x0c\x41\xd0\x0c\x0b"));
    s.discover(&fan(b"FAN2\x08_HID\x0dVEND0004\0\x08_CID\x12\x07\x02\x0c\x41\xd0\x0c\x0b"));
    s.discover(&fan(b"FAN3\x08_HID\x0dPNP0C0B\0\x08_CID\x0dPNP0C0B\0"));
    s.discover(&fan(b"FAN4\x08_HID\x0dVEND0005\0\x08_CID\x0dPNP0C0B\0\x08_STA\x00"));
    let mut out = [0; 16];
    assert_eq!(s.fans(&mut out, |_| panic!()), 3);
    assert_eq!(&out[..3], &[4660, u32::MAX, u32::MAX]);
}
