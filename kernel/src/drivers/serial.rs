//! Serial port driver for debug output.
//!
//! On x86_64: COM1 (0x3F8) at 115200 baud 8N1, with async TX via IRQ 4.
//! On AArch64: PL011 UART (0x09000000) via MMIO.
//!
//! Both share a 32 KiB kernel log ring buffer and SMP-safe output locking.

#[cfg(target_arch = "x86_64")]
use crate::arch::x86::port::{inb, outb};
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

/// COM1 I/O base port address (x86 only).
#[cfg(target_arch = "x86_64")]
const COM1: u16 = 0x3F8;

/// Zero-sized type implementing `fmt::Write` for serial output.
struct SerialPort;

static SERIAL_INITIALIZED: AtomicBool = AtomicBool::new(false);

/// When false (default), only kernel core messages (`serial_println!`) are emitted.
/// When true, verbose driver/subsystem messages (`serial_verbose_println!`) are also shown.
static SERIAL_VERBOSE: AtomicBool = AtomicBool::new(false);

/// Enable or disable verbose serial output (driver/subsystem messages).
pub fn set_verbose(enabled: bool) {
    SERIAL_VERBOSE.store(enabled, Ordering::Relaxed);
}

/// Check if verbose serial output is enabled.
#[inline]
pub fn is_verbose() -> bool {
    SERIAL_VERBOSE.load(Ordering::Relaxed)
}
/// When true, `write_byte` uses the async TX buffer + IRQ 4 path (x86 only).
#[cfg(target_arch = "x86_64")]
static ASYNC_TX: AtomicBool = AtomicBool::new(false);

// ── SMP output lock (ensures entire messages are atomic) ────────────────

/// Protects serial output so entire formatted messages from one CPU
/// are not interleaved with output from another CPU.
static OUTPUT_LOCK: AtomicBool = AtomicBool::new(false);
/// CPU that currently holds the output lock (0xFF = nobody).
static OUTPUT_LOCK_CPU: AtomicU8 = AtomicU8::new(0xFF);
/// When true, we're in a panic/fatal exception — skip lock contention,
/// other CPUs should already be halted.
static PANIC_MODE: AtomicBool = AtomicBool::new(false);

/// Acquire the serial output lock (IRQ-safe, reentrant per-CPU).
///
/// Returns `(saved_flags, was_reentrant)`. The caller MUST pass this to
/// [`output_lock_release`] when the message is complete.
///
/// Reentrancy: if the same CPU already holds the lock (e.g. an exception
/// fired inside `serial_println!`), the lock is NOT re-acquired — the
/// exception's output may corrupt the in-progress message, but this is
/// preferable to deadlocking and losing crash diagnostics entirely.
pub fn output_lock_acquire() -> (u64, bool) {
    let flags = crate::arch::hal::save_and_disable_interrupts();

    // Check panic mode BEFORE calling cpu_id(), because that reads
    // LAPIC MMIO which may not be mapped in the current CR3 during a crash.
    if PANIC_MODE.load(Ordering::Relaxed) {
        // Panic mode: force-take (other CPUs should be halted)
        OUTPUT_LOCK.store(true, Ordering::Relaxed);
        OUTPUT_LOCK_CPU.store(0, Ordering::Relaxed);
        return (flags, false);
    }

    let cpu = crate::arch::hal::cpu_id() as u8;

    // Reentrant: same CPU already holds the lock (exception during serial output)
    if OUTPUT_LOCK.load(Ordering::Relaxed) && OUTPUT_LOCK_CPU.load(Ordering::Relaxed) == cpu {
        return (flags, true);
    }

    // Let competing CPUs help the consumer before taking the producer lock.
    // A burst of /dev/console writes can otherwise fill the ring faster
    // than a descheduled UART consumer gets another timeslice. Allow room
    // for several concurrent 256-byte producers and a formatted message.
    #[cfg(target_arch = "x86_64")]
    if ASYNC_TX.load(Ordering::Acquire) {
        for _ in 0..256 {
            let used = TX_HEAD.load(Ordering::Acquire)
                .wrapping_sub(TX_TAIL.load(Ordering::Acquire)) & (TX_BUF_SIZE - 1);
            if used < TX_BUF_SIZE / 2 {
                break;
            }
            try_drain(256);
            for _ in 0..64 {
                core::hint::spin_loop();
            }
        }
    }

    let mut spin_count: u32 = 0;
    while OUTPUT_LOCK.load(Ordering::Relaxed)
        || OUTPUT_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
    {
        core::hint::spin_loop();
        spin_count += 1;
        if spin_count == 10_000_000 {
            // Probable deadlock — print via direct UART (bypasses this lock)
            emergency_message(|| unsafe {
                let msg = b"\r\n!!! SER_LOCK TIMEOUT cpu=";
                for &c in msg {
                    uart_direct_write_byte(c);
                }
                uart_direct_write_byte(b'0' + cpu);
                let msg2 = b" owner=";
                for &c in msg2 {
                    uart_direct_write_byte(c);
                }
                let owner = OUTPUT_LOCK_CPU.load(Ordering::Relaxed);
                if owner == 0xFF {
                    let m = b"NONE";
                    for &c in m {
                        uart_direct_write_byte(c);
                    }
                } else {
                    uart_direct_write_byte(b'0' + owner);
                }
                uart_direct_write_byte(b'\r');
                uart_direct_write_byte(b'\n');
            });
        }
    }
    OUTPUT_LOCK_CPU.store(cpu, Ordering::Relaxed);
    (flags, false)
}

