//! From libs/libwxecore, run rustc --edition 2021 --test tests/pe_arm64.rs -o /tmp/wxe-pe && /tmp/wxe-pe
//! Include the parser directly to avoid linking the Windows runtime on the host.
extern crate alloc;
#[allow(dead_code, unused_imports)]
#[path = "../src/pe.rs"]
mod pe;

use pe::{inspect_arm64, inspect_arm64_reader};

const NT: usize = 0x80;
const OPT: usize = NT + 24;
const TABLE: usize = OPT + 240;
const PDATA: usize = OPT + 112 + 3 * 8;
const CERT: usize = PDATA + 8;

fn word(b: &mut [u8], at: usize, n: u16) {
    b[at..at + 2].copy_from_slice(&n.to_le_bytes());
}

fn dword(b: &mut [u8], at: usize, n: u32) {
    b[at..at + 4].copy_from_slice(&n.to_le_bytes());
}

// PE32+ console image with one executable section and a single RET.
fn image() -> Vec<u8> {
    let mut b = vec![0; 0x400];
    b[..2].copy_from_slice(b"MZ");
    dword(&mut b, 0x3c, NT as u32);
    dword(&mut b, NT, 0x4550);
    word(&mut b, NT + 4, 0xaa64);
    word(&mut b, NT + 6, 1);
    word(&mut b, NT + 20, 240);
    word(&mut b, NT + 22, 0x22);
    word(&mut b, OPT, 0x20b);
    dword(&mut b, OPT + 16, 0x1000);
    dword(&mut b, OPT + 24, 0x400000);
    dword(&mut b, OPT + 32, 0x1000);
    dword(&mut b, OPT + 36, 0x200);
    dword(&mut b, OPT + 56, 0x3000);
    dword(&mut b, OPT + 60, 0x200);
    word(&mut b, OPT + 68, 3);
    dword(&mut b, OPT + 108, 16);
    b[TABLE..TABLE + 5].copy_from_slice(b".text");
    dword(&mut b, TABLE + 8, 0x200);
    dword(&mut b, TABLE + 12, 0x1000);
    dword(&mut b, TABLE + 16, 0x200);
    dword(&mut b, TABLE + 20, 0x200);
    dword(&mut b, TABLE + 36, 0x60000020);
    dword(&mut b, 0x200, 0xd65f03c0);
    b
}

#[test]
fn accepts_console_gui_and_entryless_dll() {
    let mut b = image();
    let info = inspect_arm64(&b).unwrap();
    assert_eq!((info.machine, info.entry_rva), (0xaa64, 0x1000));
    assert!(!info.launchable_tier0());
    word(&mut b, OPT + 68, 2);
    assert_eq!(inspect_arm64(&b).unwrap().subsystem, 2);
    dword(&mut b, OPT + 16, 0);
    assert!(inspect_arm64(&b).is_err());
    word(&mut b, NT + 22, 0x2022);
    assert!(inspect_arm64(&b).unwrap().is_dll);
}

#[test]
fn requires_native_arm64_pe32_plus_windows_executable() {
    for (offset, value) in [
        (NT + 4, 0xa641), (NT + 4, 0xa64e), (NT + 4, 0x8664),
        (NT + 22, 0x20), (NT + 22, 0x102), (OPT, 0x10b),
        (OPT + 68, 10), (NT + 6, 0), (NT + 6, 97),
    ] {
        let mut b = image();
        word(&mut b, offset, value);
        assert!(inspect_arm64(&b).is_err(), "{offset:x} = {value:x}");
    }
}

#[test]
fn rejects_partial_files_and_reads_headers_once_without_overlay() {
    let b = image();
    for end in 0..b.len() {
        assert!(inspect_arm64(&b[..end]).is_err(), "length {end}");
    }
    let mut seen = vec![false; b.len()];
    inspect_arm64_reader(|offset, dst| {
        let start = offset as usize;
        let range = start..start + dst.len();
        assert!(!seen[range.clone()].contains(&true));
        seen[range.clone()].fill(true);
        dst.copy_from_slice(&b[range]);
        Some(())
    }).unwrap();
    assert_eq!(seen[0x200..].iter().filter(|&&v| v).count(), 1);
}

#[test]
fn rejects_bad_alignment_overflow_and_unbacked_entry() {
    for (offset, value) in [
        (OPT + 24, 1), (OPT + 32, 0), (OPT + 36, 0x300),
        (OPT + 56, 0x3001), (OPT + 60, 0), (OPT + 108, 17),
        (TABLE + 8, u32::MAX), (TABLE + 12, 0x1001),
        (TABLE + 16, 0x201), (TABLE + 20, 0xfffffe00),
        (TABLE + 36, 0x40000040), (TABLE + 8, 3),
        (OPT + 16, 0x1001), (OPT + 16, 0x1200),
    ] {
        let mut b = image();
        dword(&mut b, offset, value);
        assert!(inspect_arm64(&b).is_err(), "{offset:x} = {value:x}");
    }
}

#[test]
fn sections_may_touch_but_cannot_overlap_on_disk_or_in_memory() {
    let mut b = image();
    b.resize(0x600, 0);
    word(&mut b, NT + 6, 2);
    b.copy_within(TABLE..TABLE + 40, TABLE + 40);
    dword(&mut b, TABLE + 40 + 12, 0x2000);
    dword(&mut b, TABLE + 40 + 20, 0x400);
    inspect_arm64(&b).unwrap();
    dword(&mut b, TABLE + 40 + 12, 0x1000);
    assert!(inspect_arm64(&b).is_err());
    dword(&mut b, TABLE + 40 + 12, 0x2000);
    dword(&mut b, TABLE + 40 + 20, 0x200);
    assert!(inspect_arm64(&b).is_err());
}

#[test]
fn exception_records_need_eight_backed_bytes_each() {
    let mut b = image();
    dword(&mut b, TABLE + 8, 0x400);
    for (rva, size, valid) in [
        (0x11f8, 8, true), (0x11f8, 4, false), (0x1101, 8, false),
        (0x11fc, 8, false), (0x1200, 8, false), (0xfffffffc, 8, false),
    ] {
        dword(&mut b, PDATA, rva);
        dword(&mut b, PDATA + 4, size);
        assert_eq!(inspect_arm64(&b).is_ok(), valid, "{rva:x} + {size}");
    }
}

#[test]
fn certificates_use_aligned_file_offsets_outside_sections() {
    let mut b = image();
    b.resize(0x410, 0);
    dword(&mut b, CERT + 4, 8);
    for offset in [0x100, 0x3f8, 0x401, 0x410, 0xfffffff8, 0x400] {
        dword(&mut b, CERT, offset);
        assert_eq!(inspect_arm64(&b).is_ok(), offset == 0x400, "{offset:x}");
    }
}
