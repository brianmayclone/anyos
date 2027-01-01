// SPDX-License-Identifier: MIT
//! Messages that must go out at once, past the queue of the serial port.
use super::*;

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

/// For a fault inside the kernel, before its report: write what still waits, and
/// from now on everything directly. Its processor may hold locks, and nothing
/// may start the queue again. A program that crashed needs none of this.
#[cfg(target_arch = "x86_64")]
pub fn flush_blocking() {
    let flags = crate::arch::hal::save_and_disable_interrupts();
    // Two that empty the queue at once would mix up the letters. The other one
    // gives way after a few bytes, unless it stands still. If two processors
    // report a fault at the same moment, the second does not wait, and letters
    // can still change places. That is better than a report that never comes.
    EMERGENCIES.fetch_add(1, Ordering::SeqCst);
    let owns = pause_consumer();
    ASYNC_TX.store(false, Ordering::Release);

    // The holder of the lock may have crashed.
    OUTPUT_LOCK_CPU.store(0xFF, Ordering::Release);
    OUTPUT_LOCK.store(false, Ordering::Release);

    while let Some(byte) = tx_pop() {
        // SAFETY: the port is there, or nothing would be in the queue.
        unsafe { uart_direct_write_byte(byte) };
    }
    // SAFETY: as above. No interrupt has to ask for more bytes.
    unsafe { outb(COM1 + 1, inb(COM1 + 1) & !0x02) };
    if owns {
        DRAIN_STATE.store(DRAIN_IDLE, Ordering::Release);
    }
    EMERGENCIES.fetch_sub(1, Ordering::SeqCst);
    crate::arch::hal::restore_interrupt_state(flags);
}

#[cfg(target_arch = "aarch64")]
pub fn flush_blocking() {
    OUTPUT_LOCK_CPU.store(0xFF, Ordering::Release);
    OUTPUT_LOCK.store(false, Ordering::Release);
}

/// Before the computer switches off or restarts: send what still waits. A port that
/// takes nothing must not keep the computer on.
#[cfg(target_arch = "x86_64")]
pub fn finish() {
    const MOST_BYTES: usize = 8 * 1024;
    const MOST_POLLS: u32 = 100_000;
    let (mut sent, mut polls) = (0, 0);
    while sent < MOST_BYTES && polls < MOST_POLLS {
        let tail = TX_TAIL.load(Ordering::Acquire);
        if !ASYNC_TX.load(Ordering::Acquire) || tail == TX_HEAD.load(Ordering::Acquire) {
            return;
        }
        try_drain(256);
        let more = TX_TAIL.load(Ordering::Acquire).wrapping_sub(tail) & (TX_BUF_SIZE - 1);
        sent += more;
        polls = if more == 0 { polls + 1 } else { 0 };
    }
}

#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) fn kunit_finish() -> bool {
    if !ASYNC_TX.load(Ordering::Acquire) {
        return false;
    }
    // Without interrupts nothing but finish() sends here.
    let flags = crate::arch::hal::save_and_disable_interrupts();
    // Lines of other tests, more of them than one call may send
    for _ in 0..16 {
        finish();
    }
    for _ in 0..40 {
        for byte in *b"serial: this line goes out before the power does\r\n" {
            let _ = tx_push(byte);
        }
    }
    finish();
    let good = TX_HEAD.load(Ordering::Acquire) == TX_TAIL.load(Ordering::Acquire);
    crate::arch::hal::restore_interrupt_state(flags);
    good
}

/// What waits goes out before a report from inside the kernel, also when the
/// consumer stands still, and the queue can be used again.
#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) fn kunit_flush() -> bool {
    if !ASYNC_TX.load(Ordering::Acquire) {
        return true;
    }
    let flags = crate::arch::hal::save_and_disable_interrupts();
    let mut good = true;
    for still in [false, true] {
        for _ in 0..50_000_000u32 {
            if DRAIN_STATE.load(Ordering::Acquire) == DRAIN_IDLE {
                break;
            }
            core::hint::spin_loop();
        }
        if still {
            DRAIN_STATE.store(DRAIN_ACTIVE, Ordering::Release);
        }
        crate::serial_println!("serial: this line goes out before the report");
        flush_blocking();
        good &= TX_HEAD.load(Ordering::Acquire) == TX_TAIL.load(Ordering::Acquire);
        good &= !ASYNC_TX.load(Ordering::Acquire) && EMERGENCIES.load(Ordering::SeqCst) == 0;
        // Taken over from one that stands still, it stays with that one.
        good &= (DRAIN_STATE.load(Ordering::Acquire) != DRAIN_IDLE) == still;
        DRAIN_STATE.store(DRAIN_IDLE, Ordering::Release);
        ASYNC_TX.store(true, Ordering::Release);
    }
    crate::arch::hal::restore_interrupt_state(flags);
    good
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
