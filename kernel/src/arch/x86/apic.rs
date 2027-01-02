/// Local APIC driver — per-CPU interrupt controller.
///
/// Each CPU has its own Local APIC mapped at the same physical address
/// (default 0xFEE00000). The LAPIC handles:
/// - Local timer interrupts (replaces PIT for preemptive scheduling)
/// - Inter-Processor Interrupts (IPI) for SMP coordination
/// - EOI (End of Interrupt) signaling
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// LAPIC register offsets
const LAPIC_ID: u32 = 0x020;
const LAPIC_VERSION: u32 = 0x030;
const LAPIC_TPR: u32 = 0x080; // Task Priority Register
const LAPIC_EOI: u32 = 0x0B0; // End of Interrupt
const LAPIC_SVR: u32 = 0x0F0; // Spurious Interrupt Vector Register
const LAPIC_ICR_LOW: u32 = 0x300; // Interrupt Command Register (low)
const LAPIC_ICR_HIGH: u32 = 0x310; // Interrupt Command Register (high)
const LAPIC_TIMER: u32 = 0x320; // LVT Timer Register
const LAPIC_LINT0: u32 = 0x350; // LVT LINT0
const LAPIC_LINT1: u32 = 0x360; // LVT LINT1
const LAPIC_TIMER_INIT: u32 = 0x380; // Timer Initial Count
const LAPIC_TIMER_CURRENT: u32 = 0x390; // Timer Current Count
const LAPIC_TIMER_DIV: u32 = 0x3E0; // Timer Divide Configuration

// SVR flags
const SVR_ENABLE: u32 = 1 << 8;

// Timer modes
const TIMER_PERIODIC: u32 = 1 << 17;
const TIMER_DEADLINE: u32 = 2 << 17;
const TIMER_MASKED: u32 = 1 << 16;

// ICR delivery modes
const ICR_INIT: u32 = 5 << 8;
const ICR_STARTUP: u32 = 6 << 8;
const ICR_LEVEL: u32 = 1 << 14;
const ICR_ASSERT: u32 = 1 << 15;
const ICR_DEASSERT: u32 = 0;

/// Interrupt vector for the LAPIC periodic timer (INT 48).
pub const VECTOR_TIMER: u8 = 48;
/// Interrupt vector for spurious interrupts (INT 255).
pub const VECTOR_SPURIOUS: u8 = 255;
/// IPI vector used to halt a remote processor (INT 53 = IRQ 21).
pub const VECTOR_IPI_HALT: u8 = 53;
/// IPI vector used for TLB shootdown across cores (INT 52 = IRQ 20).
pub const VECTOR_IPI_TLB: u8 = 52;
/// IPI vector used to request an immediate reschedule on a remote core (INT 54 = IRQ 22).
pub const VECTOR_IPI_RESCHED: u8 = 54;

/// Virtual address where LAPIC MMIO is mapped
const LAPIC_VIRT_BASE: u64 = 0xFFFF_FFFF_D010_0000;

static LAPIC_PHYS: AtomicU32 = AtomicU32::new(0);
static LAPIC_INITIALIZED: AtomicBool = AtomicBool::new(false);

/// The registers are MSRs instead of memory. Set once by the BSP and read by
/// the entry paths in assembly.
#[no_mangle]
static X2APIC_ACTIVE: AtomicBool = AtomicBool::new(false);

#[inline(always)]
fn x2apic() -> bool {
    X2APIC_ACTIVE.load(Ordering::Relaxed)
}

