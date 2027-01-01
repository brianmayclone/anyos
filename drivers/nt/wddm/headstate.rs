// SPDX-License-Identifier: MIT
//! Only for tests: what the display part of an NVIDIA card does, every few seconds in the log.
//! A readback of memory cannot tell a picture on the monitor from a black one. This only reads,
//! and only what NVIDIA names in its open kernel modules (MIT), for display versions 3 to 5:
//! `swref/published/disp/v0*_*/dev_disp.h` for the registers, and `class/clca7d.h` and
//! `class/clca7e.h` for the settings in them. `tests/drivers/nt/headstate.py` reads the lines.
use super::{super::{context, memory::Registers}, adapter::Adapter};
use alloc::{string::String, vec::Vec};
use core::{fmt::Write, sync::atomic::{AtomicU64, AtomicU32, Ordering}};

const NVIDIA: u16 = 0x10de;
const EVERY_MS: u32 = 4000;
/// For five minutes
const TIMES: u32 = 75;
const HEADS: u32 = 4;
const WINDOWS: u32 = 8;
/// An RTX 5090 refuses the fifth.
const OUTPUTS: u32 = 4;
/// The registers of the display part, NV_PDISP and NV_UDISP
const FROM: u64 = 0x61_0000;
const BYTES: usize = 0xe_2000;

/// NV_PDISP_FE_CHNSTATUS_CORE, and _WIN for the first window
const CORE: u32 = 0x61_0630;
const WINDOW: u32 = 0x61_0664;
/// NV_PDISP_FE_CORE_HEAD_STATE. Bits 8 and 9: 0 asleep, 1 snoozes, 2 awake
const HEAD: u32 = 0x61_2078;
/// NV_PDISP_RG_DPCA: the line that goes out now, and above it the number of the picture
const LINE: u32 = 0x61_6330;
/// NV_PDISP_POSTCOMP_LOADV_COUNTER since version 5.1
const LOADS: u32 = 0x61_a11c;
/// NV_UDISP_FE_CHN_ARMED_BASEADR_CORE: the settings that count now
const ARMED: u32 = 0x68_8000;
/// NV_UDISP_FE_CHN_ASSY_BASEADR_WIN: the last settings of a window
const PLANE: u32 = 0x69_0000;
/// HEAD_SET_* without the checksums and semaphores, from 0x2000 on, 0x800 for each head
const OF_HEAD: [(u32, u32); 24] = [
    (0x000, 0x010), (0x014, 0x024), (0x028, 0x038), (0x044, 0x050), (0x058, 0x074), (0x078, 0x084), (0x098, 0x0b0),
    (0x0b8, 0x0cc), (0x0d0, 0x0d4), (0x158, 0x174), (0x178, 0x17c), (0x18c, 0x190), (0x194, 0x1a4), (0x1a8, 0x1ac),
    (0x218, 0x21c), (0x220, 0x230), (0x238, 0x274), (0x280, 0x288), (0x29c, 0x360), (0x364, 0x370), (0x37c, 0x380),
    (0x3a0, 0x480), (0x484, 0x488), (0x49c, 0x4d0),
];
/// SET_SIZE to SET_PLANAR_STORAGE, the place in the picture, sizes, mixing, the table of colours
const OF_WINDOW: [(u32, u32); 6] =
    [(0x224, 0x23c), (0x290, 0x29c), (0x2a4, 0x2a8), (0x2ec, 0x2f8), (0x308, 0x30c), (0x440, 0x444)];

