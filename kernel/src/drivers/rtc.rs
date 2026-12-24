//! CMOS Real-Time Clock (RTC) driver.
//!
//! Reads the current date and time from the MC146818 RTC via I/O ports 0x70/0x71.
//! Handles BCD-to-binary conversion and 12-hour to 24-hour format.

use crate::arch::x86::port::{inb, outb};
use core::sync::atomic::{AtomicI32, Ordering};

pub mod civil;

/// Seconds that the hardware clock is ahead of UTC. A computer shared with
/// Windows keeps local time in it. Everything outside this file sees UTC.
/// Changed only under the `CMOS` lock.
static AHEAD: AtomicI32 = AtomicI32::new(0);

// The CMOS index register is shared by all CPUs. Keep a complete RTC
// sample (including mode B) or NVRAM operation under one IRQ-safe lock.
// A racing index write can otherwise interpret a BCD year 0x26 as 2038.
static CMOS: crate::sync::spinlock::Spinlock<()> = crate::sync::spinlock::Spinlock::new(());

/// Time from RTC
#[derive(Debug, Clone, Copy)]
pub struct RtcTime {
    pub seconds: u8,
    pub minutes: u8,
    pub hours: u8,
    pub day: u8,
    pub month: u8,
    pub year: u16,
}

fn read_cmos(reg: u8) -> u8 {
    unsafe {
        outb(0x70, reg);
        inb(0x71)
    }
}

fn write_cmos(reg: u8, val: u8) {
    unsafe {
        outb(0x70, reg);
        outb(0x71, val);
    }
}

fn bcd_to_binary(bcd: u8) -> u8 {
    (bcd & 0x0F) + ((bcd >> 4) * 10)
}

fn binary_to_bcd(val: u8) -> u8 {
    ((val / 10) << 4) | (val % 10)
}

fn is_updating() -> bool {
    unsafe {
        outb(0x70, 0x0A);
        inb(0x71) & 0x80 != 0
    }
}

/// The current time in UTC
pub fn read_time() -> RtcTime {
    let (shown, ahead) = read_shown();
    if ahead == 0 {
        return shown;
    }
    let (year, month, day, hours, minutes, seconds) = civil::from_unix(shown.unix() - ahead as i64);
    RtcTime { seconds, minutes, hours, day, month, year }
}

impl RtcTime {
    fn unix(&self) -> i64 {
        civil::to_unix((self.year, self.month, self.day, self.hours, self.minutes, self.seconds))
    }
}

/// What the hardware clock shows, and how far that is ahead of UTC.
fn read_shown() -> (RtcTime, i32) {
    let (mut seconds, mut minutes, mut hours, mut day, mut month, mut year, reg_b, ahead) = loop {
        let _guard = CMOS.lock();
        if is_updating() {
            core::hint::spin_loop();
            continue;
        }
        let seconds = read_cmos(0x00);
        let minutes = read_cmos(0x02);
        let hours = read_cmos(0x04);
        let day = read_cmos(0x07);
        let month = read_cmos(0x08);
        let year = read_cmos(0x09) as u16;
        let mode = read_cmos(0x0B);
        if !is_updating() && read_cmos(0x00) == seconds {
            break (seconds, minutes, hours, day, month, year, mode, AHEAD.load(Ordering::Relaxed));
        }
    };

    // Convert BCD to binary if needed
    if reg_b & 0x04 == 0 {
        seconds = bcd_to_binary(seconds);
        minutes = bcd_to_binary(minutes);
        hours = bcd_to_binary(hours & 0x7F) | (hours & 0x80);
        day = bcd_to_binary(day);
        month = bcd_to_binary(month);
        year = bcd_to_binary(year as u8) as u16;
    }

    // Convert 12-hour to 24-hour if needed
    if reg_b & 0x02 == 0 {
        hours = ((hours & 0x7F) % 12) + if hours & 0x80 != 0 { 12 } else { 0 };
    }

    // Assume 21st century
    year += 2000;

    let shown = RtcTime {
        seconds,
        minutes,
        hours,
        day,
        month,
        year,
    };
    (shown, ahead)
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
    if (read_shown().0.unix() - target).abs() > 1 {
        let (year, month, day, hour, minute, second) = civil::from_unix(target);
        set_shown(year, month, day, hour, minute, second, ahead);
    } else {
        let _guard = CMOS.lock();
        AHEAD.store(ahead, Ordering::Relaxed);
    }
    *RECENT.lock() = None;
}

/// The last sample and its age reference, for `recent_time`.
static RECENT: crate::sync::spinlock::Spinlock<Option<(u64, RtcTime)>> =
    crate::sync::spinlock::Spinlock::new(None);

