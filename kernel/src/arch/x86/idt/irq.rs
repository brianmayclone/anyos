//! Hardware interrupt dispatch for the x86 IRQ stubs.
//! This path handles timer events, checks the kernel stack and acknowledges
//! interrupts before control passes to handlers that may switch tasks.

use super::crash::{uart_put_dec, uart_put_hex, uart_putc, uart_puts};
use super::InterruptFrame;
use crate::serial_println;
use core::sync::atomic::{AtomicU32, Ordering};

/// Hardware IRQ dispatcher called from assembly IRQ stubs.
///
/// Sends EOI (to APIC or PIC) before dispatching to the registered
/// handler, since handlers like the scheduler may context-switch and
/// never return.
#[no_mangle]
pub extern "C" fn irq_handler(frame: &mut InterruptFrame) {
    let irq = (frame.int_no - 32) as u8;
    // Keep the physical source before a short timer becomes a reschedule.
    crate::arch::x86::power::idle::interrupt(irq);

    // Between two ticks the timer only ends short waits.
    let irq = if irq == 16 {
        use crate::arch::x86::local_timer::{interrupt, Due};
        match interrupt() {
            Due::Tick => irq,
            // Go on like the call to run the scheduler.
            Due::Thread => crate::arch::x86::apic::VECTOR_IPI_RESCHED - 32,
            Due::Nothing => return crate::arch::x86::apic::eoi(),
        }
    } else {
        irq
    };

    // Retain the interrupted privilege level through legacy IRQ dispatch,
    // where the timer handler only receives the IRQ number.
    if irq == 16 || (irq == 0 && !crate::arch::x86::apic::is_initialized()) {
        crate::task::scheduler::record_timer_origin(frame.cs & 3 == 3);
        if crate::task::scheduler::debug_is_current_user() {
            crate::syscall::windows::samples::tick(frame.cs & 3 == 3, frame.rip);
        }
    }

    // LAPIC timer (IRQ 16): per-tick safety checks + debug tick-rate output.
    if irq == 16 {
        #[cfg(not(test))]
        if frame.cs & 3 == 0 {
            crate::drivers::nt::leave_loop(&mut frame.rip, &mut frame.rsp);
        }
        // Use current_cpu_id() for correctness — it maps the hardware LAPIC ID
        // to the logical CPU index via CPU_DATA lookup. LAPIC IDs may not be
        // contiguous on all hypervisors (e.g., VirtualBox can assign 0,2,4,6).
        let cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;

        // Periodic uptime summary every 60s (CPU 0 only, LAPIC at 1000Hz)
        if cpu_id == 0 {
            static LAPIC_TICK_CTR: AtomicU32 = AtomicU32::new(0);
            let ctr = LAPIC_TICK_CTR.fetch_add(1, Ordering::Relaxed) + 1;
            if ctr % 60_000 == 0 {
                let uptime_ms = crate::arch::x86::pit::get_ticks();
                let secs = uptime_ms / 1000;
                let mins = secs / 60;
                let hrs = mins / 60;
                // The version belongs next to it: a picture of the last lines
                // then shows which system wrote them.
                serial_println!(
                    "uptime: {}h {}m {}s, anyOS {}",
                    hrs,
                    mins % 60,
                    secs % 60,
                    option_env!("ANYOS_VERSION").unwrap_or("dev")
                );
            }
            // Pet the hardware watchdog every ~1s (1024 ticks at 1000 Hz).
            if ctr % 1024 == 0 {
                crate::drivers::watchdog::pet();
            }
        }
        if cpu_id < 8 {
            // TSS.RSP0 corruption check on EVERY timer tick.
            // When a user thread is running on this CPU, TSS.RSP0 must point to
            // a valid kernel stack. The CPU reads RSP0 on any ring 3→0 interrupt
            // transition — if it's 0 or corrupt, the CPU loads RSP=0, pushes the
            // interrupt frame to near-zero, and we get an unrecoverable #DF.
            // Checking here catches corruption BEFORE the next user-mode interrupt.
            if crate::task::scheduler::cpu_has_active_thread(cpu_id) {
                let tss_rsp0 = crate::arch::x86::tss::get_kernel_stack_for_cpu(cpu_id);
                let (stack_bottom, stack_top) = crate::task::scheduler::get_stack_bounds(cpu_id);
                // Check 1: RSP0 must be in kernel higher-half
                let rsp0_range_bad = !crate::memory::stacks::plausible(tss_rsp0);
                // Check 2: RSP0 must be within the current thread's stack bounds.
                // If RSP0 points to a different thread's freed stack, the next
                // ring 3→0 transition pushes the frame to wrong memory → garbled.
                let rsp0_bounds_bad = stack_bottom != 0
                    && stack_top != 0
                    && (tss_rsp0 < stack_bottom || tss_rsp0 > stack_top);
                if rsp0_range_bad || rsp0_bounds_bad {
                    let tid = crate::task::scheduler::debug_current_tid();
                    if rsp0_range_bad {
                        uart_puts(b"\n!!!TSS.RSP0 CORRUPT cpu=");
                    } else {
                        uart_puts(b"\n!!!TSS.RSP0 OUT-OF-BOUNDS cpu=");
                    }
                    uart_put_dec(cpu_id as u32);
                    uart_puts(b" rsp0=");
                    uart_put_hex(tss_rsp0);
                    uart_puts(b" tid=");
                    uart_put_dec(tid);
                    uart_puts(b" stack=[");
                    uart_put_hex(stack_bottom);
                    uart_puts(b"..");
                    uart_put_hex(stack_top);
                    uart_puts(b"]\n");
                    // Attempt repair: use the per-CPU stack bounds (set by scheduler)
                    if crate::memory::stacks::plausible(stack_top) {
                        crate::arch::x86::tss::set_kernel_stack_for_cpu(cpu_id, stack_top);
                        crate::arch::x86::syscall_msr::set_kernel_rsp(cpu_id, stack_top);
                        uart_puts(b"  REPAIRED RSP0=");
                        uart_put_hex(stack_top);
                        uart_putc(b'\n');
                    }
                }
            }

            // PERCPU.kernel_rsp corruption check (SYSCALL path uses this, NOT TSS.RSP0).
            // The SYSCALL fast entry loads RSP from [gs:0] = PERCPU.kernel_rsp.
            // If this is corrupt but TSS.RSP0 is fine, INT 0x80 works but SYSCALL crashes.
            // This closes the blind spot where set_kernel_rsp had no validation.
            if crate::task::scheduler::cpu_has_active_thread(cpu_id) {
                let percpu_rsp = crate::arch::x86::syscall_msr::get_kernel_rsp(cpu_id);
                if percpu_rsp != 0 && !crate::memory::stacks::plausible(percpu_rsp) {
                    let tid = crate::task::scheduler::debug_current_tid();
                    uart_puts(b"\n!!!PERCPU.kernel_rsp CORRUPT cpu=");
                    uart_put_dec(cpu_id as u32);
                    uart_puts(b" rsp=");
                    uart_put_hex(percpu_rsp);
                    uart_puts(b" tid=");
                    uart_put_dec(tid);
                    uart_putc(b'\n');
                    // Repair from per-CPU stack bounds
                    let (_, stack_top) = crate::task::scheduler::get_stack_bounds(cpu_id);
                    if crate::memory::stacks::plausible(stack_top) {
                        crate::arch::x86::syscall_msr::set_kernel_rsp(cpu_id, stack_top);
                        uart_puts(b"  REPAIRED PERCPU.kernel_rsp=");
                        uart_put_hex(stack_top);
                        uart_putc(b'\n');
                    }
                }
            }

            // Stack canary check: detect kernel stack overflow on every timer tick.
            // The canary at the bottom of the current thread's stack is the earliest
            // indicator of overflow — fires before the overflow corrupts adjacent
            // heap memory (which causes the garbled InterruptFrame crashes).
            if crate::task::scheduler::cpu_has_active_thread(cpu_id) {
                let (stack_bottom, _) = crate::task::scheduler::get_stack_bounds(cpu_id);
                if crate::memory::stacks::plausible(stack_bottom) {
                    let canary = unsafe { *(stack_bottom as *const u64) };
                    if canary != crate::task::thread::STACK_CANARY {
                        let tid = crate::task::scheduler::debug_current_tid();
                        uart_puts(b"\n!!!STACK CANARY DEAD cpu=");
                        uart_put_dec(cpu_id as u32);
                        uart_puts(b" tid=");
                        uart_put_dec(tid);
                        uart_puts(b" canary=");
                        uart_put_hex(canary);
                        uart_putc(b'\n');
                        // Kill the thread to prevent further corruption
                        crate::task::scheduler::try_exit_current(139);
                    }
                }
            }

            // Historical note: a `refresh_kernel_gs_base()` call lived here
            // to compensate for QEMU TCG MSR leaks. Under the old invariant
            // (swapgs back to user inside the syscall handler, Phase 3) the
            // call was harmless: during kernel residency KERNEL_GS_BASE was
            // supposed to equal PERCPU, so overwriting it was a no-op.
            //
            // Post-commit 241b1475 the invariant flipped — GS.base stays at
            // PERCPU for the whole kernel residency and KERNEL_GS_BASE holds
            // the user's saved GS (typically 0). A refresh in that state
            // would clobber KERNEL_GS_BASE with PERCPU, making the final
            // Phase 6 `swapgs` a no-op and leaking GS.base=PERCPU to ring 3.
            // MSR-leak recovery now lives in the Phase 1b LAPIC-ID check
            // inside syscall_fast.asm, which is immune to this ambiguity.
        }
    }

    // Real-time stack overflow detection: check if the interrupted RSP is
    // within the current thread's kernel stack bounds. This catches overflows
    // BEFORE the stack corrupts adjacent heap memory (which causes mysterious
    // crashes with corrupted interrupt frames — CS/RIP contain heap data).
    // Only check when a kernel thread is active (not idle, not user mode).
    // Skip when CPU is idle (PER_CPU_HAS_THREAD=false) — the idle context
    // runs on the boot stack, not a heap-allocated thread stack.
    let is_kernel_thread = frame.cs & 3 == 0;
    let mut stack_overflow = false;
    if is_kernel_thread {
        let cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
        if crate::task::scheduler::cpu_has_active_thread(cpu_id) {
            if !crate::task::scheduler::check_rsp_in_bounds(cpu_id, frame.rsp) {
                let (bottom, top) = crate::task::scheduler::get_stack_bounds(cpu_id);
                let stack_size = top.wrapping_sub(bottom);
                // Only flag as real overflow if RSP is within one stack-size below
                // the bottom. If RSP is much further away (e.g., on the AP idle
                // stack after context_switch), the check is a false positive —
                // the CPU is running on a different stack, not an overflowed one.
                let delta_below = bottom.wrapping_sub(frame.rsp);
                if delta_below <= stack_size && frame.rsp < bottom {
                    let tid = crate::task::scheduler::debug_current_tid();
                    let tss_rsp0 = crate::arch::x86::tss::get_kernel_stack_for_cpu(cpu_id);
                    let percpu_krsp = crate::arch::x86::syscall_msr::get_kernel_rsp(cpu_id);
                    crate::serial_println!(
                        "STACK OVERFLOW in IRQ! CPU{} TID={} RSP={:#018x} stack=[{:#018x}..{:#018x}]",
                        cpu_id, tid, frame.rsp, bottom, top,
                    );
                    crate::serial_println!(
                        "  TSS.RSP0={:#018x} PERCPU[{}].krsp={:#018x} delta={}",
                        tss_rsp0,
                        cpu_id,
                        percpu_krsp,
                        bottom.wrapping_sub(frame.rsp),
                    );
                    stack_overflow = true;
                    crate::task::scheduler::try_exit_current(139);
                }
            }
        }
    }

    // Send EOI before dispatch — handlers (e.g. scheduler) may context_switch
    // and never return, so EOI must be sent first to allow further interrupts.
    if crate::arch::x86::apic::is_initialized() {
        crate::arch::x86::apic::eoi();
    } else {
        crate::arch::x86::pic::send_eoi(irq);
    }

    // CRITICAL: Skip dispatch when stack overflow detected. Continuing with
    // schedule() on a corrupted stack would write past the allocation boundary
    // and corrupt adjacent heap memory (other threads' contexts, page tables, etc).
    if stack_overflow {
        return;
    }

    let cpu = crate::arch::x86::smp::current_cpu_id() as usize;
    crate::task::scheduler::desktop_watch::enter(cpu, irq);
    // PCI MSI uses the CPU vector directly, not the legacy IRQ line number.
    if !crate::drivers::pci_msi::dispatch_msi(frame.int_no as u8) {
        // Dispatch to dynamically registered legacy/APIC IRQ handler.
        crate::arch::x86::irq::dispatch_irq(irq);
    }
    // A switched thread may have come back on another CPU.
    crate::task::scheduler::desktop_watch::leave(crate::arch::x86::smp::current_cpu_id() as usize);
    // A compute-bound pthread may never enter the kernel voluntarily. On
    // return from a userspace interrupt the EOI and handler are complete.
    // A kernel-mode interrupt must resume its interrupted continuation.
    if frame.cs & 3 == 3 {
        crate::syscall::handlers::deliver_linux_interrupted(frame);
        crate::task::scheduler::affinity::user_boundary();
        crate::task::scheduler::stop_retired_user_thread();
        crate::task::debug::after_interrupt(frame, false);
    }
}