/// Release the serial output lock and restore interrupt state.
pub fn output_lock_release(saved: (u64, bool)) {
    let (flags, reentrant) = saved;
    if !reentrant {
        OUTPUT_LOCK_CPU.store(0xFF, Ordering::Relaxed);
        OUTPUT_LOCK.store(false, Ordering::Release);
        // UART port I/O can cause a VM exit. Never hold the producer
        // lock across the normal async drain, or kick once per byte.
        #[cfg(target_arch = "x86_64")]
        if ASYNC_TX.load(Ordering::Acquire) {
            try_drain(256);
        }
    }
    crate::arch::hal::restore_interrupt_state(flags);
}

/// Check if the serial output lock is currently held (lock-free diagnostic).
pub fn is_output_locked() -> bool {
    OUTPUT_LOCK.load(Ordering::Relaxed)
}

/// Enter panic mode: halt all other CPUs, switch to blocking serial TX,
/// and force-release the output lock so crash diagnostics can be printed.
///
/// Called by the panic handler and fatal exception handlers.
pub fn enter_panic_mode() {
    // Prevent reentrant calls
    if PANIC_MODE.swap(true, Ordering::SeqCst) {
        return; // Already in panic mode (another CPU got here first)
    }

    // Disable interrupts on this CPU
    crate::arch::hal::disable_interrupts();

    // Force-release the output lock (previous holder may be dead)
    OUTPUT_LOCK.store(false, Ordering::Release);
    OUTPUT_LOCK_CPU.store(0xFF, Ordering::Release);

    // Switch to blocking TX — async buffer may be lost during panic
    #[cfg(target_arch = "x86_64")]
    ASYNC_TX.store(false, Ordering::Release);

    // Halt all other CPUs via IPI so they stop outputting
    crate::arch::hal::halt_other_cpus();

    // What was said right before the crash explains it best.
    #[cfg(target_arch = "x86_64")]
    write_waiting();
}

// ── Direct UART I/O helpers ────────────────────────────────────────────────

/// Write one byte directly to the UART (blocking, bypasses all locks/buffers).
/// Used for emergency output in deadlock detection, panic, and spinlock diagnostics.
///
/// # Safety
/// This writes directly to hardware without any lock. Only use when locks
/// cannot be safely acquired (e.g. inside a held spinlock guard, deadlock recovery).
#[inline]
pub unsafe fn emergency_write_byte(byte: u8) {
    uart_direct_write_byte(byte);
}

/// Write an emergency message without locks, but not into the middle of a
/// line that is on its way out. Readers of the port, such as the tests, then
/// see both messages whole.
pub fn emergency_message(write: impl FnOnce()) {
    let flags = crate::arch::hal::save_and_disable_interrupts();
    let alone = emergency_lock();
    #[cfg(target_arch = "x86_64")]
    EMERGENCIES.fetch_add(1, Ordering::SeqCst);
    #[cfg(target_arch = "x86_64")]
    let owns = pause_consumer();
    write();
    #[cfg(target_arch = "x86_64")]
    {
        EMERGENCIES.fetch_sub(1, Ordering::SeqCst);
        if owns {
            DRAIN_STATE.store(DRAIN_IDLE, Ordering::Release);
        }
        // Also without owning the queue: the consumer may have given way.
        if ASYNC_TX.load(Ordering::Acquire) {
            try_drain(256);
        }
    }
    if alone {
        EMERGENCY_CPU.store(NO_CPU, Ordering::Release);
    }
    crate::arch::hal::restore_interrupt_state(flags);
}

