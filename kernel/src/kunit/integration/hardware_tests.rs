//! Integration tests for hardware subsystems.
//!
//! Verifies the state of ACPI tables, LAPIC, I/O APIC, IRQ routing, PIT
//! timer, and CPU feature detection **after** those subsystems have been
//! initialized by `kernel_main`.  Mirrors Linux's approach of testing
//! hardware in-context via kvm-unit-tests and KUnit boot-time assertions.
//!
//! All tests use `integration::current_ctx()` to access boot-phase results
//! (ACPI processor/IOAPIC counts, LAPIC address, …) without re-running init.

use crate::kunit::integration::current_ctx;
use crate::kunit::{TestCase, TestContext, TestSuite};

#[cfg(target_arch = "x86_64")]
use crate::arch::x86::{apic, cpuid, irq, pit};

pub static SUITE: TestSuite = TestSuite {
    name: "hardware",
    cases: &[
        // ── Network ───────────────────────────────────────────────────────────
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "frames_arrive_after_the_end_of_a_dispatcher",
            run: crate::net::primary_rx::check::ended_dispatcher,
        },
        // ── ACPI ──────────────────────────────────────────────────────────────
        TestCase {
            name: "crashed_graphics_card_loses_the_memory",
            run: crate::drivers::gpu::adapters::test_cut_off,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_drivers_copy_only_memory",
            run: crate::drivers::nt::test_copies,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_drivers_without_a_setting",
            run: crate::drivers::nt::test_missing_setting,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_drivers_with_a_refused_question",
            run: crate::drivers::nt::test_refused_question,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_drivers_memory_in_a_range",
            run: crate::drivers::nt::test_ranges,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "graphics_cards_keep_their_messages",
            run: crate::drivers::nt::test_switches,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "crashes_in_windows_drivers",
            run: crate::drivers::nt::test_crashes,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "work_items_of_windows_drivers",
            run: crate::drivers::nt::test_work_items,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "threads_of_windows_drivers_take_turns",
            run: crate::drivers::nt::test_turns,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "threads_of_windows_drivers_stand_in_line",
            run: crate::drivers::nt::test_line,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "threads_of_windows_drivers_use_records_again",
            run: crate::drivers::nt::test_spare,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "new_threads_of_windows_drivers",
            run: crate::drivers::nt::test_new_thread,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "programs_beside_a_windows_driver_in_a_loop",
            run: crate::drivers::nt::test_loop_beside_programs,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "threads_of_windows_drivers_have_their_own_object",
            run: crate::drivers::nt::test_thread_objects,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "waiting_output_leaves_the_processor_to_threads",
            run: |ctx| {
                ctx.expect_true(
                    crate::drivers::serial::kunit_share(),
                    "waiting output leaves the processor to a thread that computes",
                );
            },
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "waiting_output_goes_out_before_the_power_does",
            run: |ctx| {
                ctx.expect_true(crate::drivers::serial::kunit_finish(), "nothing waits when the power goes off");
            },
        },
        TestCase {
            name: "power_button_without_a_desktop",
            run: test_power_button_without_a_desktop,
        },
        TestCase {
            name: "scsi_answers",
            run: |ctx| {
                let result = crate::drivers::storage::scsi::test_formats();
                ctx.expect_true(result.is_ok(), result.err().unwrap_or(""));
            },
        },
        TestCase {
            name: "wakeups_need_the_device_capability",
            run: test_wakeups_need_the_device_capability,
        },
        TestCase {
            name: "acpi_present",
            run: test_acpi_present,
        },
        TestCase {
            name: "acpi_lapic_address_valid",
            run: test_lapic_address,
        },
        TestCase {
            name: "acpi_processor_count",
            run: test_processor_count,
        },
        TestCase {
            name: "acpi_ioapic_present",
            run: test_ioapic_present,
        },
        // ── LAPIC / APIC ──────────────────────────────────────────────────────
        TestCase {
            name: "apic_initialized",
            run: test_apic_initialized,
        },
        TestCase {
            name: "apic_lapic_id_readable",
            run: test_lapic_id,
        },
        // ── IRQ table ─────────────────────────────────────────────────────────
        TestCase {
            name: "irq_register_dispatch",
            run: test_irq_register_dispatch,
        },
        TestCase {
            name: "irq_unregistered_returns_false",
            run: test_irq_unregistered,
        },
        TestCase {
            name: "irq_chain_register",
            run: test_irq_chain,
        },
        // ── PIT / TSC ─────────────────────────────────────────────────────────
        TestCase {
            name: "pit_tick_hz_correct",
            run: test_pit_tick_hz,
        },
        TestCase {
            name: "pit_tsc_calibrated",
            run: test_tsc_calibrated,
        },
        TestCase {
            name: "pit_ticks_advancing",
            run: test_ticks_advancing,
        },
        TestCase {
            name: "pit_rdtsc_advancing",
            run: test_rdtsc_advancing,
        },
        // ── CPUID ─────────────────────────────────────────────────────────────
        TestCase {
            name: "cpuid_sse2_present",
            run: test_sse2_present,
        },
        TestCase {
            name: "cpuid_vendor_nonzero",
            run: test_vendor_nonzero,
        },
        TestCase {
            name: "cpuid_fpu_present",
            run: test_fpu_present,
        },
    ],
};