/// A sample at most half a second old. Reading the clock takes about twenty
/// port accesses, and file systems need a time stamp for every new entry.
pub fn recent_time() -> RtcTime {
    let now = crate::arch::x86::pit::real_ms_since_boot();
    if let Some((then, time)) = *RECENT.lock() {
        if now.checked_sub(then).is_some_and(|age| age < 500) {
            return time;
        }
    }
    let time = read_time();
    *RECENT.lock() = Some((now, time));
    time
}

/// Read datetime as a tuple: (year, month, day, hour, minute, second)
pub fn read_datetime() -> (u16, u8, u8, u8, u8, u8) {
    let t = read_time();
    (t.year, t.month, t.day, t.hours, t.minutes, t.seconds)
}

/// Set what the hardware clock shows and how far that is ahead of UTC.
///
/// Disables RTC update cycle, writes all registers, re-enables updates.
fn set_shown(year: u16, month: u8, day: u8, hour: u8, min: u8, sec: u8, ahead: i32) {
    let _guard = CMOS.lock();
    AHEAD.store(ahead, Ordering::Relaxed);
    // Read register B to determine BCD vs binary mode.
    let reg_b = read_cmos(0x0B);
    let is_bcd = reg_b & 0x04 == 0;

    // Disable RTC updates (set bit 7 of register B).
    write_cmos(0x0B, reg_b | 0x80);

    // Year: RTC stores only 2-digit year (0-99), we assume 21st century.
    let year2 = (year % 100) as u8;

    let hour = if reg_b & 0x02 == 0 {
        let value = if hour % 12 == 0 { 12 } else { hour % 12 };
        let encoded = if is_bcd { binary_to_bcd(value) } else { value };
        encoded | if hour >= 12 { 0x80 } else { 0 }
    } else if is_bcd { binary_to_bcd(hour) } else { hour };
    if is_bcd {
        write_cmos(0x00, binary_to_bcd(sec));
        write_cmos(0x02, binary_to_bcd(min));
        write_cmos(0x04, hour);
        write_cmos(0x07, binary_to_bcd(day));
        write_cmos(0x08, binary_to_bcd(month));
        write_cmos(0x09, binary_to_bcd(year2));
    } else {
        write_cmos(0x00, sec);
        write_cmos(0x02, min);
        write_cmos(0x04, hour);
        write_cmos(0x07, day);
        write_cmos(0x08, month);
        write_cmos(0x09, year2);
    }

    // Re-enable RTC updates (clear bit 7 of register B).
    write_cmos(0x0B, reg_b & !0x80);
}

// ── CMOS NVRAM (registers 0x10–0x7F) ────────────────────────────────────────

/// NVRAM usable range: registers 0x10–0x7F (112 bytes).
/// Registers 0x00–0x0F are reserved for RTC time/alarm/status.
const NVRAM_START: u8 = 0x10;
const NVRAM_END: u8 = 0x7F;

/// Read a single byte from CMOS NVRAM.
/// `addr` is the CMOS register (0x10–0x7F). Returns 0 if out of range.
pub fn nvram_read(addr: u8) -> u8 {
    let _guard = CMOS.lock();
    if addr < NVRAM_START || addr > NVRAM_END {
        return 0;
    }
    read_cmos(addr)
}

/// Write a single byte to CMOS NVRAM.
/// `addr` is the CMOS register (0x10–0x7F). Ignored if out of range.
pub fn nvram_write(addr: u8, val: u8) {
    let _guard = CMOS.lock();
    if addr < NVRAM_START || addr > NVRAM_END {
        return;
    }
    write_cmos(addr, val);
}

/// Read a block of bytes from CMOS NVRAM starting at `start_addr`.
/// Returns the number of bytes read.
pub fn nvram_read_block(start_addr: u8, buf: &mut [u8]) -> usize {
    let _guard = CMOS.lock();
    let mut count = 0;
    let mut addr = start_addr;
    for byte in buf.iter_mut() {
        if addr < NVRAM_START || addr > NVRAM_END {
            break;
        }
        *byte = read_cmos(addr);
        addr = addr.wrapping_add(1);
        count += 1;
    }
    count
}

/// Write a block of bytes to CMOS NVRAM starting at `start_addr`.
/// Returns the number of bytes written.
pub fn nvram_write_block(start_addr: u8, data: &[u8]) -> usize {
    let _guard = CMOS.lock();
    let mut count = 0;
    let mut addr = start_addr;
    for &byte in data {
        if addr < NVRAM_START || addr > NVRAM_END {
            break;
        }
        write_cmos(addr, byte);
        addr = addr.wrapping_add(1);
        count += 1;
    }
    count
}

// ── Initialization ──────────────────────────────────────────────────────────

/// Initialize the RTC driver and log the current date/time.
pub fn init() {
    let time = read_time();
    crate::serial_verbose_println!(
        "[OK] RTC: {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        time.year,
        time.month,
        time.day,
        time.hours,
        time.minutes,
        time.seconds
    );
}