/// Firmware of recent computers can hand over in x2APIC mode. Go back to
/// registers in memory where the processor permits it: that leads through the
/// disabled state. Some lock the mode, and all processors then stay in it.
/// In a virtual machine every access to the registers in memory can lead to
/// the host, about four for one interrupt to another processor. There, the
/// kernel chooses the mode itself: it needs a single access.
/// Each processor calls this before its first access.
pub(super) fn select_mode() {
    use super::cpuid::cpuid;
    use super::virt::{rdmsr, wrmsr};
    const ENABLED: u64 = 1 << 11;
    const EXTENDED: u64 = 1 << 10;
    if cpuid(1, 0).2 & 1 << 21 == 0 {
        return;
    }
    unsafe {
        let base = rdmsr(APIC_BASE);
        if x2apic() {
            enter_x2apic(base | ENABLED | EXTENDED);
            return;
        }
        let virtual_machine = cpuid(1, 0).2 & 1 << 31 != 0;
        // Interrupts from devices carry eight bits of the destination.
        if virtual_machine && cpuid(1, 0).1 >> 24 < 255 && !has_large_ids() {
            enter_x2apic(base | ENABLED | EXTENDED);
            X2APIC_ACTIVE.store(true, Ordering::SeqCst);
            return;
        }
        if base & EXTENDED == 0 {
            return;
        }
        let capabilities = cpuid(0, 0).0 >= 7 && cpuid(7, 0).3 & 1 << 29 != 0;
        let lockable = capabilities && rdmsr(0x10A) & 1 << 21 != 0;
        if lockable && rdmsr(0xBD) & 1 != 0 {
            // Interrupts from devices carry eight bits of the destination.
            if rdmsr(0x802) >= 255 {
                panic!("The boot processor has an APIC ID above 254, which needs interrupt remapping.");
            }
            X2APIC_ACTIVE.store(true, Ordering::SeqCst);
            return;
        }
        wrmsr(APIC_BASE, base & !(ENABLED | EXTENDED));
        wrmsr(APIC_BASE, base & !EXTENDED | ENABLED);
    }
    LEFT_X2APIC.store(true, Ordering::Relaxed);
}
static LEFT_X2APIC: AtomicBool = AtomicBool::new(false);

/// Whether this processor has an ID that does not fit into eight bits.
fn has_large_ids() -> bool {
    use super::cpuid::cpuid;
    cpuid(0, 0).0 >= 0xB && cpuid(0xB, 0).1 != 0 && cpuid(0xB, 0).3 >= 255
}

/// The way into x2APIC mode leads through the enabled xAPIC mode.
unsafe fn enter_x2apic(base: u64) {
    use super::virt::{rdmsr, wrmsr};
    const EXTENDED: u64 = 1 << 10;
    if rdmsr(APIC_BASE) & EXTENDED == 0 {
        wrmsr(APIC_BASE, base & !EXTENDED);
    }
    wrmsr(APIC_BASE, base);
}

/// Map and initialize the BSP's Local APIC.
pub fn init_bsp(lapic_phys: u32) {
    LAPIC_PHYS.store(lapic_phys, Ordering::SeqCst);
    select_mode();

    // Map LAPIC MMIO page (4K is sufficient, LAPIC register space is 1 page)
    use crate::memory::address::{PhysAddr, VirtAddr};
    use crate::memory::virtual_mem;

    virtual_mem::map_page(
        VirtAddr::new(LAPIC_VIRT_BASE),
        PhysAddr::new(lapic_phys as u64),
        0x03, // PAGE_PRESENT | PAGE_WRITABLE
    );

    // Set up the LAPIC
    unsafe {
        // Enable LAPIC via SVR — set spurious vector and enable bit
        let svr = read(LAPIC_SVR);
        write(LAPIC_SVR, svr | SVR_ENABLE | VECTOR_SPURIOUS as u32);

        // Set Task Priority to 0 (accept all interrupts)
        write(LAPIC_TPR, 0);

        // Disable LVT LINT0/LINT1 (we'll use IOAPIC for external interrupts)
        write(LAPIC_LINT0, TIMER_MASKED);
        write(LAPIC_LINT1, TIMER_MASKED);

        // Disable timer initially
        write(LAPIC_TIMER, TIMER_MASKED);
    }

    let id = lapic_id();
    let version = unsafe { read(LAPIC_VERSION) } & 0xFF;
    if LEFT_X2APIC.load(Ordering::Relaxed) {
        crate::serial_println!("  LAPIC: left the x2APIC mode of the firmware");
    } else if x2apic() {
        crate::serial_println!("  LAPIC: using x2APIC mode");
    }
    crate::serial_verbose_println!(
        "  LAPIC: BSP id={} version={:#x} at virt {:#010x}",
        id,
        version,
        LAPIC_VIRT_BASE
    );

    LAPIC_INITIALIZED.store(true, Ordering::SeqCst);
}

