//! ARM64 SMP bring-up via PSCI (Power State Coordination Interface).
//!
//! Uses PSCI CPU_ON to start secondary processors on QEMU virt.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Maximum number of CPUs supported.
pub const MAX_CPUS: usize = 16;

/// Number of online CPUs (starts at 1 for BSP).
static ONLINE_CPUS: AtomicUsize = AtomicUsize::new(1);

/// Per-CPU kernel stack top pointers (SP_EL1 value for each CPU).
static KERNEL_STACKS: [AtomicU64; MAX_CPUS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_CPUS]
};

/// Set the kernel stack top for a CPU (called during task setup and AP init).
#[inline]
pub fn set_kernel_stack(cpu: usize, stack_top: u64) {
    if cpu < MAX_CPUS {
        KERNEL_STACKS[cpu].store(stack_top, Ordering::Relaxed);
    }
}

/// Get the kernel stack top for a CPU.
#[inline]
pub fn get_kernel_stack(cpu: usize) -> u64 {
    if cpu < MAX_CPUS {
        KERNEL_STACKS[cpu].load(Ordering::Relaxed)
    } else {
        0
    }
}

/// PSCI function IDs (SMCCC calling convention).
const PSCI_CPU_ON_64: u64 = 0xC400_0003;

/// Get the number of online CPUs.
#[inline]
pub fn cpu_count() -> usize {
    ONLINE_CPUS.load(Ordering::Relaxed)
}

/// Get the current CPU ID from MPIDR_EL1.
#[inline]
pub fn current_cpu_id() -> usize {
    let mpidr: u64;
    unsafe {
        core::arch::asm!("mrs {}, mpidr_el1", out(reg) mpidr, options(nomem, nostack));
    }
    super::psci::logical_cpu_id_from_mpidr(mpidr)
}

/// Initialize BSP SMP state.
pub fn init_bsp() {
    super::hwcap::include_cpu();
    super::id_registers::include_cpu();
    ONLINE_CPUS.store(1, Ordering::Relaxed);
    crate::serial_verbose_println!("[OK] SMP: BSP CPU {} online", current_cpu_id());
}

/// Start Application Processors using PSCI CPU_ON.
///
/// `num_cpus` is the total number of CPUs to bring up (including BSP).
/// They begin at `_ap_start` in `ap_startup.S`, whose address is physical.
pub fn start_aps(num_cpus: usize) {
    extern "C" {
        fn _ap_start();
    }

    let entry_addr = _ap_start as *const () as u64;
    let bsp_id = current_cpu_id();

    let bsp_mpidr: u64;
    unsafe {
        core::arch::asm!("mrs {}, mpidr_el1", out(reg) bsp_mpidr, options(nomem, nostack));
    }

    for cpu in 0..num_cpus {
        if cpu == bsp_id {
            continue;
        }

        let mut candidates = [
            super::psci::cpu_target_mpidr(cpu),
            (bsp_mpidr & !0xFF) | cpu as u64,
            cpu as u64,
            0x8000_0000 | cpu as u64,
        ];
        let mut result = -2i64;
        let mut used_target = candidates[0];
        let used_hvc = super::psci::prefers_hvc();

        'try_targets: for i in 0..candidates.len() {
            let target_mpidr = candidates[i];
            if candidates[..i].contains(&target_mpidr) {
                continue;
            }

            crate::serial_verbose_println!(
                "  Starting CPU {} (mpidr={:#x}, conduit={})...",
                cpu,
                target_mpidr,
                if super::psci::prefers_hvc() {
                    "hvc"
                } else {
                    "smc"
                },
            );

            let primary = if super::psci::prefers_hvc() {
                super::psci::call_hvc(PSCI_CPU_ON_64, target_mpidr, entry_addr, cpu as u64)
            } else {
                super::psci::call_smc(PSCI_CPU_ON_64, target_mpidr, entry_addr, cpu as u64)
            };
            result = primary;
            used_target = target_mpidr;
            if result == 0 {
                break 'try_targets;
            }
        }

        if result != 0 {
            crate::serial_println!("  CPU {} failed to start: PSCI error {}", cpu, result);
            break;
        }
        // The firmware only says that it lets the processor go. The numbers of
        // the processors must have no gap, so stop at the first that is lost.
        if !arrives(cpu + 1) {
            super::hwcap::missing_cpu();
            super::id_registers::missing_cpu();
            crate::serial_println!("  CPU {} was started but does not answer", cpu);
            break;
        }
        crate::serial_verbose_println!(
            "  CPU {} online (mpidr={:#x}, conduit={})",
            cpu,
            used_target,
            if used_hvc { "hvc" } else { "smc" },
        );
    }

    crate::serial_verbose_println!(
        "[OK] SMP: {} CPUs online",
        ONLINE_CPUS.load(Ordering::Relaxed)
    );
}

/// Wait up to one second until `count` processors are online.
fn arrives(count: usize) -> bool {
    let start = crate::arch::hal::timer_elapsed_100ns();
    while ONLINE_CPUS.load(Ordering::Acquire) < count {
        if crate::arch::hal::timer_elapsed_100ns().wrapping_sub(start) > 10_000_000 {
            return false;
        }
        core::hint::spin_loop();
    }
    true
}

/// Set up this processor as `kernel_main` does for the first one. Called by
/// ap_startup.S on a temporary stack.
#[no_mangle]
pub extern "C" fn arm64_ap_init(cpu_id: usize) -> ! {
    super::exceptions::init();
    super::gic::init_cpu(cpu_id);
    super::generic_timer::init();
    super::syscall::init_cpu(cpu_id);

    crate::task::scheduler::register_ap_idle(cpu_id);
    let stack = crate::task::scheduler::idle_stack_top(cpu_id);
    assert!(stack != 0, "missing AP idle stack");
    // SAFETY: the stack belongs to the idle thread of this processor, and
    // nothing on the temporary stack is needed any more.
    unsafe {
        core::arch::asm!(
            "mov sp, {stack}",
            "mov x29, xzr",
            "mov x30, xzr",
            "b {idle}",
            stack = in(reg) stack,
            idle = sym idle,
            options(noreturn),
        )
    }
}

/// From now on the scheduler may give threads to this processor.
extern "C" fn idle() -> ! {
    super::hwcap::include_cpu();
    super::id_registers::include_cpu();
    ONLINE_CPUS.fetch_add(1, Ordering::Release);
    crate::arch::hal::enable_interrupts();
    crate::task::scheduler::idle_thread_entry();
    unreachable!()
}