static AT: AtomicU64 = AtomicU64::new(0);
static ROUND: AtomicU32 = AtomicU32::new(0);
/// Groups of settings that the card refuses, a bit for each
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// The card has started. One watcher, for the card that started last.
pub(super) fn begins(adapter: &Adapter) {
    let first = adapter.memory().first().copied();
    let Some((at, _)) = first.filter(|(_, bytes)| adapter.vendor() == NVIDIA && *bytes >= FROM + BYTES as u64) else { return };
    AT.store(at, Ordering::Release);
    REFUSED.store(0, Ordering::Release);
    ROUND.fetch_add(1, Ordering::AcqRel);
    crate::task::scheduler::spawn_worker(watch, 50, "nt_heads");
}
/// Its driver is about to stop.
pub(super) fn ends() {
    ROUND.fetch_add(1, Ordering::AcqRel);
}

extern "C" fn watch() {
    let round = ROUND.load(Ordering::Acquire);
    if let Some(card) = Registers::new(AT.load(Ordering::Acquire) + FROM, BYTES, false) {
        let read = |at: u32| unsafe { ((card.base + u64::from(at) - FROM) as *const u32).read_volatile() };
        let mut before = Vec::new();
        for n in 0..TIMES {
            for _ in 0..EVERY_MS / 100 {
                context::pause(100);
                if ROUND.load(Ordering::Acquire) != round {
                    break;
                }
            }
            if ROUND.load(Ordering::Acquire) != round {
                break;
            }
            tell(n, &read, &mut before);
        }
    }
    crate::task::scheduler::exit_current(0);
}

fn tell(n: u32, read: &dyn Fn(u32) -> u32, before: &mut Vec<(u32, u32)>) {
    let mut text = String::new();
    let _ = write!(text, "core {:08x}", read(CORE));
    for h in 0..HEADS {
        let state = read(HEAD + h * 0x800);
        let (line, loads) = (read(LINE + h * 0x800), read(LOADS + h * 0x400));
        context::pause(3);
        let _ = write!(text, ", head {h} {state:08x} {line:08x} {:08x} {loads:x}", read(LINE + h * 0x800));
    }
    for w in 0..WINDOWS {
        let _ = write!(text, ", window {w} {:08x}", read(WINDOW + w * 4));
    }
    crate::serial_println!("NT heads: {n} {text}");
    let mut now = Vec::new();
    // One that is refused is an error on the bus of the card, which its driver would take for
    // its own. After the first of a group the rest of it is left alone, until the next start.
    let mut take = |group: u32, from: u32, to: u32| {
        for at in (from..to).step_by(4) {
            if REFUSED.load(Ordering::Acquire) >> group & 1 != 0 {
                return;
            }
            match read(at) {
                0 => {}
                value if value >> 16 == 0xbadf => {
                    REFUSED.fetch_or(1 << group, Ordering::AcqRel);
                    crate::serial_println!("NT heads: {n} refused {at:x}={value:x}, no more of group {group}");
                }
                value => now.push((at, value)),
            }
        }
    };
    (0..OUTPUTS).for_each(|i| take(0, ARMED + 0x300 + i * 0x20, ARMED + 0x304 + i * 0x20));
    (0..WINDOWS).for_each(|i| take(1, ARMED + 0x1000 + i * 0x80, ARMED + 0x1004 + i * 0x80));
    for h in (0..HEADS).filter(|h| read(HEAD + h * 0x800) >> 8 & 3 != 0) {
        for (i, (from, to)) in (2..).zip(OF_HEAD) {
            take(i, ARMED + 0x2000 + h * 0x800 + from, ARMED + 0x2000 + h * 0x800 + to);
        }
    }
    for w in (0..WINDOWS).filter(|w| read(WINDOW + w * 4) >> 16 & 0xf > 1) {
        for (i, (from, to)) in (26..).zip(OF_WINDOW) {
            take(i, PLANE + w * 0x1000 + from, PLANE + w * 0x1000 + to);
        }
    }
    if now != *before {
        for part in now.chunks(12) {
            let mut text = String::new();
            part.iter().for_each(|(at, value)| { let _ = write!(text, " {at:x}={value:x}"); });
            crate::serial_println!("NT heads: {n} set{text}");
        }
        *before = now;
    }
}
