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

mod emergency;
pub use emergency::*;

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

/// Lines that were left out because of `busy`, and not yet told
static LEFT_OUT: AtomicUsize = AtomicUsize::new(0);

/// Whether so much waits that a line which only accompanies a write should be
/// left out. A full buffer cuts lines in the middle, also those that matter.
/// Producers that find it half full already help the consumer.
pub fn busy() -> bool {
    #[cfg(target_arch = "x86_64")]
    if ASYNC_TX.load(Ordering::Acquire) {
        let used = TX_HEAD.load(Ordering::Acquire).wrapping_sub(TX_TAIL.load(Ordering::Acquire));
        if used & (TX_BUF_SIZE - 1) >= TX_BUF_SIZE / 2 {
            LEFT_OUT.fetch_add(1, Ordering::Relaxed);
            return true;
        }
    }
    false
}

/// How many lines were left out since the last call
pub fn take_left_out() -> usize {
    if LEFT_OUT.load(Ordering::Relaxed) == 0 { 0 } else { LEFT_OUT.swap(0, Ordering::Relaxed) }
}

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
    drain(max, true);
}

/// `again`: the port may interrupt as soon as it takes more. Without that the rest
/// waits for the next call.
#[cfg(target_arch = "x86_64")]
fn drain(max: usize, again: bool) {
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
            if again && ASYNC_TX.load(Ordering::Acquire) && EMERGENCIES.load(Ordering::SeqCst) == 0 {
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
        if UNLIMITED || crate::task::scheduler::cpu_idle(crate::arch::hal::cpu_id()) {
            try_drain(64);
        } else {
            // A virtual port is ready again at once. Its next interrupt would come before
            // the thread below has done anything, until nothing waits any more. Off
            // before the first byte, or the port asks for another turn meanwhile.
            unsafe { outb(COM1 + 1, 0); }
            drain(SHARE, false);
            HELD.store(true, Ordering::Release);
        }
    } else {
        unsafe {
            let _ = inb(COM1 + 2);
        }
    }
}

/// Bytes in each millisecond that may hold up a thread. A real port at 115200 baud
/// sends fewer.
#[cfg(target_arch = "x86_64")]
const SHARE: usize = 16;
/// For the search for a fault that hangs the whole machine: it must not take the last
/// lines with it. Programs wait for the output again.
#[cfg(target_arch = "x86_64")]
const UNLIMITED: bool = cfg!(feature = "serial-unlimited");
/// The rest waits for the timer.
#[cfg(target_arch = "x86_64")]
static HELD: AtomicBool = AtomicBool::new(false);

/// From the timer interrupt of the first processor, which always has one
#[cfg(target_arch = "x86_64")]
pub(crate) fn tick() {
    if HELD.load(Ordering::Relaxed) && HELD.swap(false, Ordering::AcqRel) {
        // Nothing goes out here, only the interrupt is allowed again.
        try_drain(0);
    }
}

/// While much waits, a thread that computes keeps most of its time, and the output
/// still goes on. Needs a thread of its own: the processor of the tests counts as idle.
#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) fn kunit_share() -> bool {
    use crate::{arch::x86::pit, task::scheduler};
    static DONE: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn compute() {
        // Another thread may print meanwhile and send for itself.
        let good = (0..5).any(|_| {
            let saved = output_lock_acquire();
            for _ in 0..600 {
                for byte in *b"serial: the output waits while a thread computes\r\n" {
                    let _ = tx_push(byte);
                }
            }
            // The interrupt may come before the next line of this function.
            let (from, begun) = (TX_TAIL.load(Ordering::Acquire), pit::elapsed_100ns());
            output_lock_release(saved);
            let (mut last, mut away) = (begun, 0);
            while last - begun < 200_000 {
                core::hint::spin_loop();
                let now = pit::elapsed_100ns();
                away = (now - last).max(away);
                last = now;
            }
            let sent = TX_TAIL.load(Ordering::Acquire).wrapping_sub(from) & (TX_BUF_SIZE - 1);
            let ms = (pit::elapsed_100ns() - begun) as usize / 10_000;
            let away = away / 10;
            crate::serial_println!("serial: {} bytes in {} ms beside a thread, away for {} us at most", sent, ms, away);
            // A processor that is away takes no other interrupt either.
            sent > 0 && sent <= 256 + SHARE * (ms + 2) && away < 5000
        });
        DONE.store(1 + usize::from(good), Ordering::Release);
        scheduler::exit_current(0);
    }
    // Only after the start the port has its interrupt.
    if UNLIMITED || !ASYNC_TX.load(Ordering::Acquire) {
        return UNLIMITED;
    }
    DONE.store(0, Ordering::Release);
    scheduler::spawn(compute, 100, "kunit-serial");
    let begun = pit::elapsed_100ns();
    while DONE.load(Ordering::Acquire) == 0 && pit::elapsed_100ns() - begun < 30_000_000 {
        scheduler::sleep_until(pit::get_ticks().wrapping_add(2));
    }
    DONE.load(Ordering::Acquire) == 2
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