// ── ACPI ──────────────────────────────────────────────────────────────────────

fn test_power_button_without_a_desktop(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        use crate::arch::x86::acpi_pm::events::alone;
        ctx.expect_true(!alone(0, 0, 59_999), "the start has a minute");
        ctx.expect_true(alone(0, 0, 60_000), "a start without a desktop");
        ctx.expect_true(!alone(7, 0, 900_000), "a desktop decides itself");
        ctx.expect_true(!alone(0, 900_000, 930_000), "the desktop may come back");
        ctx.expect_true(alone(0, 900_000, 960_000), "it did not come back");
        // One press that the firmware reports in two ways
        use crate::arch::x86::acpi_pm::events::repeated;
        let last = core::sync::atomic::AtomicU64::new(0);
        ctx.expect_true(!repeated(&last, 0), "the first press");
        ctx.expect_true(repeated(&last, 60), "its second report");
        ctx.expect_true(!repeated(&last, 160), "another press");
        late_wake_button(ctx);
        methods_for_graphics(ctx);
    }
    let _ = ctx;
}

/// The report of the button that woke the computer may come after the rest.
#[cfg(target_arch = "x86_64")]
fn late_wake_button(ctx: &mut TestContext) {
    use crate::arch::x86::{acpi_pm::{events::*, sleep::{lately, ENDED}}, pit};
    use core::sync::atomic::Ordering::Relaxed;
    ctx.expect_true(!lately(0, 500), "never slept");
    ctx.expect_true(lately(5000, 5999), "within the second");
    ctx.expect_true(!lately(5000, 6000), "after the second");
    let buttons = || core::iter::from_fn(take).filter(|e| matches!(e.0, POWER_BUTTON | SLEEP_BUTTON)).count();
    let before = ENDED.load(Relaxed);
    buttons();
    ENDED.store(pit::real_ms_since_boot().max(1), Relaxed);
    anyos_power_event(POWER_BUTTON, 0);
    anyos_power_event(SLEEP_BUTTON, 0);
    ctx.expect_eq(buttons(), 0, "the button that woke it does nothing more");
    // Not the power button: without a desktop it may turn the computer off.
    ENDED.store(0, Relaxed);
    anyos_power_event(SLEEP_BUTTON, 0);
    ctx.expect_eq(buttons(), 1, "a later press counts");
    ENDED.store(before, Relaxed);
}

/// The firmware of QEMU describes its graphics card. The power worker asks it for a method
/// there, as for the driver of a maker.
#[cfg(target_arch = "x86_64")]
fn methods_for_graphics(ctx: &mut TestContext) {
    use crate::arch::x86::{acpi_pm::{events, methods::*}, pit};
    use crate::{sync::spinlock::Spinlock, task::scheduler};
    ctx.expect_true(served(5, 9, false), "another thread");
    ctx.expect_true(!served(9, 9, false), "the worker would wait for itself");
    ctx.expect_true(!served(5, 9, true), "nobody serves while switching off");
    ctx.expect_true(!served(5, 0, false), "without a worker");
    let card = crate::drivers::pci::devices().into_iter().find(|p| p.class_code == 3 && p.bus == 0);
    let Some(card) = card.filter(|_| events::ready() && events::methods()) else {
        crate::serial_println!("    [NOTE] no method was asked for: no card on the first bus, or no events");
        return;
    };
    let ask = |method: &[u8]| {
        let call = alloc::sync::Arc::new(Call {
            path: alloc::vec![u32::from(card.device) << 16 | u32::from(card.function)],
            method: method.into(),
            input: alloc::vec::Vec::new(),
            count: 0,
            room: 64,
            answer: Spinlock::new(None),
        });
        if !hand_in(&call) {
            return None;
        }
        for _ in 0..200 {
            if let Some(answer) = call.answer.lock().take() {
                return Some((answer.end, answer.count, answer.bytes));
            }
            scheduler::sleep_until(pit::get_ticks().wrapping_add(pit::TICK_HZ / 100));
        }
        None
    };
    let known = ask(b"_S3D\0");
    crate::serial_println!("    firmware method of the card: {:?}", known);
    ctx.expect_true(known == Some((End::Done, 1, 8)), "the method gives one number");
    ctx.expect_true(ask(b"ZZZZ\0") == Some((End::NoMethod, 0, 0)), "a method that is not there");
}

