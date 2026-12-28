//! ARM Generic Timer driver.
//!
//! Uses the virtual counter (CNTVCT_EL0) and the virtual timer (CNTV_*) for
//! the time and the scheduling tick. The physical timer may belong to the
//! hypervisor: Windows gives a guest none, and using it is an undefined
//! instruction there. Started at EL2, processor_start.h sets the offset
//! between the two counters to zero.

use core::sync::atomic::{AtomicU32, Ordering};

/// Timer frequency in Hz (read from CNTFRQ_EL0 at init time).
static TIMER_FREQ: AtomicU32 = AtomicU32::new(0);

/// Tick counter incremented by each timer IRQ of the first processor.
static TICK_COUNT: AtomicU32 = AtomicU32::new(0);

/// Target timer frequency for scheduling ticks (Hz).
pub const TICK_HZ: u32 = 1000;

/// Initialize the generic timer.
///
/// Reads the counter frequency from CNTFRQ_EL0 and programs the timer
/// for periodic interrupts at TICK_HZ. Each processor calls this.
pub fn init() {
    let freq: u64;
    unsafe {
        core::arch::asm!("mrs {}, cntfrq_el0", out(reg) freq, options(nomem, nostack));
    }
    TIMER_FREQ.store(freq as u32, Ordering::Relaxed);

    // Programs read the virtual counter and its frequency themselves, the Go
    // runtime for example. EL0VCTEN alone: no timers, no physical counter.
    // It is the counter the kernel uses itself.
    // SAFETY: the register only controls what programs may use.
    unsafe { core::arch::asm!("msr cntkctl_el1, {}", "isb", in(reg) 1u64 << 1, options(nomem, nostack)) };

    // Program timer for first tick
    let tval = freq / TICK_HZ as u64;
    unsafe {
        // Set timer value (countdown)
        core::arch::asm!("msr cntv_tval_el0, {}", in(reg) tval, options(nostack));
        // Enable timer, unmask interrupt (ENABLE=1, IMASK=0)
        core::arch::asm!("msr cntv_ctl_el0, {}", in(reg) 1u64, options(nostack));
        core::arch::asm!("isb", options(nostack));
    }

    crate::serial_verbose_println!(
        "[OK] ARM Generic Timer: freq={}Hz, tick={}Hz",
        freq,
        TICK_HZ
    );
}

/// Timer IRQ handler: reprogram the timer of this processor. Only the first
/// processor counts the ticks.
pub fn irq_handler() {
    let freq = TIMER_FREQ.load(Ordering::Relaxed) as u64;
    let tval = freq / TICK_HZ as u64;
    unsafe {
        core::arch::asm!("msr cntv_tval_el0, {}", in(reg) tval, options(nostack));
    }

    if super::smp::current_cpu_id() != 0 {
        return;
    }
    let tick = TICK_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    crate::syscall::windows::shared_data::tick();
    crate::drivers::boot_console::tick_spinner();
    // Diagnostic: confirm timer ticks are firing
    if tick == 1 || tick == 10 || tick == 100 {
        crate::serial_verbose_println!("  [TIMER] tick={}", tick);
    }
}

/// Timer IRQ handler that also triggers a schedule tick.
pub fn irq_handler_with_schedule() {
    irq_handler();
    crate::task::scheduler::schedule_tick();
}

/// Get the current tick count.
#[inline]
pub fn get_ticks() -> u32 {
    TICK_COUNT.load(Ordering::Relaxed)
}

/// Read the raw counter value (CNTVCT_EL0).
#[inline]
pub fn read_counter() -> u64 {
    let cnt: u64;
    unsafe {
        core::arch::asm!("mrs {}, cntvct_el0", out(reg) cnt, options(nomem, nostack));
    }
    cnt
}

/// Time since the counter started, in units of which `per_second` make a second.
pub fn elapsed(per_second: u64) -> u64 {
    let (count, hz): (u64, u64);
    unsafe {
        // Without the barrier the counter may be read too early.
        core::arch::asm!(
            "isb",
            "mrs {}, cntvct_el0",
            "mrs {}, cntfrq_el0",
            out(reg) count, out(reg) hz, options(nostack),
        );
    }
    scale(count, hz, per_second)
}

/// `count` steps of a counter with `hz` in units of which `per_second` make a
/// second. Zero if the firmware did not set the frequency.
fn scale(count: u64, hz: u64, per_second: u64) -> u64 {
    if hz == 0 {
        return 0;
    }
    count / hz * per_second + ((count % hz) as u128 * per_second as u128 / hz as u128) as u64
}

/// Get the timer frequency in Hz.
#[inline]
pub fn frequency() -> u32 {
    TIMER_FREQ.load(Ordering::Relaxed)
}

/// Busy-wait for approximately `us` microseconds using the counter.
pub fn delay_us(us: u64) {
    let freq = TIMER_FREQ.load(Ordering::Relaxed) as u64;
    if freq == 0 {
        return;
    }
    let target = read_counter() + (freq * us / 1_000_000);
    while read_counter() < target {
        core::hint::spin_loop();
    }
}

/// Busy-wait for approximately `ms` milliseconds.
pub fn delay_ms(ms: u64) {
    delay_us(ms * 1000);
}