/// Initialize the LAPIC on an Application Processor.
pub fn init_ap() {
    unsafe {
        // Enable LAPIC
        let svr = read(LAPIC_SVR);
        write(LAPIC_SVR, svr | SVR_ENABLE | VECTOR_SPURIOUS as u32);

        // Accept all interrupts
        write(LAPIC_TPR, 0);

        // Disable LINTs
        write(LAPIC_LINT0, TIMER_MASKED);
        write(LAPIC_LINT1, TIMER_MASKED);

        // Start LAPIC timer using calibrated count from BSP
        let count = timer_initial_count();
        if count > 0 {
            super::local_timer::start(1);
            crate::serial_verbose_println!(
                "  LAPIC: AP id={} timer started (count={})",
                lapic_id(),
                count
            );
        } else {
            write(LAPIC_TIMER, TIMER_MASKED);
            crate::serial_verbose_println!(
                "  LAPIC: AP id={} timer masked (BSP not yet calibrated)",
                lapic_id()
            );
        }
    }

    let id = lapic_id();
    crate::serial_verbose_println!("  LAPIC: AP id={} initialized", id);
}

/// Calibrate and start the LAPIC timer for periodic scheduling.
///
/// Uses the TSC (already calibrated via PIT channel 2) to measure the
/// LAPIC timer decrement rate over a 10ms window. This avoids depending
/// on PIT IRQ delivery which is unreliable in UEFI/APIC mode.
pub fn calibrate_timer(target_hz: u32) {
    let tsc_hz = crate::arch::x86::pit::tsc_hz();
    if tsc_hz == 0 {
        crate::serial_verbose_println!("  LAPIC timer: WARNING - TSC not calibrated, skipping");
        return;
    }

    unsafe {
        // Set timer divider to 16
        write(LAPIC_TIMER_DIV, 0x03); // divide by 16

        // A host can take the processor away at any moment. What counts is the time that
        // really passed, and both ends of it have to be known well.
        let rdtsc = crate::arch::x86::pit::rdtsc;
        let wait_cycles = tsc_hz / 100; // 10ms = 1/100 second
        let mut elapsed = 0;
        for _ in 0..8 {
            // Set initial count to max, masked one-shot mode
            let before = rdtsc();
            write(LAPIC_TIMER_INIT, 0xFFFFFFFF);
            write(LAPIC_TIMER, TIMER_MASKED | VECTOR_TIMER as u32);
            let start = rdtsc();
            while rdtsc().wrapping_sub(start) < wait_cycles {
                core::hint::spin_loop();
            }
            let end = rdtsc();
            let count = 0xFFFFFFFF - read(LAPIC_TIMER_CURRENT);
            let after = rdtsc();
            // LAPIC ticks in 10ms
            elapsed = (u64::from(count) * wait_cycles / end.wrapping_sub(start)) as u32;
            if start.wrapping_sub(before) + after.wrapping_sub(end) < wait_cycles / 100 {
                break;
            }
        }

        // Stop timer
        write(LAPIC_TIMER, TIMER_MASKED);

        // Calculate initial count for desired frequency
        // elapsed ticks in 10ms → ticks_per_second = elapsed * 100
        let ticks_per_second = elapsed as u64 * 100;
        let initial_count = (ticks_per_second / target_hz as u64) as u32;

        crate::serial_verbose_println!(
            "  LAPIC timer: {} ticks/10ms, initial_count={} for {}Hz",
            elapsed,
            initial_count,
            target_hz
        );

        // Store calibrated value for APs
        TIMER_INITIAL_COUNT.store(initial_count, Ordering::SeqCst);

        super::local_timer::choose();
        super::local_timer::start(1);
    }
}

