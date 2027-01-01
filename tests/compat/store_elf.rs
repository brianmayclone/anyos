//! rustc --edition 2021 --test tests/compat/store_elf.rs -o build/store-elf
#[path = "../../libs/liblxecore/src/elf/header.rs"]
mod header;

use header::is_x86_64_executable;

const CODE: usize = 64 + 56;
const BASE: u64 = 0x400000;

// One read/execute segment maps the ELF header, program header and exit(0).
fn image(kind: u16) -> Vec<u8> {
    let base = if kind == 3 { 0 } else { BASE };
    let mut elf = vec![0u8; CODE];
    elf.extend_from_slice(&[0x31, 0xff, 0xb8, 60, 0, 0, 0, 0x0f, 0x05]);
    let size = elf.len() as u64;
    elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    elf[16..18].copy_from_slice(&kind.to_le_bytes());
    elf[18] = 62; // EM_X86_64
    elf[20] = 1; // EV_CURRENT
    elf[24..32].copy_from_slice(&(base + CODE as u64).to_le_bytes());
    elf[32..40].copy_from_slice(&64u64.to_le_bytes());
    elf[52] = 64;
    elf[54] = 56;
    elf[56] = 1;
    elf[64] = 1; // PT_LOAD
    elf[68] = 5; // PF_R | PF_X
    elf[80..88].copy_from_slice(&base.to_le_bytes());
    elf[96..104].copy_from_slice(&size.to_le_bytes());
    elf[104..112].copy_from_slice(&size.to_le_bytes());
    elf[112..120].copy_from_slice(&4096u64.to_le_bytes());
    elf
}

#[test]
fn accepts_exec_and_position_independent_images() {
    assert!(is_x86_64_executable(&image(2)));
    assert!(is_x86_64_executable(&image(3)));
}

#[test]
fn rejects_truncated_header_table_and_load_segment() {
    let elf = image(2);
    for len in [0, 20, 63, CODE - 1, elf.len() - 1] {
        assert!(!is_x86_64_executable(&elf[..len]), "length {len}");
    }
}

#[test]
fn rejects_incompatible_format_and_machine() {
    for (offset, value) in [(0, 0), (4, 1), (5, 2), (16, 1), (18, 183)] {
        let mut elf = image(2);
        elf[offset] = value;
        assert!(!is_x86_64_executable(&elf), "offset {offset}");
    }
}

#[test]
fn requires_an_entry_in_an_executable_load_segment() {
    for (offset, value) in [(64, 0), (68, 4)] {
        let mut elf = image(2);
        elf[offset] = value;
        assert!(!is_x86_64_executable(&elf), "offset {offset}");
    }
    let mut elf = image(2);
    for entry in [0, BASE - 1, BASE + elf.len() as u64] {
        elf[24..32].copy_from_slice(&entry.to_le_bytes());
        assert!(!is_x86_64_executable(&elf), "entry {entry:#x}");
    }
}

#[test]
fn rejects_overflow_and_a_truncated_second_segment() {
    for offset in [32, 72, 80, 96, 104] {
        let mut elf = image(2);
        elf[offset..offset + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(!is_x86_64_executable(&elf), "offset {offset}");
    }
    let mut elf = image(2);
    elf.splice(CODE..CODE, [0; 56]);
    elf[56] = 2;
    elf[24..32].copy_from_slice(&(BASE + CODE as u64 + 56).to_le_bytes());
    let size = elf.len() as u64;
    elf[96..104].copy_from_slice(&size.to_le_bytes());
    elf[104..112].copy_from_slice(&size.to_le_bytes());
    elf[CODE] = 1;
    elf[CODE + 8..CODE + 16].copy_from_slice(&size.to_le_bytes());
    elf[CODE + 32] = 1;
    elf[CODE + 40] = 1;
    assert!(!is_x86_64_executable(&elf));
    elf.push(0);
    assert!(is_x86_64_executable(&elf));
}
