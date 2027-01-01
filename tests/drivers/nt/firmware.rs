// SPDX-License-Identifier: MIT
//! Host tests of the firmware tables for Windows drivers.
extern crate alloc;
#[path = "../../../drivers/nt/firmware.rs"]
mod firmware;
use firmware::*;

fn ask(provider: u32, action: u32, name: &[u8; 4], room: usize) -> (u32, usize, Vec<u8>) {
    let mut all = vec![0xaa; room];
    let head = [provider.to_le_bytes(), action.to_le_bytes(), *name, [0; 4]].concat();
    let n = room.min(16);
    all[..n].copy_from_slice(&head[..n]);
    // The computer has these, and no others.
    let table = |name: [u8; 4]| [b"FACP", b"VFCT"].contains(&&name).then(|| (0..100).collect());
    let (status, whole) = answer(&mut all, table);
    (status, whole, all)
}
const ACPI: u32 = 0x4143_5049;

#[test]
fn a_table_is_copied_with_its_length() {
    let (status, whole, all) = ask(ACPI, 1, b"VFCT", 120);
    assert_eq!((status, whole), (OK, 116));
    assert_eq!(all[12..16], 100u32.to_le_bytes());
    assert_eq!(all[16..116], (0..100).collect::<Vec<u8>>());
    assert_eq!(all[116..], [0xaa; 4]); // nothing behind it
}
#[test]
fn a_driver_learns_the_length_first() {
    for room in [16, 115] {
        let (status, whole, all) = ask(ACPI, 1, b"VFCT", room);
        assert_eq!((status, whole), (TOO_SMALL, 116));
        assert_eq!(all[12..16], 100u32.to_le_bytes());
        assert!(all[16..].iter().all(|b| *b == 0xaa));
    }
}
#[test]
fn the_list_has_only_what_is_served() {
    let (status, whole, all) = ask(ACPI, 0, &[0; 4], 24);
    assert_eq!((status, whole, &all[16..]), (OK, 20, &b"VFCT\xaa\xaa\xaa\xaa"[..]));
    assert_eq!(ask(ACPI, 1, b"FACP", 120).0, NOT_FOUND);
}
#[test]
fn the_interface_of_display_drivers_gives_the_same() {
    let table = |name: [u8; 4]| [b"FACP", b"VFCT"].contains(&&name).then(|| vec![7; 9]);
    assert_eq!(find(ACPI, None, table), Ok(b"VFCT".to_vec()));
    assert_eq!(find(ACPI, None, |_| None), Ok(vec![]));
    assert_eq!(find(ACPI, Some(*b"VFCT"), table), Ok(vec![7; 9]));
    assert_eq!(find(ACPI, Some(*b"FACP"), table), Err(NOT_FOUND));
    assert_eq!(find(u32::from_be_bytes(*b"FIRM"), None, table), Err(0xc000_00bb));
}
#[test]
fn neighbours_in_memory_become_one_range() {
    let all = [(0, 0x1000), (0x1000, 0x2000), (0x3000, 0), (0x4000, 0x1000), (0x4800, 0x100), (0x4f00, 0x300)];
    assert_eq!(joined(&all), [(0, 0x3000), (0x4000, 0x1200)]);
    assert_eq!(joined(&[]), []);
}
#[test]
fn everything_else_is_refused() {
    assert_eq!(ask(ACPI, 1, b"TCFV", 120).0, NOT_FOUND);
    assert_eq!(ask(ACPI, 2, b"VFCT", 120).0, INVALID);
    assert_eq!(ask(u32::from_be_bytes(*b"RSMB"), 1, &[0; 4], 120).0, 0xc000_00bb);
    for room in [0, 15] {
        assert_eq!(ask(ACPI, 1, b"VFCT", room).0, WRONG_LENGTH);
    }
}