static TIMER_INITIAL_COUNT: AtomicU32 = AtomicU32::new(0);

fn timer_initial_count() -> u32 {
    TIMER_INITIAL_COUNT.load(Ordering::SeqCst)
}

unsafe fn start_timer_with_count(initial_count: u32) {
    // Divider = 16
    write(LAPIC_TIMER_DIV, 0x03);
    // Periodic mode, vector = VECTOR_TIMER
    write(LAPIC_TIMER, TIMER_PERIODIC | VECTOR_TIMER as u32);
    // Set initial count (starts counting)
    write(LAPIC_TIMER_INIT, initial_count);
}

/// The timer runs out once and is set again for every interrupt.
pub(super) fn single_timer(deadline: bool) {
    unsafe {
        write(LAPIC_TIMER_DIV, 0x03);
        write(LAPIC_TIMER, if deadline { TIMER_DEADLINE } else { 0 } | VECTOR_TIMER as u32);
        // The mode must have arrived before the deadline is written.
        core::arch::asm!("mfence", options(nostack, preserves_flags));
    }
}

/// Interrupt after `left` of the time stamp counts that make up `tick`.
pub(super) fn count_down(left: u64, tick: u64) {
    let per_tick = u64::from(timer_initial_count());
    let count = (left as u128 * per_tick as u128).div_ceil(tick.max(1) as u128) as u64;
    // At least about 2 us, so that an early end does not repeat without pause.
    let count = count.clamp((per_tick / 500).max(1), u64::from(u32::MAX));
    unsafe { write(LAPIC_TIMER_INIT, count as u32) };
}

/// Scheduling interrupts of this CPU: every n-th tick
pub(super) fn start_repeating(every: u32) {
    let count = timer_initial_count();
    if count == 0 {
        return;
    }
    unsafe {
        start_timer_with_count(count.saturating_mul(every));
    }
}

/// Get this CPU's LAPIC ID.
pub fn lapic_id() -> u8 {
    // The whole register holds the ID in x2APIC mode. Processors above 254
    // are never started.
    let id = unsafe { read(LAPIC_ID) };
    if x2apic() { id as u8 } else { (id >> 24) as u8 }
}

/// Send End of Interrupt (EOI) to the Local APIC.
pub fn eoi() {
    if LAPIC_INITIALIZED.load(Ordering::Relaxed) {
        unsafe {
            write(LAPIC_EOI, 0);
        }
    }
}

