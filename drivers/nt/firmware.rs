// SPDX-License-Identifier: MIT
//! Tables of the firmware for Windows drivers. The graphics inside a processor
//! of AMD has no memory of its own for its BIOS: it is in the ACPI table VFCT.
//!
//! `SYSTEM_FIRMWARE_TABLE_INFORMATION` of ntddk.h, which is asked for with
//! `SystemFirmwareTableInformation`. Only tables in `SERVED` exist for drivers.
use alloc::vec::Vec;

/// The class of `ZwQuerySystemInformation`
pub const CLASS: u32 = 76;
/// The provider as a number in the source of a driver: 'ACPI'
const ACPI: u32 = u32::from_be_bytes(*b"ACPI");
/// What a driver has a use for
const SERVED: [[u8; 4]; 1] = [*b"VFCT"];
const HEAD: usize = 16;
pub const OK: u32 = 0;
pub const NOT_FOUND: u32 = 0xc000_0225;
pub const TOO_SMALL: u32 = 0xc000_0023;
pub const INVALID: u32 = 0xc000_000d;
pub const WRONG_LENGTH: u32 = 0xc000_0004;
const UNSUPPORTED: u32 = 0xc000_00bb;

/// Ranges of memory, sorted, with those in one that follow each other. The firmware
/// lists more than a hundred, and a driver has room for the few that Windows tells.
pub fn joined(ranges: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut all: Vec<(u64, u64)> = Vec::new();
    for &(start, bytes) in ranges.iter().filter(|r| r.1 != 0) {
        match all.last_mut() {
            Some(last) if start <= last.0 + last.1 => last.1 = last.1.max(start + bytes - last.0),
            _ => all.push((start, bytes)),
        }
    }
    all
}
/// One table, or without a name the list of names.
pub fn find(provider: u32, name: Option<[u8; 4]>, table: impl Fn([u8; 4]) -> Option<Vec<u8>>) -> Result<Vec<u8>, u32> {
    if provider != ACPI {
        return Err(UNSUPPORTED);
    }
    match name {
        None => Ok(SERVED.into_iter().filter(|name| table(*name).is_some()).collect::<Vec<_>>().concat()),
        Some(name) => SERVED.contains(&name).then(|| table(name)).flatten().ok_or(NOT_FOUND),
    }
}
/// Answer in `room`, which starts with provider, action, name and length. Gives
/// the status and the bytes that the whole answer has.
pub fn answer(room: &mut [u8], table: impl Fn([u8; 4]) -> Option<Vec<u8>>) -> (u32, usize) {
    if room.len() < HEAD {
        return (WRONG_LENGTH, HEAD);
    }
    let word = |at: usize| [room[at], room[at + 1], room[at + 2], room[at + 3]];
    let name = match u32::from_le_bytes(word(4)) {
        0 => None,
        // The name has the order of the bytes in the table.
        1 => Some(word(8)),
        _ => return (INVALID, 0),
    };
    let data = match find(u32::from_le_bytes(word(0)), name, table) {
        Ok(data) => data,
        Err(status) => return (status, 0),
    };
    room[12..HEAD].copy_from_slice(&(data.len() as u32).to_le_bytes());
    let whole = HEAD + data.len();
    let Some(place) = room.get_mut(HEAD..whole) else { return (TOO_SMALL, whole) };
    place.copy_from_slice(&data);
    (OK, whole)
}
