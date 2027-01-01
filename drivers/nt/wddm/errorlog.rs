// SPDX-License-Identifier: MIT
//! Entries for the event log of Windows. A graphics driver writes there what went
//! wrong on its card. They go to the serial log.
use super::super::{
    memory,
    storport::{field, set},
};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

/// ERROR_LOG_MAXIMUM_SIZE and the room before an entry that holds its length
const MOST: u8 = 240;
const HEAD: usize = 16;
/// IO_ERROR_LOG_PACKET: start of the data
const DATA: usize = 0x28;
const LINES: u32 = 60;

unsafe extern "win64" fn allocate(_object: u64, bytes: u8) -> *mut u8 {
    if (bytes as usize) < DATA || bytes > MOST {
        return core::ptr::null_mut();
    }
    let place = memory::allocate(HEAD + bytes as usize);
    if place.is_null() {
        return place;
    }
    place.write_bytes(0, HEAD + bytes as usize);
    set(place, 0, u64::from(bytes));
    place.add(HEAD)
}

/// The entry belongs to the system from here on.
unsafe extern "win64" fn write(entry: *mut u8) {
    static WRITTEN: AtomicU32 = AtomicU32::new(0);
    if entry.is_null() {
        return;
    }
    let start = entry.sub(HEAD);
    if WRITTEN.fetch_add(1, Ordering::Relaxed) < LINES {
        let bytes = field::<u64>(start, 0) as usize;
        let all = core::slice::from_raw_parts(entry, bytes);
        let (length, strings): (u16, u16) = (field(entry, 2), field(entry, 6));
        let data = &all[DATA..(DATA + length as usize).min(bytes)];
        let words: Vec<u32> = data.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let text = all.get(strings as usize..).filter(|_| strings as usize >= DATA).unwrap_or(&[]);
        let text: String = text
            .chunks_exact(2)
            .map(|c| char::from_u32(u16::from_le_bytes([c[0], c[1]]).into()).unwrap_or('?'))
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        crate::serial_println!(
            "NT display: event log {:#x} unique {:#x} status {:#x} data {:x?} text {}",
            field::<u32>(entry, 0xc), field::<u32>(entry, 0x10), field::<u32>(entry, 0x14), words, text.trim()
        );
        // Entries have to do with trouble. Say what the driver did just before, if all calls are named.
        crate::drivers::nt::calls::latest();
    }
    memory::free(start);
}
/// An entry that is not written after all
unsafe extern "win64" fn free(entry: *mut u8) {
    if !entry.is_null() {
        memory::free(entry.sub(HEAD));
    }
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "IoAllocateErrorLogEntry" => allocate as *const () as usize,
        "IoWriteErrorLogEntry" => write as *const () as usize,
        "IoFreeErrorLogEntry" => free as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
