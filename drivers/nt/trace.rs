// SPDX-License-Identifier: MIT
//! Trace messages that Windows drivers write for their developers. They are
//! off by default. `trace=4` in `driver.conf` sends them to the serial log.
//!
//! A message has no text, only the identifier of its source file, a number
//! and its arguments. Function names among them still tell a lot.
use super::storport::{field, set};
use alloc::string::String;
use core::{
    fmt::Write,
    sync::atomic::{AtomicU8, Ordering},
};

static LEVEL: AtomicU8 = AtomicU8::new(0);
pub(super) fn level(level: u8) {
    LEVEL.store(level, Ordering::Relaxed);
}
pub(super) fn on() -> bool {
    LEVEL.load(Ordering::Relaxed) != 0
}
/// The provider hands over its control block: next block at 0x10, session at
/// 0x18, level at 0x29, flags at 0x2c.
unsafe extern "win64" fn register(
    _guid: u64,
    _kind: u32,
    _callback: u64,
    block: *mut u8,
    handle: *mut u64,
) -> u32 {
    handle.write(1);
    set(block, 0x18, 1u64);
    set(block, 0x29, LEVEL.load(Ordering::Relaxed));
    set(block, 0x2c, u32::MAX);
    0
}
/// Pairs of address and length follow the number, up to an empty address.
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn message(
    _session: u64, _flags: u32, guid: *const u8, number: u16,
    a: u64, an: u64, b: u64, bn: u64, c: u64, cn: u64, d: u64, dn: u64,
    e: u64, en: u64, f: u64, fn_: u64, g: u64, gn: u64, h: u64, hn: u64,
) -> u32 {
    let mut text = String::new();
    let pairs = [(a, an), (b, bn), (c, cn), (d, dn), (e, en), (f, fn_), (g, gn), (h, hn)];
    for (p, n) in pairs.into_iter().take_while(|(p, _)| *p != 0) {
        let p = p as *const u8;
        let n = n as usize;
        let bytes = core::slice::from_raw_parts(p, n.min(120));
        let words = n > 4 && bytes[..n.min(120) - 1].iter().all(|c| matches!(c, 9 | 10 | 13 | 32..=126));
        let _ = match n {
            _ if words => write!(text, " {}", String::from_utf8_lossy(bytes).trim_end_matches(['\0', '\n', '\r'])),
            1 => write!(text, " {:#x}", *p),
            2 => write!(text, " {:#x}", field::<u16>(p, 0)),
            4 => write!(text, " {:#x}", field::<u32>(p, 0)),
            8 => write!(text, " {:#x}", field::<u64>(p, 0)),
            _ => write!(text, " [{} bytes]", n),
        };
    }
    crate::serial_println!("NT trace {:08x}/{}:{}", field::<u32>(guid, 0), number, text);
    0
}
pub(super) fn find(name: &str) -> Option<u64> {
    if LEVEL.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let f = match name {
        "EtwRegisterClassicProvider" => register as *const () as usize,
        "WmiTraceMessage" => message as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
