// SPDX-License-Identifier: MIT
//! Read-only WMI data blocks. The boot snapshot is immutable and shared,
//! while each driver domain holds its own references to the block object.
use super::context;
use crate::arch::x86::smbios;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

// MSSmBios_RawSMBiosTables, in Windows GUID memory order.
const RAW: [u8; 16] = [
    0x50, 0x08, 0x68, 0x8f, 0x84, 0xa5, 0xd1, 0x11,
    0xbf, 0x38, 0x00, 0xa0, 0xc9, 0x06, 0x29, 0x10,
];
const QUERY: u32 = 1;
const MISSING: u32 = 0xc000_0295;
const INVALID: u32 = 0xc000_000d;
const BAD_HANDLE: u32 = 0xc000_0008;

pub(super) unsafe extern "win64" fn open(guid: *const [u8; 16], access: u32, out: *mut u64) -> u32 {
    if out.is_null() { return INVALID; }
    out.write_unaligned(0);
    if guid.is_null() { return INVALID; }
    if guid.read_unaligned() != RAW || smbios::raw().is_none() { return MISSING; }
    if access != QUERY { return 0xc000_0022; }
    let Some(domain) = context::domain() else { return BAD_HANDLE };
    let block = &domain.smbios;
    if block.fetch_update(Relaxed, Relaxed, |n| n.checked_add(1)).is_err() {
        return 0xc000_009a;
    }
    out.write_unaligned(core::ptr::from_ref(block) as u64);
    0
}

// Compare the opaque pointer without following it. Other NT objects retain
// their previous no-op reference behaviour. Only open can revive a block.
fn own(object: u64) -> Option<&'static AtomicUsize> {
    let block = &context::domain()?.smbios;
    (object == core::ptr::from_ref(block) as u64).then_some(block)
}

pub(super) extern "win64" fn reference(object: u64) -> u64 {
    let Some(block) = own(object) else { return 0 };
    block.fetch_update(Relaxed, Relaxed, |n| {
        if n == 0 { None } else { n.checked_add(1) }
    }).map_or(0, |n| (n + 1) as u64)
}

pub(super) extern "win64" fn dereference(object: u64) -> u64 {
    let Some(block) = own(object) else { return 0 };
    block.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1)).map_or(0, |n| (n - 1) as u64)
}

pub(super) unsafe extern "win64" fn query(object: u64, size: *mut u32, out: *mut u8) -> u32 {
    if size.is_null() { return INVALID; }
    if !own(object).is_some_and(|count| count.load(Relaxed) != 0) { return BAD_HANDLE; }
    let Some(raw) = smbios::raw() else { return MISSING };
    // Win64 WNODE_ALL_DATA with one counted instance name, followed by
    // the eight-byte-aligned RawSMBIOSData header and firmware bytes.
    const NAME: &str = "SMBiosData";
    const OFFSETS: usize = 64;
    const LABEL: usize = OFFSETS + 4;
    const DATA: usize = (LABEL + 2 + NAME.len() * 2 + 7) & !7;
    let Ok(total) = u32::try_from(DATA + raw.len()) else { return 0xc000_0095 };
    let room = size.read_unaligned();
    size.write_unaligned(total);
    if room < total { return 0xc000_0023; }
    if out.is_null() { return INVALID; }
    let mut header = [0u8; DATA];
    for (offset, value) in [
        (0, total), (44, 0x11), // ALL_DATA | FIXED_INSTANCE_SIZE
        (48, DATA as u32), (52, 1), (56, OFFSETS as u32), (60, raw.len() as u32),
        (OFFSETS, LABEL as u32),
    ] {
        header[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    header[24..40].copy_from_slice(&RAW);
    header[LABEL..LABEL + 2].copy_from_slice(&(NAME.len() as u16 * 2).to_le_bytes());
    for (i, unit) in NAME.encode_utf16().enumerate() {
        let start = LABEL + 2 + i * 2;
        header[start..start + 2].copy_from_slice(&unit.to_le_bytes());
    }
    out.copy_from_nonoverlapping(header.as_ptr(), DATA);
    out.add(DATA).copy_from_nonoverlapping(raw.as_ptr(), raw.len());
    0
}