const NO_CPU: u8 = 0xFF;
/// The processor that writes an emergency message.
static EMERGENCY_CPU: AtomicU8 = AtomicU8::new(NO_CPU);

/// Processors that wait for the same lock report at the same moment. One
/// message comes after the other, but none waits for long: the first writer
/// may stand still. Expects interrupts to be off. Returns whether the lock
/// was taken and has to be given back.
fn emergency_lock() -> bool {
    const MOST_SPINS: u32 = 1_000_000;
    // Before cpu_id(), which may not work in a crash.
    if PANIC_MODE.load(Ordering::Relaxed) {
        return false;
    }
    let cpu = crate::arch::hal::cpu_id() as u8;
    for _ in 0..MOST_SPINS {
        match EMERGENCY_CPU.compare_exchange(NO_CPU, cpu, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => return true,
            // An exception inside the message of this very processor.
            Err(owner) if owner == cpu => return false,
            Err(_) => core::hint::spin_loop(),
        }
        // Another processor may wait for this one to drop old translations.
        #[cfg(target_arch = "x86_64")]
        crate::arch::x86::smp::poll_tlb_shootdown();
        if PANIC_MODE.load(Ordering::Relaxed) {
            break;
        }
    }
    false
}

/// Become the consumer of the queue and finish its current line. The wait is
/// bounded: the consumer may be this very processor, or one that stands still.
/// Expects interrupts to be off.
#[cfg(target_arch = "x86_64")]
fn pause_consumer() -> bool {
    const MOST_SPINS: u32 = 1_000_000;
    const MOST_BYTES: usize = 256;
    let mut spins = 0;
    while ASYNC_TX.load(Ordering::Acquire) {
        if DRAIN_STATE
            .compare_exchange(DRAIN_IDLE, DRAIN_ACTIVE, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            // The byte before the tail is the last one that was sent.
            let tail = TX_TAIL.load(Ordering::Relaxed);
            let mut last = TX_BUF[tail.wrapping_sub(1) & (TX_BUF_SIZE - 1)].load(Ordering::Relaxed);
            for _ in 0..MOST_BYTES {
                if last == b'\n' {
                    break;
                }
                // A line that stands still must not hold up the processor.
                if !(0..1024).any(|_| is_transmit_empty()) {
                    break;
                }
                let Some(byte) = tx_pop() else { break };
                // SAFETY: the consumer alone writes to the port, which is ready.
                unsafe { outb(COM1, byte) };
                last = byte;
            }
            return true;
        }
        spins += 1;
        if spins == MOST_SPINS {
            break;
        }
        core::hint::spin_loop();
    }
    false
}

