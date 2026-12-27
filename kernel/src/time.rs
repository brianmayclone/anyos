//! Zentrale Kernel-Zeitquelle (Wall-Clock).
//!
//! Strategie (x86_64):
//! 1. Beim ersten Aufruf von `wall_clock_unix_secs()` wird einmalig die
//!    CMOS-RTC (MC146818) gelesen und als `BOOT_UNIX_SECS` gespeichert.
//!    Gleichzeitig wird der TSC-Stand in Nanosekunden gespeichert.
//! 2. Alle weiteren Aufrufe rechnen die vergangene Zeit seit dem RTC-Sample
//!    per `pit::elapsed_ns()` aus — ohne erneuten CMOS-Poll.
//!
//! Alle Subsysteme (Logging, …) sollen diese API nutzen statt eigene
//! RTC-Initialisierung zu duplizieren.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static BOOT_UNIX_SECS: AtomicU64 = AtomicU64::new(0);
static BOOT_OFFSET_NS: AtomicU64 = AtomicU64::new(0);
static INITIALISED: AtomicBool = AtomicBool::new(false);

/// Konvertiert (Jahr, Monat, Tag, Stunde, Minute, Sekunde) UTC in Unix-Sekunden.
#[cfg(target_arch = "x86_64")]
fn ymd_hms_to_unix(year: u16, month: u8, day: u8, hour: u8, min: u8, sec: u8) -> u64 {
    const CUMUL: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let year = if year < 1970 { 1970u32 } else { year as u32 };
    let month = month.clamp(1, 12) as u32;
    let day = day.clamp(1, 31) as u32;

    let mut days: u32 = 0;
    for y in 1970..year {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        days += if leap { 366 } else { 365 };
    }
    days += CUMUL[(month - 1) as usize];
    if month > 2 && ((year % 4 == 0 && year % 100 != 0) || year % 400 == 0) {
        days += 1;
    }
    days += day - 1;

    (days as u64) * 86_400
        + (hour.min(59) as u64) * 3600
        + (min.min(59) as u64) * 60
        + sec.min(59) as u64
}

/// The clock was set: keeps the UTC base in step. Times since boot do not move.
#[cfg(target_arch = "x86_64")]
pub fn clock_was_set(unix: u64) {
    let now = wall_clock_unix_secs();
    if now.abs_diff(unix) > 1 {
        let since = now.saturating_sub(BOOT_UNIX_SECS.load(Ordering::Relaxed));
        BOOT_UNIX_SECS.store(unix.saturating_sub(since), Ordering::Relaxed);
    }
}

/// Liefert die aktuelle Unix-Zeit in Sekunden (UTC).
///
/// Auf x86_64: einmaliger RTC-Read beim ersten Aufruf, danach PIT-relativ.
/// Auf ARM64: ebenso, mit der PL031 und dem Zähler des Prozessors.
pub fn wall_clock_unix_secs() -> u64 {
    wall_clock_unix_ms() / 1000
}

/// Convert a scheduler timestamp (milliseconds since boot) using the same
/// RTC epoch for every query, including repeated process-time requests.
#[cfg(target_arch = "x86_64")]
pub(crate) fn unix_ms_at_boot_ms(ms: u64) -> u64 {
    if !INITIALISED.load(Ordering::Acquire) {
        let _ = wall_clock_unix_ms();
    }
    let base = BOOT_UNIX_SECS.load(Ordering::Relaxed) * 1000;
    base.saturating_add(ms).saturating_sub(BOOT_OFFSET_NS.load(Ordering::Relaxed) / 1_000_000)
}

/// UTC in milliseconds, using the same RTC sample as wall_clock_unix_secs.
pub fn wall_clock_unix_ms() -> u64 {
    wall_clock_unix_ns() / 1_000_000
}

/// UTC in nanoseconds, on the same time base.
pub fn wall_clock_unix_ns() -> u64 {
    let now = crate::arch::hal::timer_elapsed_ns();
    if !INITIALISED.load(Ordering::Acquire) {
        let unix = hardware_clock();
        // Races sind harmlos: letzter Schreiber gewinnt, beide sehen die
        // gleiche RTC-Sekunde (±1).
        BOOT_UNIX_SECS.store(unix, Ordering::Relaxed);
        BOOT_OFFSET_NS.store(now, Ordering::Relaxed);
        INITIALISED.store(true, Ordering::Release);
        return unix * 1_000_000_000;
    }
    let base = BOOT_UNIX_SECS.load(Ordering::Relaxed);
    let off = BOOT_OFFSET_NS.load(Ordering::Relaxed);
    base * 1_000_000_000 + now.saturating_sub(off)
}

/// What the clock of the computer shows, in seconds since 1970.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn hardware_clock() -> u64 {
    let t = crate::drivers::rtc::read_time();
    ymd_hms_to_unix(t.year, t.month, t.day, t.hours, t.minutes, t.seconds)
}

#[cfg(target_arch = "aarch64")]
fn hardware_clock() -> u64 {
    crate::arch::arm64::clock::unix_secs()
}
