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
    sync::atomic::{AtomicU32, AtomicU8, Ordering},
};

static LEVEL: AtomicU8 = AtomicU8::new(0);
pub(super) fn level(level: u8) {
    LEVEL.store(level, Ordering::Relaxed);
}
pub(super) fn on() -> bool {
    LEVEL.load(Ordering::Relaxed) != 0
}
/// A call into the driver: its name and the start of what it gets, and later its answer
pub(super) fn entering(name: &dyn core::fmt::Debug, handle: u64, argument: u64) {
    // Memory of the kernel only, so a plain number is not read.
    if on() && argument >= 0xffff_8000_0000_0000 {
        let words: [u64; 8] = unsafe { (argument as *const [u64; 8]).read_unaligned() };
        crate::serial_println!("NT enters {:?} of {:#x} with {:x?}", name, handle, words);
    }
}
pub(super) fn left(name: &dyn core::fmt::Debug, status: u32) {
    if on() {
        crate::serial_println!("NT left {:?}: {:#x}", name, status);
    }
}
/// Which of the work items never ends?
pub(super) fn work(what: &str, argument: u64) {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    if on() && TOLD.fetch_add(1, Ordering::Relaxed) < 600 {
        crate::serial_println!("NT work {:#x} {} on thread {}", argument, what, crate::task::scheduler::current_tid());
    }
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
    let pairs = [(a, an), (b, bn), (c, cn), (d, dn), (e, en), (f, fn_), (g, gn), (h, hn)];
    let text = describe(pairs.into_iter().take_while(|(p, _)| *p != 0));
    crate::serial_println!("NT trace {:08x}/{}:{}", field::<u32>(guid, 0), number, text);
    0
}
/// Text as it is, small values as numbers
unsafe fn describe(parts: impl Iterator<Item = (u64, u64)>) -> String {
    let mut text = String::new();
    for (p, n) in parts {
        let p = p as *const u8;
        let n = n as usize;
        if (p as usize) < 0x1_0000 {
            // Drivers announce a part and leave it out, or name a field of nothing.
            let _ = write!(text, " [none of {} bytes]", n);
            continue;
        }
        let bytes = core::slice::from_raw_parts(p, n.min(160));
        let plain = |c: &u8| matches!(c, 9 | 10 | 13 | 32..=126);
        let words = n > 4 && bytes[..n.min(160) - 1].iter().all(plain);
        let wide = n > 6 && n % 2 == 0 && bytes.chunks_exact(2).all(|c| c[1] == 0 && (c[0] == 0 || plain(&c[0])));
        let _ = match n {
            _ if words => {
                write!(text, " {}", String::from_utf8_lossy(bytes).trim_end_matches(['\0', '\n', '\r']))
            }
            _ if wide => {
                text.push(' ');
                text.extend(bytes.iter().step_by(2).filter(|c| **c != 0).map(|c| *c as char));
                Ok(())
            }
            1 => write!(text, " {:#x}", *p),
            2 => write!(text, " {:#x}", field::<u16>(p, 0)),
            4 => write!(text, " {:#x}", field::<u32>(p, 0)),
            8 => write!(text, " {:#x}", field::<u64>(p, 0)),
            _ => write!(text, " [{} bytes]", n),
        };
    }
    text
}
/// The newer event interface: turned on through a callback of the driver
unsafe extern "win64" fn provider(id: u64, enable: u64, context: u64, handle: *mut u64) -> u32 {
    handle.write(1);
    if enable != 0 {
        type Enable = unsafe extern "win64" fn(u64, u32, u8, u64, u64, u64, u64);
        let run: Enable = core::mem::transmute(enable);
        run(id, 1, LEVEL.load(Ordering::Relaxed), u64::MAX, 0, 0, context);
    }
    0
}
/// Lines for each kind of event. Some drivers send thousands of the same one,
/// and writing them takes longer than the work they tell about.
const MOST: u32 = 200;
static SENT: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
/// Each kind gets its lines once more, for a moment that matters
pub(super) fn events_again() {
    SENT.iter().for_each(|sent| sent.store(0, Ordering::Relaxed));
}
pub(super) unsafe fn event(descriptor: *const u8, count: u32, data: *const u8) -> u32 {
    let number: u16 = field(descriptor, 0);
    let sent = SENT[number as usize % SENT.len()].fetch_add(1, Ordering::Relaxed);
    if sent >= MOST {
        if sent == MOST {
            crate::serial_println!("NT event {}: no further ones are listed", number);
        }
        return 0;
    }
    // The first parts describe the event and its fields.
    let parts = (0..count.min(24) as usize).map(|i| data.add(i * 16));
    let parts = parts.map(|p| (field::<u64>(p, 0), field::<u32>(p, 8).into()));
    crate::serial_println!("NT event {}:{}", number, describe(parts));
    // The first ones belong to the start of every card. Later ones tell of trouble.
    if number == 10 && (45..85).contains(&sent) {
        super::calls::latest();
    }
    0
}
unsafe extern "win64" fn write(_: u64, d: *const u8, _: u64, count: u32, data: *const u8) -> u32 {
    event(d, count, data)
}
unsafe extern "win64" fn write_transfer(
    _: u64, d: *const u8, _: u64, _: u64, count: u32, data: *const u8,
) -> u32 {
    event(d, count, data)
}
pub(super) fn find(name: &str) -> Option<u64> {
    if LEVEL.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let f = match name {
        "EtwRegisterClassicProvider" => register as *const () as usize,
        "EtwRegister" => provider as *const () as usize,
        "EtwWrite" => write as *const () as usize,
        "EtwWriteTransfer" => write_transfer as *const () as usize,
        "WmiTraceMessage" => message as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
