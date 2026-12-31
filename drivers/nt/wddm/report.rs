// SPDX-License-Identifier: MIT
//! What a driver has to say about a card that hangs, through DxgkDdiCollectDbgInfo.
//! Windows asks for it right before the reset and puts it into its error report. How it
//! is laid out is up to the vendor, so it goes to the log as it is, and its texts.
use super::{abi_full::Place, engine::Ground};
use alloc::{string::String, vec};

/// VIDEO_TDR_TIMEOUT_DETECTED
const HANGS: u32 = 0x117;
const BYTES: usize = 1 << 20;
const TEXTS: usize = 80;
const SHORTEST: usize = 6;
const LONGEST: usize = 200;

/// DXGKARG_COLLECTDBGINFO
#[repr(C)]
struct Collect {
    reason: u32,
    buffer: u64,
    bytes: u64,
    extension: u64,
}

pub(super) fn write(ground: &impl Ground, adapter: u64) {
    let mut buffer = vec![0u64; BYTES / 8];
    // DXGKARG_COLLECTDBGINFO_EXT: a key, where the card is in its work, six reserved
    let mut extension = [0u32; 8];
    let wish = Collect {
        reason: HANGS,
        buffer: buffer.as_mut_ptr() as u64,
        bytes: BYTES as u64,
        extension: extension.as_mut_ptr() as u64,
    };
    let status = ground.call(Place::CollectDbgInfo, adapter, &raw const wish as u64);
    let raw = unsafe { core::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), BYTES) };
    let used = raw.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    crate::serial_println!(
        "NT display: report of the driver {:#x}, {} bytes, key {:#x}, at {:#x} of its work",
        status, used, extension[0], extension[1]
    );
    // The rest needs a tool of the vendor. Empty lines are left out.
    for (i, line) in raw[..used].chunks(128).enumerate().filter(|(_, l)| l.iter().any(|b| *b != 0)) {
        let mut text = String::with_capacity(256);
        let digit = |n: u8| char::from(b"0123456789abcdef"[n as usize & 15]);
        line.iter().for_each(|b| text.extend([digit(b >> 4), digit(*b)]));
        crate::serial_println!("NT report {:x} {}", i * 128, text);
    }
    // Texts of one byte for each character, then of two
    let mut left = TEXTS;
    for step in [1, 2] {
        let mut text = String::new();
        for unit in raw[..used].chunks_exact(step).chain([&[0u8, 0][..step]]) {
            let plain = (unit[0] == b' ' || unit[0].is_ascii_graphic()) && unit[1..].iter().all(|b| *b == 0);
            if plain && text.len() < LONGEST {
                text.push(unit[0] as char);
                continue;
            }
            if text.len() >= SHORTEST && left != 0 {
                left -= 1;
                crate::serial_println!("NT display:   says {}", text);
            }
            text.clear();
        }
    }
}
