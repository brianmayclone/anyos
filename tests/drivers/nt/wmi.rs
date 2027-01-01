// SPDX-License-Identifier: MIT
//! Host tests for the raw SMBIOS WMI block and its domain-local references.
extern crate alloc;

mod arch {
    pub mod x86 {
        pub mod smbios {
            use std::cell::Cell;

            // RawSMBIOSData header followed by the type 127 end marker.
            pub const RAW: &[u8] = &[0, 3, 5, 0, 6, 0, 0, 0, 127, 4, 0xff, 0xff, 0, 0];
            thread_local! { pub static PRESENT: Cell<bool> = const { Cell::new(true) }; }
            pub fn raw() -> Option<&'static [u8]> {
                PRESENT.get().then_some(RAW)
            }
        }
    }
}

mod context {
    use core::sync::atomic::AtomicUsize;
    use std::cell::Cell;

    pub struct Domain {
        pub smbios: AtomicUsize,
    }

    fn new() -> &'static Domain {
        Box::leak(Box::new(Domain { smbios: AtomicUsize::new(0) }))
    }

    thread_local! {
        static FIRST: &'static Domain = new();
        static SECOND: &'static Domain = new();
        pub static OTHER: Cell<bool> = const { Cell::new(false) };
    }

    pub fn domain() -> Option<&'static Domain> {
        Some(if OTHER.get() { SECOND.with(|d| *d) } else { FIRST.with(|d| *d) })
    }
}

#[path = "../../../drivers/nt/wmi.rs"]
mod wmi;

use arch::x86::smbios::{PRESENT, RAW};
use core::ptr::null_mut;

const GUID: [u8; 16] = [
    0x50, 0x08, 0x68, 0x8f, 0x84, 0xa5, 0xd1, 0x11,
    0xbf, 0x38, 0x00, 0xa0, 0xc9, 0x06, 0x29, 0x10,
];
const MISSING: u32 = 0xc000_0295;
const DENIED: u32 = 0xc000_0022;
const INVALID_HANDLE: u32 = 0xc000_0008;
const SMALL: u32 = 0xc000_0023;

fn open() -> u64 {
    let mut handle = 0;
    assert_eq!(unsafe { wmi::open(&GUID, 1, &mut handle) }, 0);
    assert_ne!(handle, 0);
    handle
}

fn size(handle: u64) -> u32 {
    let mut needed = 0;
    assert_eq!(unsafe { wmi::query(handle, &mut needed, null_mut()) }, SMALL);
    assert!(needed >= 72 + RAW.len() as u32);
    needed
}

fn invalid(handle: u64) {
    let mut len = 128;
    let mut data = [0xa5; 128];
    assert_eq!(unsafe { wmi::query(handle, &mut len, data.as_mut_ptr()) }, INVALID_HANDLE);
    assert_eq!(data, [0xa5; 128]);
}

#[test]
fn only_query_access_to_present_raw_smbios_is_supported() {
    let mut unknown = GUID;
    unknown[15] ^= 1;
    let mut out = 0;
    unsafe {
        assert_eq!(wmi::open(&unknown, 1, &mut out), MISSING);
        for access in [0, 2, 3, u32::MAX] {
            assert_eq!(wmi::open(&GUID, access, &mut out), DENIED);
        }
        PRESENT.set(false);
        assert_eq!(wmi::open(&GUID, 1, &mut out), MISSING);
        PRESENT.set(true);
    }
    assert_eq!(out, 0);
    invalid(0xdead_beef);
}

#[test]
fn all_data_reports_size_and_returns_one_fixed_raw_instance() {
    let handle = open();
    let needed = size(handle);
    let mut data = vec![0xa5; needed as usize + 16];
    let mut len = needed - 1;
    unsafe {
        let out = data.as_mut_ptr().add(8);
        assert_eq!(wmi::query(handle, &mut len, out), SMALL);
        assert_eq!(len, needed);
        assert!(data.iter().all(|&b| b == 0xa5));
        assert_eq!(wmi::query(handle, &mut len, out), 0);
        wmi::dereference(handle);
    }
    assert_eq!(len, needed);
    assert_eq!(&data[..8], &[0xa5; 8]);
    assert_eq!(&data[data.len() - 8..], &[0xa5; 8]);
    let node = &data[8..data.len() - 8];
    let word = |at: usize| u32::from_le_bytes(node[at..at + 4].try_into().unwrap());
    assert_eq!(word(0), needed);
    assert_eq!(node[24..40], GUID);
    assert_eq!(word(44), 0x11);
    let offset = word(48) as usize;
    assert_eq!(offset % 8, 0);
    assert_eq!(word(52), 1);
    assert_eq!(word(56), 64);
    assert_eq!(word(60) as usize, RAW.len());
    assert_eq!(word(64), 68);
    let name_bytes = usize::from(u16::from_le_bytes([node[68], node[69]]));
    assert!(name_bytes > 0 && name_bytes % 2 == 0);
    assert!(70 + name_bytes <= offset);
    let name: Vec<_> = node[70..70 + name_bytes].chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    assert_eq!(String::from_utf16(&name).unwrap(), "SMBiosData");
    assert_eq!(&node[offset..offset + RAW.len()], RAW);
}

#[test]
fn extra_reference_keeps_block_alive_until_final_release() {
    let handle = open();
    let needed = size(handle);
    wmi::reference(handle);
    wmi::dereference(handle);
    assert_eq!(size(handle), needed);
    wmi::dereference(handle);
    wmi::dereference(handle);
    wmi::reference(handle);
    invalid(handle);
}

#[test]
fn other_domain_cannot_use_or_release_the_first_domains_block() {
    let first = open();
    let needed = size(first);
    context::OTHER.set(true);
    invalid(first);
    wmi::dereference(first);
    let second = open();
    assert_eq!(size(second), needed);
    wmi::dereference(second);
    invalid(second);
    context::OTHER.set(false);
    assert_eq!(size(first), needed);
    wmi::dereference(first);
    invalid(first);
}

#[test]
fn null_arguments_and_repeated_opens() {
    let mut out = 1;
    let invalid_parameter = 0xc000_000d;
    unsafe {
        assert_eq!(wmi::open(core::ptr::null(), 1, &mut out), invalid_parameter);
        assert_eq!(out, 0);
        assert_eq!(wmi::open(&GUID, 1, null_mut()), invalid_parameter);
        let first = open();
        let other = open();
        wmi::dereference(first);
        let mut len = size(other);
        assert_eq!(wmi::query(other, null_mut(), null_mut()), invalid_parameter);
        assert_eq!(wmi::query(other, &mut len, null_mut()), invalid_parameter);
        wmi::dereference(other);
        invalid(other);
    }
}