/// A message leaves the queue in working order, also inside another one.
#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) fn kunit_emergency_message() -> bool {
    let mut calls = 0;
    emergency_message(|| calls += 1);
    emergency_message(|| emergency_message(|| calls += 1));
    if calls != 2 || !ASYNC_TX.load(Ordering::Acquire) {
        return calls == 2;
    }
    // The lock is free again after both, belongs to one processor at a time,
    // and a writer that stands still holds nobody up for ever.
    let flags = crate::arch::hal::save_and_disable_interrupts();
    let cpu = crate::arch::hal::cpu_id() as u8;
    let (first, inside) = (emergency_lock(), emergency_lock());
    let other = cpu.wrapping_add(1);
    EMERGENCY_CPU.store(other, Ordering::Release);
    let foreign = emergency_lock();
    let kept = EMERGENCY_CPU.load(Ordering::Acquire) == other;
    EMERGENCY_CPU.store(NO_CPU, Ordering::Release);
    crate::arch::hal::restore_interrupt_state(flags);
    if !first || inside || foreign || !kept {
        return false;
    }
    // Nothing leaves the queue while a message is on its way, not even if the
    // consumer is free.
    let flags = crate::arch::hal::save_and_disable_interrupts();
    EMERGENCIES.fetch_add(1, Ordering::SeqCst);
    for _ in 0..50_000_000u32 {
        if DRAIN_STATE.load(Ordering::Acquire) == DRAIN_IDLE {
            break;
        }
        core::hint::spin_loop();
    }
    let tail = TX_TAIL.load(Ordering::Acquire);
    crate::serial_println!("serial: this line waits for the emergency message");
    try_drain(256);
    let still = tail == TX_TAIL.load(Ordering::Acquire) && tail != TX_HEAD.load(Ordering::Acquire);
    EMERGENCIES.fetch_sub(1, Ordering::SeqCst);
    try_drain(256);
    crate::arch::hal::restore_interrupt_state(flags);
    if !still {
        return false;
    }
    crate::serial_println!("serial: the queue goes on after an emergency message");
    for _ in 0..50_000_000u32 {
        if TX_HEAD.load(Ordering::Acquire) == TX_TAIL.load(Ordering::Acquire) {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

#[inline]
unsafe fn uart_direct_write_byte(byte: u8) {
    #[cfg(target_arch = "x86_64")]
    {
        while inb(COM1 + 5) & 0x20 == 0 {}
        outb(COM1, byte);
    }
    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::arm64::serial::write_byte(byte);
    }
}

// ── Kernel log ring buffer (pre-heap, interrupt-safe) ──────────────────────

/// Size of the kernel log ring buffer in bytes.
const LOG_BUF_SIZE: usize = 32 * 1024; // 32 KiB
static LOG_BUF: [AtomicU8; LOG_BUF_SIZE] = [const { AtomicU8::new(0) }; LOG_BUF_SIZE];
static LOG_WRITE_POS: AtomicUsize = AtomicUsize::new(0);
static LOG_TOTAL_WRITTEN: AtomicUsize = AtomicUsize::new(0);

fn log_push_byte(byte: u8) {
    let pos = LOG_WRITE_POS.load(Ordering::Relaxed) & (LOG_BUF_SIZE - 1);
    LOG_BUF[pos].store(byte, Ordering::Relaxed);
    LOG_WRITE_POS.store((pos + 1) & (LOG_BUF_SIZE - 1), Ordering::Relaxed);
    LOG_TOTAL_WRITTEN.fetch_add(1, Ordering::Relaxed);
}

/// Copy kernel log into `dst`. Returns number of bytes written.
pub fn read_log(dst: &mut [u8]) -> usize {
    let total = LOG_TOTAL_WRITTEN.load(Ordering::Relaxed);
    if total == 0 || dst.is_empty() {
        return 0;
    }
    let available = total.min(LOG_BUF_SIZE);
    let write_pos = LOG_WRITE_POS.load(Ordering::Relaxed);
    let start = if total <= LOG_BUF_SIZE { 0 } else { write_pos };
    let copy_len = available.min(dst.len());

    for i in 0..copy_len {
        let idx = (start + i) & (LOG_BUF_SIZE - 1);
        dst[i] = LOG_BUF[idx].load(Ordering::Relaxed);
    }
    copy_len
}

// ── Async TX ring buffer (x86 only — COM1 IRQ 4 / THRE) ────────────────────

#[cfg(target_arch = "x86_64")]
const TX_BUF_SIZE: usize = 64 * 1024;
#[cfg(target_arch = "x86_64")]
static TX_BUF: [AtomicU8; TX_BUF_SIZE] = [const { AtomicU8::new(0) }; TX_BUF_SIZE];
/// Producer (write_byte) writes here.
#[cfg(target_arch = "x86_64")]
static TX_HEAD: AtomicUsize = AtomicUsize::new(0);
/// Consumer (ISR) reads from here.
#[cfg(target_arch = "x86_64")]
static TX_TAIL: AtomicUsize = AtomicUsize::new(0);

/// Push one byte into the TX ring buffer.  Returns false if full (byte dropped).
#[cfg(target_arch = "x86_64")]
#[inline]
fn tx_push(byte: u8) -> bool {
    let head = TX_HEAD.load(Ordering::Relaxed) & (TX_BUF_SIZE - 1);
    let next = (head + 1) & (TX_BUF_SIZE - 1);
    if next == TX_TAIL.load(Ordering::Acquire) & (TX_BUF_SIZE - 1) {
        return false; // full — drop
    }
    TX_BUF[head].store(byte, Ordering::Relaxed);
    TX_HEAD.store(next, Ordering::Release);
    true
}

/// Pop one byte from the TX ring buffer.  Returns None if empty.
#[cfg(target_arch = "x86_64")]
#[inline]
fn tx_pop() -> Option<u8> {
    let tail = TX_TAIL.load(Ordering::Relaxed) & (TX_BUF_SIZE - 1);
    if tail == TX_HEAD.load(Ordering::Acquire) & (TX_BUF_SIZE - 1) {
        return None;
    }
    let byte = TX_BUF[tail].load(Ordering::Relaxed);
    TX_TAIL.store((tail + 1) & (TX_BUF_SIZE - 1), Ordering::Release);
    Some(byte)
}

/// Write the end of what still waits. A slow line must not hold up the
/// crash screen for long, so older text is left out.
#[cfg(target_arch = "x86_64")]
fn write_waiting() {
    const MOST: usize = 8 * 1024;
    let head = TX_HEAD.load(Ordering::Acquire);
    let waiting = head.wrapping_sub(TX_TAIL.load(Ordering::Acquire)) & (TX_BUF_SIZE - 1);
    if waiting > MOST {
        TX_TAIL.store(head.wrapping_sub(MOST) & (TX_BUF_SIZE - 1), Ordering::Release);
    }
    // Bounded, should another processor still add to it.
    for _ in 0..MOST {
        let Some(byte) = tx_pop() else { break };
        // SAFETY: this processor alone writes to the port from now on.
        unsafe { uart_direct_write_byte(byte) };
    }
}

/// COM1 can be an 8250 with no FIFO. Only use 16-byte bursts if a
/// working 16550-compatible FIFO was reported by the interrupt ID register.
#[cfg(target_arch = "x86_64")]
static TX_DEPTH: AtomicU8 = AtomicU8::new(1);

/// One consumer owns both the tail and the transmitter interrupt enable.
/// A concurrent kick publishes PENDING even while the owner is disarming
/// the interrupt for an empty queue. The owner must then check again.
#[cfg(target_arch = "x86_64")]
static DRAIN_STATE: AtomicU8 = AtomicU8::new(DRAIN_IDLE);
#[cfg(target_arch = "x86_64")]
const DRAIN_IDLE: u8 = 0;
#[cfg(target_arch = "x86_64")]
const DRAIN_ACTIVE: u8 = 1;

/// Emergency messages on their way. The consumer gives way to them after each
/// burst. It may have stood still for so long, on a virtual processor without
/// time on the host, that the message no longer waits for it.
#[cfg(target_arch = "x86_64")]
static EMERGENCIES: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_arch = "x86_64")]
fn try_drain(max: usize) {
    const IDLE: u8 = DRAIN_IDLE;
    const ACTIVE: u8 = DRAIN_ACTIVE;
    const PENDING: u8 = 2;
    if DRAIN_STATE.swap(PENDING, Ordering::AcqRel) != IDLE {
        return;
    }
    let depth = TX_DEPTH.load(Ordering::Relaxed) as usize;
    let mut budget = max;
    loop {
        DRAIN_STATE.swap(ACTIVE, Ordering::AcqRel);
        // Reading IIR acknowledges THRE. A busy ISR must leave that
        // acknowledgement to the owner, or a new edge could be lost.
        unsafe {
            let _ = inb(COM1 + 2);
        }
        while budget > 0 && ASYNC_TX.load(Ordering::Acquire) && EMERGENCIES.load(Ordering::SeqCst) == 0 {
            let tail = TX_TAIL.load(Ordering::Relaxed);
            let head = TX_HEAD.load(Ordering::Acquire);
            let available = head.wrapping_sub(tail) & (TX_BUF_SIZE - 1);
            if available == 0 || !is_transmit_empty() {
                break;
            }
            let count = available.min(depth).min(budget);
            let mut burst = [0u8; 16];
            for i in 0..count {
                burst[i] = TX_BUF[(tail + i) & (TX_BUF_SIZE - 1)].load(Ordering::Relaxed);
            }
            // SAFETY: the transmitter is empty, the burst fits its FIFO
            // and the source is a kernel stack buffer valid for count bytes.
            unsafe {
                core::arch::asm!(
                    "rep outsb",
                    in("dx") COM1,
                    inout("rsi") burst.as_ptr() => _,
                    inout("rcx") count => _,
                    options(nostack, readonly, preserves_flags),
                );
            }
            TX_TAIL.store((tail + count) & (TX_BUF_SIZE - 1), Ordering::Release);
            budget -= count;
        }
        let pending = TX_TAIL.load(Ordering::Relaxed) != TX_HEAD.load(Ordering::Acquire);
        // The IRQ can arrive on another CPU the instant we re-enable
        // THRE. Disarm while owning the tail, then publish IDLE first.
        // An intervening drain can at worst cause one extra empty IRQ.
        unsafe { outb(COM1 + 1, 0); }
        if pending {
            DRAIN_STATE.store(IDLE, Ordering::SeqCst);
            // The end of an emergency message starts the consumer again.
            // Until then the interrupt would only come back at once.
            if ASYNC_TX.load(Ordering::Acquire) && EMERGENCIES.load(Ordering::SeqCst) == 0 {
                unsafe { outb(COM1 + 1, 0x02); }
            }
            return;
        }
        if DRAIN_STATE
            .compare_exchange(ACTIVE, IDLE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return;
        }
        // A producer raced the empty check. Check again before leaving.
    }
}

