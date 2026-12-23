//! 8254 Programmable Interval Timer (PIT) driver.
//!
//! Configures channel 0 in square-wave mode at [`TICK_HZ`] (1000 Hz).
//!
//! TSC calibration uses PIT **channel 2** with polled readback via port 0x61
//! (no IRQ dependency). This is critical because PIT IRQ 0 delivery through
//! the IOAPIC is unreliable in both BIOS mode (~7% drift) and UEFI/OVMF
//! (~90% tick loss), which would poison TSC and LAPIC timer calibration.

use crate::arch::x86::port::{inb, outb};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const PIT_CHANNEL0: u16 = 0x40;
const PIT_CMD: u16 = 0x43;
/// Base oscillator frequency of the 8254 PIT in Hz.
const PIT_FREQUENCY: u32 = 1193182;

/// Configured scheduler tick rate in Hz. All code that converts between
/// PIT ticks and wall-clock time must use this constant.
/// 1000 Hz = 1ms tick granularity (up from 100 Hz / 10ms).
pub const TICK_HZ: u32 = 1000;

/// PIT IRQ-based tick counter. Used during boot (before TSC calibration).
/// After calibration, `get_ticks()` uses TSC instead.
pub static TICK_COUNT: AtomicU32 = AtomicU32::new(0);

/// TSC frequency in Hz (0 = not yet calibrated).
static TSC_HZ: AtomicU64 = AtomicU64::new(0);
/// TSC value that corresponds to tick 0 (set during calibration so that
/// TSC-based ticks seamlessly continue from PIT-based TICK_COUNT).
static TSC_BOOT: AtomicU64 = AtomicU64::new(0);

/// Read the CPU's Time Stamp Counter.
#[inline(always)]
pub fn rdtsc() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        core::arch::asm!("rdtsc", out("eax") lo, out("edx") hi, options(nomem, nostack));
    }
    (hi as u64) << 32 | lo as u64
}

/// Program the PIT channel 0 to fire at [`TICK_HZ`] interrupts per second.
pub fn init() {
    let divisor = PIT_FREQUENCY / TICK_HZ;

    unsafe {
        // Channel 0, lobyte/hibyte, mode 3 (square wave), binary
        outb(PIT_CMD, 0x36);
        outb(PIT_CHANNEL0, (divisor & 0xFF) as u8);
        outb(PIT_CHANNEL0, ((divisor >> 8) & 0xFF) as u8);
    }
}

/// About 18 interrupts per second, the slowest it can do
pub(crate) fn slow() {
    unsafe {
        outb(PIT_CMD, 0x36);
        outb(PIT_CHANNEL0, 0);
        outb(PIT_CHANNEL0, 0);
    }
}

/// Calibrate TSC frequency.
///
/// Tries multiple methods in order of reliability:
/// 1. Hypervisor CPUID leaves (VirtualBox, KVM, Hyper-V expose TSC freq)
/// 2. PIT channel 2 polled readback (hardware, works on bare metal & QEMU)
///
/// The PIT method uses channel 2 in mode 0 (one-shot), gated via port 0x61.
/// The OUT2 pin (port 0x61 bit 5) goes high when the count reaches zero.
/// This is independent of IRQ delivery — works in both BIOS and UEFI mode.
///
/// Can be called early (before sti, before IOAPIC init).
pub fn calibrate_tsc() {
    // Method 1: Try hypervisor CPUID (reliable in VMs, avoids PIT emulation bugs)
    if let Some(hv_tsc_hz) = crate::arch::x86::cpuid::hypervisor_tsc_hz() {
        if hv_tsc_hz >= 100_000_000 {
            // Plausible (≥100 MHz). Use it.
            let tsc_now = rdtsc();
            let current_ticks = TICK_COUNT.load(Ordering::Relaxed);
            let tsc_boot_value = tsc_now - (current_ticks as u64 * hv_tsc_hz / TICK_HZ as u64);

            TSC_BOOT.store(tsc_boot_value, Ordering::Relaxed);
            TSC_HZ.store(hv_tsc_hz, Ordering::Release);

            crate::serial_verbose_println!(
                "TSC calibrated: {} MHz (hypervisor CPUID)",
                hv_tsc_hz / 1_000_000,
            );
            return;
        }
    }

    // Method 2: PIT channel 2 polled readback (hardware calibration)
    let tsc_hz_value = unsafe { calibrate_tsc_pit() };

    // Sanity check: a real x86 CPU runs at ≥100 MHz.
    // If the result is below that, PIT emulation is likely broken.
    if tsc_hz_value < 100_000_000 {
        crate::serial_verbose_println!(
            "[WARN] TSC calibration returned {} MHz — suspiciously low! Falling back to PIT IRQ ticks.",
            tsc_hz_value / 1_000_000,
        );
        // Don't set TSC_HZ — get_ticks() will use PIT IRQ counter instead.
        return;
    }

    let tsc_now = rdtsc();
    let current_ticks = TICK_COUNT.load(Ordering::Relaxed);
    let tsc_boot_value = tsc_now - (current_ticks as u64 * tsc_hz_value / TICK_HZ as u64);

    TSC_BOOT.store(tsc_boot_value, Ordering::Relaxed);
    // Release store: all prior writes (TSC_BOOT) must be visible before
    // other CPUs read TSC_HZ != 0 and use TSC-based get_ticks().
    TSC_HZ.store(tsc_hz_value, Ordering::Release);

    crate::serial_verbose_println!(
        "TSC calibrated: {} MHz (PIT ch2 polled)",
        tsc_hz_value / 1_000_000,
    );
}

