//! The real-time clock of ARM64 computers, a PL031.
//!
//! It counts seconds since 1970. QEMU virt has it at a fixed address, in the
//! same device mapping as the serial port.

use core::sync::atomic::{AtomicI32, Ordering};

pub mod civil;

const REGISTERS: usize = 0xFFFF_0000_C000_0000 + 0x0901_0000;
const DATA: *const u32 = REGISTERS as *const u32;
const LOAD: *mut u32 = (REGISTERS + 0x08) as *mut u32;

/// Seconds that the clock is ahead of UTC. A computer shared with Windows
/// keeps local time in it. Everything outside this file sees UTC.
static AHEAD: AtomicI32 = AtomicI32::new(0);

fn shown() -> i64 {
    // SAFETY: the data register is mapped as device memory, and reading it has
    // no effect.
    unsafe { DATA.read_volatile() as i64 }
}

/// Seconds since 1970 in UTC.
pub fn unix_secs() -> u64 {
    (shown() - AHEAD.load(Ordering::Relaxed) as i64).max(0) as u64
}

/// Time from the hardware clock
#[derive(Debug, Clone, Copy)]
pub struct RtcTime {
    pub seconds: u8,
    pub minutes: u8,
    pub hours: u8,
    pub day: u8,
    pub month: u8,
    pub year: u16,
}

/// What the hardware clock says, in UTC
pub fn read_time() -> RtcTime {
    let (year, month, day, hours, minutes, seconds) = civil::from_unix(unix_secs() as i64);
    RtcTime { seconds, minutes, hours, day, month, year }
}

/// The current time in UTC without the hardware clock: year, month, day, hour,
/// minute, second. The kernel's own clock began with it.
pub fn read_datetime() -> civil::Date {
    civil::from_unix(crate::time::wall_clock_unix_secs() as i64)
}

/// The hardware clock went on alone, as while the computer sleeps for days.
pub fn follow() {
    crate::time::clock_was_set(unix_secs());
}

/// Quarters of an hour that the hardware clock is ahead of UTC.
pub fn quarters_ahead() -> i8 {
    (AHEAD.load(Ordering::Relaxed) / 900) as i8
}

/// Set the clock to a time in UTC. The hardware clock shows `quarters` more
/// and is not touched if it already does.
pub fn set_utc(unix: i64, quarters: i8) {
    let ahead = quarters as i32 * 900;
    let target = unix + ahead as i64;
    if (shown() - target).abs() > 1 {
        // SAFETY: the load register is mapped as device memory. The clock goes
        // on from the new value.
        unsafe { LOAD.write_volatile(target as u32) };
    }
    AHEAD.store(ahead, Ordering::Relaxed);
    crate::time::clock_was_set(unix as u64);
}