/// Flush the async TX buffer by draining all pending bytes directly to the UART.
/// Switches to blocking TX so subsequent output is serialized without interleaving.
/// Also force-releases the output lock if held by another CPU that may have crashed.
///
/// Call this before printing crash reports or other critical diagnostic output.
#[cfg(target_arch = "x86_64")]
pub fn flush_blocking() {
    // Disable async TX so new writes go directly to UART
    ASYNC_TX.store(false, Ordering::Release);

    // Force-release the output lock — the previous holder may have crashed
    OUTPUT_LOCK_CPU.store(0xFF, Ordering::Release);
    OUTPUT_LOCK.store(false, Ordering::Release);

    // Drain whatever is still in the TX ring buffer
    while let Some(b) = tx_pop() {
        unsafe {
            while inb(COM1 + 5) & 0x20 == 0 {
                core::hint::spin_loop();
            }
            outb(COM1, b);
        }
    }

    // Disable THRE interrupt — no more async sends
    unsafe {
        let ier = inb(COM1 + 1);
        outb(COM1 + 1, ier & !0x02);
    }
}

#[cfg(target_arch = "aarch64")]
pub fn flush_blocking() {
    OUTPUT_LOCK_CPU.store(0xFF, Ordering::Release);
    OUTPUT_LOCK.store(false, Ordering::Release);
}