/// PIT channel 2 polled calibration. Returns TSC frequency in Hz.
///
/// # Safety
/// Accesses I/O ports 0x42, 0x43, 0x61 directly.
unsafe fn calibrate_tsc_pit() -> u64 {
    let port61_saved = inb(0x61);

    // Gate OFF (bit 0 = 0) to stop channel 2, speaker OFF (bit 1 = 0)
    outb(0x61, port61_saved & 0xFC);

    // Program channel 2: mode 0 (interrupt on terminal count),
    // access lobyte/hibyte, binary counting
    outb(PIT_CMD, 0xB0);

    // Write max count: 65535 ticks ≈ 54.9ms at 1.193182 MHz
    // Longer window = better precision
    outb(0x42, 0xFF); // low byte
    outb(0x42, 0xFF); // high byte

    // Gate ON (rising edge loads count and starts counting)
    // Keep speaker off (bit 1 = 0)
    outb(0x61, (inb(0x61) | 0x01) & !0x02);

    let tsc_start = rdtsc();

    // Wait for OUT2 to go high (bit 5 of port 0x61).
    // In mode 0: OUT starts LOW, goes HIGH when count reaches 0.
    // Safety: timeout after ~500ms of TSC cycles to avoid infinite loop
    // if the hypervisor doesn't emulate OUT2 correctly.
    let timeout_cycles = 5_000_000_000u64; // ~1-2 seconds at any reasonable clock
    loop {
        if inb(0x61) & 0x20 != 0 {
            break;
        }
        if rdtsc() - tsc_start > timeout_cycles {
            crate::serial_verbose_println!(
                "[WARN] PIT ch2 OUT2 poll timed out — emulation broken?"
            );
            outb(0x61, port61_saved);
            return 0; // Signal failure
        }
        core::hint::spin_loop();
    }

    let tsc_end = rdtsc();

    // Restore port 0x61
    outb(0x61, port61_saved);

    let tsc_delta = tsc_end - tsc_start;
    // PIT ran exactly 65535 cycles at 1,193,182 Hz.
    // TSC_HZ = tsc_delta * PIT_FREQUENCY / 65535
    let tsc_hz_value = tsc_delta * PIT_FREQUENCY as u64 / 0xFFFF;

    let cal_ms = 0xFFFFu64 * 1000 / PIT_FREQUENCY as u64;
    crate::serial_verbose_println!(
        "  PIT ch2: {} TSC cycles in ~{}ms → {} MHz",
        tsc_delta,
        cal_ms,
        tsc_hz_value / 1_000_000,
    );

    tsc_hz_value
}

/// Update the PIT IRQ tick counter. Called from the PIT IRQ handler.
pub fn tick() {
    TICK_COUNT.fetch_add(1, Ordering::Relaxed);
    #[cfg(not(test))]
    crate::drivers::nt::tick();
}

/// Called by the local timer of the first processor. Notebooks can switch the
/// old timer off or lose its interrupt. Its periodic work then runs here.
pub fn backup() {
    // Written by the first processor only
    static SEEN: AtomicU32 = AtomicU32::new(0);
    static SINCE: AtomicU32 = AtomicU32::new(0);
    let (count, now) = (TICK_COUNT.load(Ordering::Relaxed), get_ticks());
    if SEEN.swap(count, Ordering::Relaxed) != count {
        SINCE.store(now, Ordering::Relaxed);
    } else if now.wrapping_sub(SINCE.load(Ordering::Relaxed)) > 100 {
        #[cfg(not(test))]
        crate::drivers::nt::tick();
        crate::drivers::input::keyboard::tick();
    }
}

/// Return the current tick count since boot.
///
/// Before TSC calibration: returns PIT IRQ counter (may drift ~2.7%).
/// After TSC calibration: computes from TSC (drift-free, no IRQ dependency).
#[inline]
pub fn get_ticks() -> u32 {
    get_ticks64() as u32
}