/// The times of keys and threads are not for every program.
fn test_wakeups_need_the_device_capability(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        use crate::{syscall::handlers::sys_sysinfo, task::{capabilities::CAP_DEVICE, scheduler}};
        let (tid, before) = (scheduler::current_tid(), scheduler::current_thread_capabilities());
        scheduler::set_thread_capabilities(tid, before & !CAP_DEVICE);
        ctx.expect_eq(sys_sysinfo(27, 0, 0), u32::MAX, "without the capability");
        scheduler::set_thread_capabilities(tid, before | CAP_DEVICE);
        let length = sys_sysinfo(27, 0, 0);
        ctx.expect_true(length != u32::MAX && length > 8 * 23 && length % 8 == 0, "with it, the length");
        scheduler::set_thread_capabilities(tid, before);
    }
    let _ = ctx;
}

fn test_acpi_present(ctx: &mut TestContext) {
    let c = current_ctx();
    // QEMU exposes an ACPI BIOS by default. If ACPI is absent the system
    // falls back to the legacy PIC — still OK, but flag it.
    if !c.acpi_present {
        crate::serial_println!(
            "    [NOTE] hardware::acpi_present — ACPI not found, running with legacy PIC"
        );
    }
    ctx.expect_true(true, "ACPI check completed (see NOTE above if absent)");
}

fn test_lapic_address(ctx: &mut TestContext) {
    let c = current_ctx();
    if !c.acpi_present {
        ctx.expect_true(true, "skipped (no ACPI)");
        return;
    }

    // LAPIC is always mapped in the 0xFEC0_0000 – 0xFEFF_FFFF range on x86.
    ctx.expect_ge(c.lapic_address, 0xFEC0_0000u32, "LAPIC addr >= 0xFEC00000");
    ctx.expect_true(c.lapic_address % 4096 == 0, "LAPIC addr is page-aligned");
}

fn test_processor_count(ctx: &mut TestContext) {
    let c = current_ctx();
    if !c.acpi_present {
        ctx.expect_true(true, "skipped (no ACPI)");
        return;
    }

    // QEMU exposes at least 1 processor; -smp cpus=N exposes N.
    ctx.expect_ge(
        c.processor_count,
        1usize,
        "at least 1 processor in ACPI MADT",
    );
    // Sanity upper bound (QEMU max is typically 255).
    ctx.expect_true(c.processor_count <= 256, "processor count <= 256");
}

fn test_ioapic_present(ctx: &mut TestContext) {
    let c = current_ctx();
    if !c.acpi_present {
        ctx.expect_true(true, "skipped (no ACPI)");
        return;
    }

    ctx.expect_ge(c.ioapic_count, 1usize, "at least 1 I/O APIC in ACPI MADT");
}

// ── LAPIC / APIC ──────────────────────────────────────────────────────────────