/// Initialize the serial port.
pub fn init() {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        outb(COM1 + 1, 0x00); // Disable all interrupts
        outb(COM1 + 3, 0x80); // Enable DLAB (set baud rate divisor)
        outb(COM1 + 0, 0x01); // Set divisor to 1 (115200 baud)
        outb(COM1 + 1, 0x00); //   hi byte
        outb(COM1 + 3, 0x03); // 8 bits, no parity, one stop bit (8N1)
        outb(COM1 + 2, 0xC7); // Enable FIFO, clear them, 14-byte threshold
        TX_DEPTH.store(
            if inb(COM1 + 2) & 0xC0 == 0xC0 { 16 } else { 1 },
            Ordering::Relaxed,
        );
        outb(COM1 + 4, 0x0B); // IRQs enabled, RTS/DSR set (OUT2 needed for ISA IRQ)

        SERIAL_INITIALIZED.store(true, Ordering::Release);
    }

    #[cfg(target_arch = "aarch64")]
    unsafe {
        crate::arch::arm64::serial::init();
        SERIAL_INITIALIZED.store(true, Ordering::Release);
    }
}

/// Switch from blocking to async TX mode.
/// Call once after the IRQ subsystem is ready (IRQ handler registered, IRQ 4 unmasked).
#[cfg(target_arch = "x86_64")]
pub fn enable_async() {
    // Register COM1 IRQ handler and unmask IRQ 4
    crate::arch::x86::irq::register_irq(4, serial_irq_handler);

    if crate::arch::x86::apic::is_initialized() {
        crate::arch::x86::ioapic::unmask_irq(4);
    } else {
        crate::arch::x86::pic::unmask(4);
    }

    ASYNC_TX.store(true, Ordering::Release);
}

/// No-op on ARM64 (PL011 uses blocking TX for now).
#[cfg(target_arch = "aarch64")]
pub fn enable_async() {
    // ARM64: PL011 uses blocking TX; async TX not implemented yet
}

#[cfg(target_arch = "x86_64")]
fn is_transmit_empty() -> bool {
    unsafe { inb(COM1 + 5) & 0x20 != 0 }
}

