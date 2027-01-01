// SPDX-License-Identifier: MIT
use super::platform::is_x64;
use alloc::{vec, vec::Vec};

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

// SummaryInformation with PID_CODEPAGE and a VT_LPSTR PID_TEMPLATE.
fn summary(template: &str) -> Vec<u8> {
    let count = template.len() + 1;
    let section_len = 40 + count.next_multiple_of(4);
    let mut b = vec![0; 48 + section_len];
    b[..2].copy_from_slice(&[0xfe, 0xff]);
    put(&mut b, 24, 1);
    b[28..44].copy_from_slice(&[
        0xe0, 0x85, 0x9f, 0xf2, 0xf9, 0x4f, 0x68, 0x10, 0xab, 0x91, 0x08, 0x00, 0x2b, 0x27, 0xb3,
        0xd9,
    ]);
    put(&mut b, 44, 48);
    let section = &mut b[48..];
    for (at, value) in [
        (0, section_len as u32),
        (4, 2),
        (8, 1),
        (12, 24),
        (16, 7),
        (20, 32),
        (24, 2),
        (28, 1252),
        (32, 30),
        (36, count as u32),
    ] {
        put(section, at, value);
    }
    section[40..40 + template.len()].copy_from_slice(template.as_bytes());
    b
}

// CFB v3 with one directory sector and a summary spanning two mini sectors.
fn package(data: &[u8]) -> Vec<u8> {
    assert!((65..=128).contains(&data.len()));
    const END: u32 = 0xffff_fffe;
    let mut b = vec![0; 5 * 512];
    b[..8].copy_from_slice(&[208, 207, 17, 224, 161, 177, 26, 225]);
    b[26..34].copy_from_slice(&[3, 0, 254, 255, 9, 0, 6, 0]);
    b[76..1024].fill(0xff);
    b[1536..2048].fill(0xff);
    for (at, value) in [
        (44, 1),
        (48, 1),
        (56, 4096),
        (60, 2),
        (64, 1),
        (68, END),
        (76, 0),
        (512, 0xffff_fffd),
        (516, END),
        (520, END),
        (524, END),
        (1536, 1),
        (1540, END),
    ] {
        put(&mut b, at, value);
    }
    for (at, name, kind, child, first, len) in [
        (1024, "Root Entry", 5, 1, 3, 128),
        (
            1152,
            "\u{5}SummaryInformation",
            2,
            u32::MAX,
            0,
            data.len() as u32,
        ),
    ] {
        let entry = &mut b[at..at + 128];
        for (pair, ch) in entry.chunks_exact_mut(2).zip(name.encode_utf16()) {
            pair.copy_from_slice(&ch.to_le_bytes());
        }
        entry[64] = (name.len() * 2 + 2) as u8;
        entry[66] = kind;
        entry[67] = 1;
        entry[68..76].fill(0xff);
        put(entry, 76, child);
        put(entry, 116, first);
        put(entry, 120, len);
    }
    b[1104..1120].copy_from_slice(&[
        0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
    ]);
    b[2048..2048 + data.len()].copy_from_slice(data);
    b
}

fn detect(bytes: &[u8]) -> bool {
    is_x64(bytes.len(), |at, dst| {
        dst.copy_from_slice(bytes.get(at..at.checked_add(dst.len())?)?);
        Some(())
    })
}

#[test]
fn template_identifies_only_x64() {
    assert!(detect(&package(&summary("x64;1033"))));
    assert!(detect(&package(&summary("X64;1033"))));
    assert!(detect(&package(&summary("x64;1033,1031"))));
    for name in [
        "Intel;1033",
        "Intel64;1033",
        "Arm64;1033",
        "unknown;1033",
        ";1033",
        "x64extra;1033",
        "x64",
        "x64;1033\0",
    ] {
        assert!(!detect(&package(&summary(name))), "{name}");
    }
}

#[test]
fn absent_or_malformed_template_cannot_select_x64() {
    let mut other = package(&summary("x64;1033"));
    other[1152] = b'X';
    assert!(!detect(&other));
    for (at, value) in [
        (44, u32::MAX),
        (64, 2),
        (56, 7),
        (68, u32::MAX),
        (80, 3),
        (84, u32::MAX),
    ] {
        let mut data = summary("x64;1033");
        put(&mut data, at, value);
        assert!(!detect(&package(&data)), "field {at}");
    }
    let data = summary("x64;1033");
    assert!(!detect(&package(&data[..91])));
}

#[test]
fn failed_stream_read_cannot_select_x64() {
    let bytes = package(&summary("x64;1033"));
    assert!(!detect(&bytes[..bytes.len() - 1]));
    assert!(!is_x64(bytes.len(), |at, dst| {
        dst.copy_from_slice(bytes.get(at..at.checked_add(dst.len())?)?);
        (at < 2048).then_some(())
    }));
}

#[test]
#[ignore = "WXE_TEST_X64_MSI and WXE_TEST_X86_MSI point at real packages"]
fn package_architectures() {
    use std::os::unix::fs::FileExt;
    for (key, expected) in [("WXE_TEST_X64_MSI", true), ("WXE_TEST_X86_MSI", false)] {
        let file = std::fs::File::open(std::env::var(key).unwrap()).unwrap();
        let size = file.metadata().unwrap().len() as usize;
        let mut bytes = 0;
        let x64 = is_x64(size, |at, out| {
            bytes += out.len();
            file.read_exact_at(out, at as u64).ok()
        });
        println!("{key}: {bytes} bytes read, package size {size}");
        assert_eq!(x64, expected);
    }
}