/// Native monotonic ticks without the scheduler deadline's u32 wrap.
#[inline]
pub fn get_ticks64() -> u64 {
    let tsc_hz = TSC_HZ.load(Ordering::Acquire);
    if tsc_hz > 0 {
        let boot = TSC_BOOT.load(Ordering::Relaxed);
        let now = rdtsc();
        let delta = now.wrapping_sub(boot);
        delta / (tsc_hz / TICK_HZ as u64)
    } else {
        TICK_COUNT.load(Ordering::Relaxed) as u64
    }
}

/// Monotonic time in 100 ns units, independent of the timer interrupt.
/// Scale the remainder separately so the multiplication cannot wrap after
/// a short uptime. Clamp small cross-CPU TSC offsets during migration.
pub fn elapsed_100ns() -> u64 {
    const HZ: u64 = 10_000_000;
    static LAST: AtomicU64 = AtomicU64::new(0);
    let hz = TSC_HZ.load(Ordering::Acquire);
    let ticks = if hz == 0 {
        get_ticks64() * (HZ / TICK_HZ as u64)
    } else {
        let delta = rdtsc().saturating_sub(TSC_BOOT.load(Ordering::Relaxed));
        (delta / hz) * HZ + (delta % hz) * HZ / hz
    };
    LAST.fetch_max(ticks, Ordering::Relaxed).max(ticks)
}

/// Nanoseconds since boot, on the same time base as `get_ticks64`.
pub fn elapsed_ns() -> u64 {
    const HZ: u64 = 1_000_000_000;
    static LAST: AtomicU64 = AtomicU64::new(0);
    let hz = TSC_HZ.load(Ordering::Acquire);
    if hz == 0 {
        return get_ticks64() * (HZ / TICK_HZ as u64);
    }
    let delta = rdtsc().saturating_sub(TSC_BOOT.load(Ordering::Relaxed));
    let ns = delta / hz * HZ + ((delta % hz) as u128 * HZ as u128 / hz as u128) as u64;
    LAST.fetch_max(ns, Ordering::Relaxed).max(ns)
}

/// The first tick that begins `ns` from now or later. Counting whole ticks
/// from the current one would end up to a tick too early.
pub fn tick_after_ns(ns: u64) -> u64 {
    let hz = TSC_HZ.load(Ordering::Acquire);
    if hz == 0 {
        return get_ticks64() + ns.div_ceil(1_000_000_000 / TICK_HZ as u64) + 1;
    }
    let delta = rdtsc().saturating_sub(TSC_BOOT.load(Ordering::Relaxed)) as u128;
    let wait = (ns as u128 * hz as u128).div_ceil(1_000_000_000);
    (delta + wait).div_ceil((hz / TICK_HZ as u64) as u128) as u64
}

/// Return the calibrated TSC frequency in Hz. Used by debug output
/// to compute real elapsed time from TSC deltas.
#[inline]
pub fn tsc_hz() -> u64 {
    TSC_HZ.load(Ordering::Relaxed)
}

/// Busy-wait for the specified number of milliseconds.
/// Uses tick-based polling so the CPU stays responsive to NMIs.
pub fn delay_ms(ms: u32) {
    let ticks = (ms * TICK_HZ) / 1000;
    let ticks = if ticks == 0 { 1 } else { ticks };
    let start = get_ticks();
    while get_ticks().wrapping_sub(start) < ticks {
        core::hint::spin_loop();
    }
}

/// PIT IRQ 0 handler (APIC mode): timekeeping + boot spinner animation.
/// Does NOT call the scheduler — LAPIC timer handles scheduling separately.
pub fn irq_handler(_irq: u8) {
    tick();
    crate::drivers::boot_console::tick_spinner_irq();
    crate::drivers::input::keyboard::tick();
    crate::drivers::textcon::tick_blink();
}

/// PIT IRQ 0 handler (legacy PIC mode): timekeeping, spinner, AND scheduling.
/// In legacy PIC mode, the PIT is the only periodic interrupt source.
pub fn irq_handler_with_schedule(_irq: u8) {
    tick();
    crate::drivers::boot_console::tick_spinner_irq();
    crate::drivers::input::keyboard::tick();
    crate::drivers::textcon::tick_blink();
    crate::task::scheduler::schedule_tick();
}

/// Milliseconds since boot. Comes from the TSC, so it goes on when the old
/// timer stops, and never runs backwards between processors.
#[inline]
pub fn real_ms_since_boot() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let hz = TSC_HZ.load(Ordering::Acquire);
    if hz == 0 {
        return TICK_COUNT.load(Ordering::Relaxed) as u64;
    }
    let delta = rdtsc().wrapping_sub(TSC_BOOT.load(Ordering::Relaxed));
    let ms = delta / hz * 1000 + delta % hz * 1000 / hz;
    let last = LAST.load(Ordering::Relaxed);
    if ms <= last { last } else { LAST.fetch_max(ms, Ordering::Relaxed).max(ms) }
}