/// Write a single byte to the serial port, also capturing it in the log ring buffer.
fn write_byte(byte: u8) {
    if !SERIAL_INITIALIZED.load(Ordering::Acquire) {
        return;
    }
    // Always capture to log ring buffer
    log_push_byte(byte);

    #[cfg(target_arch = "x86_64")]
    {
        if ASYNC_TX.load(Ordering::Acquire) {
            // output_lock_release starts the consumer after the message.
            // A stalled physical UART must never block the kernel.
            let _ = tx_push(byte);
        } else {
            // Early boot: blocking poll
            while !is_transmit_empty() {
                core::hint::spin_loop();
            }
            unsafe {
                outb(COM1, byte);
            }
        }
    }

    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::arm64::serial::write_byte(byte);
    }
}

/// COM1 (IRQ 4) interrupt handler — drains the TX buffer into the UART FIFO.
#[cfg(target_arch = "x86_64")]
fn serial_irq_handler(_irq: u8) {
    if ASYNC_TX.load(Ordering::Acquire) {
        try_drain(256);
    } else {
        unsafe {
            let _ = inb(COM1 + 2);
        }
    }
}

impl fmt::Write for SerialPort {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            if byte == b'\n' {
                write_byte(b'\r');
            }
            write_byte(byte);
        }
        Ok(())
    }
}

/// Raw console writes share the producer lock with formatted diagnostics.
/// Bound the IRQ-off interval even for large user writes.
pub fn write_bytes(bytes: &[u8]) {
    for chunk in bytes.chunks(256) {
        let saved = output_lock_acquire();
        for &byte in chunk {
            write_byte(byte);
        }
        output_lock_release(saved);
    }
}

pub fn print(args: fmt::Arguments<'_>, timestamp: bool) {
    use core::fmt::Write;
    let saved = output_lock_acquire();
    if timestamp {
        let ticks = crate::arch::hal::timer_current_ticks();
        let ms = ticks as u64 * 1000 / crate::arch::hal::timer_frequency_hz();
        let _ = writeln!(SerialPort, "[{}] {}", ms, args);
    } else {
        let _ = SerialPort.write_fmt(args);
    }
    output_lock_release(saved);
}

#[macro_export]
macro_rules! serial_print {
    ($($arg:tt)*) => {{
        $crate::drivers::serial::print(format_args!($($arg)*), false);
    }};
}

/// Helper for `serial_println!` — returns the current thread name as a printable wrapper.
/// Lock-free, safe to call from interrupt handlers and early boot.
pub fn caller_name() -> CallerName {
    let raw = crate::task::scheduler::debug_current_thread_name();
    CallerName(raw)
}

/// Wrapper for printing the caller thread name in `serial_println!`.
pub struct CallerName([u8; 32]);

impl fmt::Display for CallerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let len = self.0.iter().position(|&b| b == 0).unwrap_or(32);
        if len == 0 {
            f.write_str("kernel")
        } else {
            let s = core::str::from_utf8(&self.0[..len]).unwrap_or("?");
            f.write_str(s)
        }
    }
}

#[macro_export]
macro_rules! serial_println {
    () => { $crate::serial_print!("\n") };
    ($($arg:tt)*) => {{
        $crate::drivers::serial::print(format_args!($($arg)*), true);
    }};
}

/// Like `serial_println!`, but only prints when verbose serial mode is enabled.
/// Used for driver/subsystem messages that are not essential during normal operation.
/// Enable at runtime via `set_verbose(true)` or `SYS_SET_SERIAL_VERBOSE` syscall.
#[macro_export]
macro_rules! serial_verbose_println {
    () => {};
    ($($arg:tt)*) => {{
        if $crate::drivers::serial::is_verbose() {
            $crate::serial_println!($($arg)*);
        }
    }};
}

/// Like `serial_print!`, but only prints when verbose serial mode is enabled.
#[macro_export]
macro_rules! serial_verbose_print {
    ($($arg:tt)*) => {{
        if $crate::drivers::serial::is_verbose() {
            $crate::serial_print!($($arg)*);
        }
    }};
}

#[cfg(feature = "debug_verbose")]
#[macro_export]
macro_rules! debug_println {
    () => { $crate::serial_print!("[DBG] \n") };
    ($($arg:tt)*) => { $crate::serial_print!("[DBG] {}\n", format_args!($($arg)*)) };
}

#[cfg(not(feature = "debug_verbose"))]
#[macro_export]
macro_rules! debug_println {
    ($($arg:tt)*) => {};
}