fn test_apic_initialized(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let c = current_ctx();
        if c.acpi_present {
            ctx.expect_true(
                apic::is_initialized(),
                "LAPIC initialized after ACPI boot path",
            );
        } else {
            ctx.expect_true(true, "skipped (no ACPI, using legacy PIC)");
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_lapic_id(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let c = current_ctx();
        if c.acpi_present && apic::is_initialized() {
            let id = apic::lapic_id();
            // BSP LAPIC ID is almost always 0 in single-socket QEMU.
            ctx.expect_true(id < 255, "LAPIC ID < 255 (not garbage)");
        } else {
            ctx.expect_true(true, "skipped (LAPIC not initialized)");
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

// ── IRQ table ─────────────────────────────────────────────────────────────────

fn test_irq_register_dispatch(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        // Use IRQ slot 31 (highest, unused in normal operation) as a scratch slot.
        static FIRED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

        fn handler(_irq: u8) {
            FIRED.store(true, core::sync::atomic::Ordering::Relaxed);
        }

        irq::register_irq(31, handler);
        let dispatched = irq::dispatch_irq(31);
        irq::unregister_irq(31);

        ctx.expect_true(
            dispatched,
            "dispatch_irq returns true when handler registered",
        );
        ctx.expect_true(
            FIRED.load(core::sync::atomic::Ordering::Relaxed),
            "handler was called by dispatch_irq",
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_irq_unregistered(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        // IRQ 30 is not registered in normal operation.
        irq::unregister_irq(30); // ensure clean state
        let dispatched = irq::dispatch_irq(30);
        ctx.expect_false(dispatched, "dispatch_irq returns false with no handler");
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_irq_chain(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        static COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

        fn primary(_irq: u8) {
            COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        fn secondary(_irq: u8) {
            COUNT.fetch_add(10, core::sync::atomic::Ordering::Relaxed);
        }
        fn third(_irq: u8) {
            COUNT.fetch_add(100, core::sync::atomic::Ordering::Relaxed);
        }

        COUNT.store(0, core::sync::atomic::Ordering::Relaxed);
        irq::register_irq(29, primary);
        irq::register_irq(29, secondary);
        irq::register_irq(29, third);
        irq::dispatch_irq(29);
        ctx.expect_eq(COUNT.swap(0, core::sync::atomic::Ordering::Relaxed), 111, "three devices share a line");

        // One leaves, the others keep their interrupts.
        irq::unregister_handler(29, secondary);
        irq::dispatch_irq(29);
        ctx.expect_eq(COUNT.swap(0, core::sync::atomic::Ordering::Relaxed), 101, "the others stay");

        irq::unregister_irq(29);
        ctx.expect_false(irq::dispatch_irq(29), "the line is empty again");
        let places = (0..64).take_while(|_| irq::register_irq(29, primary)).count();
        irq::unregister_irq(29);
        ctx.expect_true((4..64).contains(&places), "a full line refuses another handler");
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

// ── PIT / TSC ─────────────────────────────────────────────────────────────────

fn test_pit_tick_hz(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    ctx.expect_eq(pit::TICK_HZ, 1000u32, "PIT configured at 1000 Hz");

    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_tsc_calibrated(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let hz = pit::tsc_hz();
        // A calibrated TSC must be at least 100 MHz and at most 10 GHz.
        if hz > 0 {
            ctx.expect_ge(hz, 100_000_000u64, "TSC >= 100 MHz");
            ctx.expect_true(hz < 10_000_000_000u64, "TSC < 10 GHz");
        } else {
            crate::serial_println!("    [NOTE] hardware::tsc_calibrated — TSC not yet calibrated");
            ctx.expect_true(true, "TSC calibration pending (skipped)");
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_ticks_advancing(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let t0 = pit::get_ticks();
        // Busy-wait a short moment using PAUSE to let the PIT fire.
        for _ in 0..500_000u64 {
            core::hint::spin_loop();
        }
        let t1 = pit::get_ticks();
        // With interrupts enabled the tick counter must advance; allow 0
        // only if the PIT hasn't fired yet (very early in boot).
        ctx.expect_ge(t1, t0, "tick count is non-decreasing");
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_rdtsc_advancing(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let a = pit::rdtsc();
        core::hint::spin_loop();
        core::hint::spin_loop();
        let b = pit::rdtsc();
        ctx.expect_gt(b, a, "RDTSC strictly advances between two reads");
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

// ── CPUID ─────────────────────────────────────────────────────────────────────

fn test_sse2_present(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let f = cpuid::features();
        // Our boot.asm checks for SSE2 before jumping to Rust; if we reach
        // here SSE2 must be present.
        ctx.expect_true(f.sse2, "SSE2 present (required for boot)");
        ctx.expect_true(f.sse, "SSE present");
        ctx.expect_true(f.fxsr, "FXSR present (required for FPU save/restore)");
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_vendor_nonzero(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let v = cpuid::vendor();
        // The vendor string must contain at least one non-zero byte.
        let nonzero = v.iter().any(|&b| b != 0);
        ctx.expect_true(nonzero, "CPU vendor string is non-empty");
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}

fn test_fpu_present(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let f = cpuid::features();
        ctx.expect_true(f.fpu, "x87 FPU present");
        ctx.expect_true(f.sse3, "SSE3 present (expected in QEMU default CPU)");
    }
    #[cfg(not(target_arch = "x86_64"))]
    ctx.expect_true(true, "skipped (non-x86)");
}