/// ICR_HIGH and ICR_LOW are a single command. A timer or wakeup IRQ
/// issuing its own IPI in the middle must not replace the destination.
fn send_command(target_apic_id: u8, command: u32) {
    if x2apic() {
        unsafe {
            // This write does not wait for earlier stores, but the target
            // must see what it is called for.
            core::arch::asm!("mfence", "lfence", options(nostack, preserves_flags));
            super::virt::wrmsr(msr(LAPIC_ICR_LOW), u64::from(target_apic_id) << 32 | u64::from(command));
        }
        return;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    unsafe {
        wait_icr_idle();
        write(LAPIC_ICR_HIGH, (target_apic_id as u32) << 24);
        write(LAPIC_ICR_LOW, command);
        wait_icr_idle();
    }
    crate::arch::hal::restore_interrupt_state(saved);
}

/// Send an INIT IPI to a target processor.
pub fn send_init(target_apic_id: u8) {
    send_command(target_apic_id, ICR_INIT | ICR_LEVEL | ICR_ASSERT);
    if !x2apic() {
        send_command(target_apic_id, ICR_INIT | ICR_LEVEL | ICR_DEASSERT);
    }
}

/// Send a STARTUP IPI to the trampoline at physical address vector_page << 12.
pub fn send_sipi(target_apic_id: u8, vector_page: u8) {
    send_command(target_apic_id, ICR_STARTUP | vector_page as u32);
}

/// Send a fixed-delivery IPI to a physical xAPIC destination.
pub fn send_ipi(target_apic_id: u8, vector: u8) {
    send_command(target_apic_id, vector as u32);
}

unsafe fn wait_icr_idle() {
    // Bit 12 of ICR_LOW is delivery status (0 = idle)
    for _ in 0..10000 {
        if read(LAPIC_ICR_LOW) & (1 << 12) == 0 {
            return;
        }
        core::hint::spin_loop();
    }
}

/// Registers across a loss of power: priority, destinations, spurious
/// vector, local vectors, divider and count of the timer
const KEPT: [u32; 11] = [
    0x080, 0x0D0, 0x0E0, 0x0F0, 0x330, 0x340, LAPIC_LINT0, LAPIC_LINT1, 0x370,
    LAPIC_TIMER_DIV, LAPIC_TIMER,
];
const APIC_BASE: u32 = 0x1B;
#[derive(Clone, Copy)]
pub(super) struct Saved {
    base: u64,
    kept: [u32; KEPT.len()],
    count: u32,
}
impl Saved {
    pub(super) const EMPTY: Self = Self { base: 0, kept: [0; KEPT.len()], count: 0 };
}
pub(super) fn save() -> Saved {
    unsafe {
        Saved {
            base: super::virt::rdmsr(APIC_BASE),
            kept: KEPT.map(|r| if exists(r) { read(r) } else { 0 }),
            count: read(LAPIC_TIMER_INIT),
        }
    }
}
pub(super) fn restore(saved: &Saved) {
    unsafe {
        if x2apic() {
            enter_x2apic(saved.base);
        } else {
            super::virt::wrmsr(APIC_BASE, saved.base);
        }
        for (r, v) in KEPT.iter().zip(saved.kept) {
            if exists(*r) {
                write(*r, v);
            }
        }
        write(LAPIC_TIMER_INIT, saved.count);
    }
    super::local_timer::resume();
}

/// The logical destination cannot be set in x2APIC mode.
fn exists(reg: u32) -> bool {
    !(x2apic() && matches!(reg, 0x0D0 | 0x0E0))
}

const fn msr(reg: u32) -> u32 {
    0x800 + (reg >> 4)
}

/// Read a LAPIC register.
#[inline(always)]
unsafe fn read(reg: u32) -> u32 {
    if x2apic() {
        return super::virt::rdmsr(msr(reg)) as u32;
    }
    let addr = LAPIC_VIRT_BASE + reg as u64;
    core::ptr::read_volatile(addr as *const u32)
}

/// Write a LAPIC register.
#[inline(always)]
unsafe fn write(reg: u32, value: u32) {
    if x2apic() {
        super::virt::wrmsr(msr(reg), u64::from(value));
        return;
    }
    let addr = LAPIC_VIRT_BASE + reg as u64;
    core::ptr::write_volatile(addr as *mut u32, value);
}

/// Check if LAPIC is initialized.
pub fn is_initialized() -> bool {
    LAPIC_INITIALIZED.load(Ordering::Relaxed)
}

/// LAPIC timer IRQ handler (IRQ 16): scheduling and BSP input recovery.
pub fn timer_irq_handler(_irq: u8) {
    if super::smp::is_bsp() {
        crate::drivers::input::legacy::watchdog();
        super::pit::backup();
        crate::task::scheduler::desktop_watch::tick();
        crate::drivers::serial::tick();
    }
    super::power::quiet::tick();
    super::stolen::tick();
    crate::syscall::windows::processor::refresh_shared_data();
    crate::task::scheduler::schedule_tick();
}
