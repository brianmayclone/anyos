//! ARM64 exception handling — VBAR_EL1 setup and exception dispatch.
//!
//! The exception vector table is defined in `asm_arm64/exceptions.S`.
//! This module provides the Rust-side dispatch functions called from assembly.

use core::sync::atomic::{AtomicU64, Ordering};

/// Saved register frame built by `exceptions.S` on entry from an exception.
#[repr(C)]
pub struct ExceptionFrame {
    pub x: [u64; 31],
    pub sp_el0: u64,
    pub elr_el1: u64,
    pub spsr_el1: u64,
    pub tpidr_el0: u64,
    /// ESR_EL1 of a synchronous exception, zero for an interrupt
    pub syndrome: u64,
}

impl ExceptionFrame {
    /// Whether these are registers of a program and not of the kernel.
    pub fn of_program(&self) -> bool {
        self.spsr_el1 & SPSR_MODE == 0 && self.elr_el1 != 0 && self.elr_el1 >> 48 == 0
    }

    /// Whether the program came in by a system call.
    pub fn in_call(&self) -> bool {
        self.syndrome >> 26 == EC_SVC_AARCH64 as u64
    }
}

/// Exception Syndrome Register (ESR_EL1) exception class values.
pub const EC_SVC_AARCH64: u32 = 0x15; // SVC in AArch64 state
pub const EC_DATA_ABORT_LOWER: u32 = 0x24; // Data abort from EL0
pub const EC_DATA_ABORT_SAME: u32 = 0x25; // Data abort from EL1
pub const EC_INST_ABORT_LOWER: u32 = 0x20; // Instruction abort from EL0
pub const EC_INST_ABORT_SAME: u32 = 0x21; // Instruction abort from EL1
pub const EC_FP_TRAP: u32 = 0x07; // FP/SIMD trap (CPACR_EL1)
pub const EC_BREAKPOINT_LOWER: u32 = 0x30; // Breakpoint from EL0
pub const EC_SS_LOWER: u32 = 0x32; // Software Step from EL0

/// Mode in SPSR_EL1, 0 for programs.
const SPSR_MODE: u64 = 0xF;

/// IRQ handler function pointer table (indexed by interrupt ID).
static mut IRQ_HANDLERS: [Option<fn()>; 1024] = [None; 1024];

/// Fault counter for diagnostics.
static FAULT_COUNT: AtomicU64 = AtomicU64::new(0);
static ACTIVE_USER_FRAME: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

/// Initialize the exception vector table.
///
/// Sets VBAR_EL1 to point to the exception vector table defined in exceptions.S.
pub fn init() {
    extern "C" {
        static _exception_vector_table: u8;
    }
    unsafe {
        let vbar = &_exception_vector_table as *const u8 as u64;
        core::arch::asm!(
            "msr vbar_el1, {}",
            "isb",
            in(reg) vbar,
            options(nostack),
        );
    }
    crate::serial_verbose_println!("[OK] VBAR_EL1 set (exception vector table installed)");
}

/// Register an IRQ handler for a specific interrupt ID.
pub fn register_irq(irq: u32, handler: fn()) {
    if (irq as usize) < 1024 {
        unsafe {
            IRQ_HANDLERS[irq as usize] = Some(handler);
        }
    }
}

/// IRQ dispatch — called from exceptions.S for IRQ exceptions.
///
/// Acknowledges the interrupt via GIC, dispatches to the registered handler,
/// then sends EOI.
/// Counter for diagnostic: only print first IRQ to avoid flooding serial.
static IRQ_DIAG_COUNT: AtomicU64 = AtomicU64::new(0);

#[no_mangle]
pub extern "C" fn arm64_irq_handler() {
    dispatch_irq(false);
}

fn dispatch_irq(from_user: bool) {
    crate::task::scheduler::record_timer_origin(from_user);
    let intid = super::gic::acknowledge();
    let count = IRQ_DIAG_COUNT.fetch_add(1, Ordering::Relaxed);
    if count < 3 {
        crate::serial_verbose_println!("  [IRQ] intid={} count={}", intid, count);
    }
    // PCI callbacks drain device status before deactivating a level IRQ.
    // LPIs use full-width INTIDs and never index the legacy handler table.
    if intid >= 8192 || (32..1020).contains(&intid) {
        let handled = super::gic::dispatch_pci(intid);
        if handled || intid >= 8192 {
            unsafe { core::arch::asm!("dsb sy", options(nostack)); }
            super::gic::eoi(intid);
            return;
        }
    }
    if intid < 1020 {
        // Not spurious
        // EOI FIRST: the handler may context-switch (schedule_tick), which would
        // never return here. Without early EOI the interrupt stays active and
        // blocks all further interrupts of equal/lower priority.
        super::gic::eoi(intid);
        let handler = unsafe { IRQ_HANDLERS[intid as usize] };
        if let Some(h) = handler {
            h();
        } else if count < 3 {
            crate::serial_verbose_println!("  [IRQ] no handler for intid={}", intid);
        }
    } else if count < 3 {
        crate::serial_verbose_println!("  [IRQ] spurious intid={}", intid);
    }
}

#[no_mangle]
pub extern "C" fn arm64_set_active_user_frame(frame: *mut ExceptionFrame) {
    let cpu = crate::arch::hal::cpu_id();
    if cpu < ACTIVE_USER_FRAME.len() {
        ACTIVE_USER_FRAME[cpu].store(frame as u64, Ordering::Relaxed);
    }
}

#[no_mangle]
pub extern "C" fn arm64_user_exception_enter() {
    crate::task::scheduler::save_live_user_fpu_on_exception_entry();
}

/// Last step of every way back to a program. The kernel holds nothing for the
/// thread any more, so it can move to another processor or end here.
#[no_mangle]
pub extern "C" fn arm64_user_exception_exit() {
    crate::task::scheduler::affinity::user_boundary();
    crate::task::scheduler::stop_retired_user_thread();
    crate::task::scheduler::prepare_user_fpu_return();
}

/// Interrupt of a program. Its registers are in the frame on the stack of its
/// thread, so the thread can be switched like one inside the kernel.
#[no_mangle]
pub extern "C" fn arm64_user_irq_handler(frame: &mut ExceptionFrame) {
    dispatch_irq(true);
    crate::syscall::handlers::after_interrupt(frame);
}

/// A signal of a Linux program or an exception of a Windows program.
fn program_handles(frame: &mut ExceptionFrame, esr: u64, far: u64) -> bool {
    crate::syscall::handlers::after_fault(frame, esr, far)
        || crate::syscall::windows::faults::deliver(frame, esr, far)
}

/// The address of a failed access without the mark that a program may keep in
/// the top byte. Page tables, handlers and debuggers know it without.
pub(crate) fn without_mark(far: u64) -> u64 {
    if far & 1 << 55 == 0 { far & (1 << 56) - 1 } else { far }
}

/// Synchronous exception dispatch — called from exceptions.S.
///
/// Reads ESR_EL1 to determine the exception class and dispatches accordingly.
#[no_mangle]
pub extern "C" fn arm64_sync_handler(esr: u64, far: u64, elr: u64, frame: &mut ExceptionFrame) {
    let ec = ((esr >> 26) & 0x3F) as u32;
    let iss = (esr & 0x01FF_FFFF) as u32;
    let far = without_mark(far);
    let abort = matches!(ec, EC_DATA_ABORT_LOWER | EC_INST_ABORT_LOWER);
    let of_program = frame.spsr_el1 & SPSR_MODE == 0;
    // Aborts may only need a page and come to this below.
    if of_program && !abort
        && (super::id_registers::answer(frame, esr) || program_handles(frame, esr, far))
    {
        return;
    }

    match ec {
        EC_SVC_AARCH64 => {
            // Syscall — handled by syscall.rs
            // The immediate value (imm16) is in ISS bits [15:0]
            // Actual dispatch happens in exceptions.S before calling here
        }
        EC_DATA_ABORT_LOWER | EC_DATA_ABORT_SAME => {
            FAULT_COUNT.fetch_add(1, Ordering::Relaxed);
            // ISS bits [5:0] = DFSC (Data Fault Status Code)
            // ISS bit  [6]   = WnR (1 = write fault, 0 = read fault)
            // ISS bit  [9]   = EA  (External abort)
            let dfsc = iss & 0x3F;
            let write_fault = (iss >> 6) & 1 != 0;
            let fault_type = match dfsc & 0x3C {
                0x04 => "translation fault",
                0x08 => "access flag fault",
                0x0C => "permission fault",
                0x10 => "synchronous external abort",
                0x20 => "alignment fault",
                _ => "unknown",
            };
            if super::faults::resolve(frame, esr, far) {
                return;
            }
            if of_program && program_handles(frame, esr, far) {
                return;
            }
            crate::serial_verbose_println!(
                "DATA ABORT ({}{}): FAR={:#018x} ELR={:#018x} ESR={:#018x}",
                if write_fault { "write " } else { "read " },
                fault_type,
                far,
                elr,
                esr,
            );
            handle_fault(ec, far, elr);
        }
        EC_INST_ABORT_LOWER | EC_INST_ABORT_SAME => {
            FAULT_COUNT.fetch_add(1, Ordering::Relaxed);
            // ISS bits [5:0] = IFSC (Instruction Fault Status Code)
            let ifsc = iss & 0x3F;
            let fault_type = match ifsc & 0x3C {
                0x04 => "translation fault",
                0x08 => "access flag fault",
                0x0C => "permission fault",
                0x10 => "synchronous external abort",
                _ => "unknown",
            };
            if super::faults::resolve(frame, esr, far) {
                return;
            }
            if of_program && program_handles(frame, esr, far) {
                return;
            }
            crate::serial_verbose_println!(
                "INSTRUCTION ABORT ({}): FAR={:#018x} ELR={:#018x} ESR={:#018x}",
                fault_type,
                far,
                elr,
                esr,
            );
            handle_fault(ec, far, elr);
        }
        EC_FP_TRAP => {
            // FP/SIMD trap — lazy FPU restore
            crate::task::scheduler::handle_device_not_available();
        }
        EC_BREAKPOINT_LOWER => {
            crate::serial_verbose_println!("BREAKPOINT at ELR={:#018x} — killing thread", elr);
            // No debugger attached; kill the user thread (SIGTRAP = 5)
            if !crate::task::scheduler::try_exit_current(5) {
                crate::task::scheduler::fault_kill_and_idle(5);
            }
        }
        EC_SS_LOWER => {
            // Single-step from user space: no debugger, just resume (clear MDSCR SS bit)
            // For now, kill the thread to avoid an infinite loop.
            crate::serial_verbose_println!("SINGLE STEP at ELR={:#018x} — killing thread", elr);
            if !crate::task::scheduler::try_exit_current(5) {
                crate::task::scheduler::fault_kill_and_idle(5);
            }
        }
        _ => {
            crate::serial_verbose_println!(
                "UNHANDLED EXCEPTION: EC={:#04x} ISS={:#010x} FAR={:#018x} ELR={:#018x}",
                ec,
                iss,
                far,
                elr,
            );
            handle_fault(ec, far, elr);
        }
    }
}

/// Handle a fatal fault — kill the current thread or panic.
fn handle_fault(ec: u32, far: u64, elr: u64) {
    // If the current CPU is running a user thread, never let a synchronous
    // user exception take the whole kernel down. ARM64 can report some
    // user-space failures (for example unknown/illegal state) with EC values
    // outside the simple data/instruction abort cases.
    let is_user = ec == EC_DATA_ABORT_LOWER
        || ec == EC_INST_ABORT_LOWER
        || crate::task::scheduler::is_current_thread_user();
    if is_user {
        let cpu = crate::arch::hal::cpu_id();
        if ec == 0x00 && cpu < ACTIVE_USER_FRAME.len() {
            let frame_ptr = ACTIVE_USER_FRAME[cpu].load(Ordering::Relaxed) as *const ExceptionFrame;
            if !frame_ptr.is_null() {
                let frame = unsafe { &*frame_ptr };
                crate::serial_verbose_println!(
                    "  User frame: x0={:#018x} x1={:#018x} x19={:#018x} x20={:#018x} x21={:#018x} x22={:#018x}",
                    frame.x[0], frame.x[1], frame.x[19], frame.x[20], frame.x[21], frame.x[22],
                );
                crate::serial_verbose_println!(
                    "              x23={:#018x} x24={:#018x} x25={:#018x} x26={:#018x} sp_el0={:#018x} spsr={:#018x}",
                    frame.x[23], frame.x[24], frame.x[25], frame.x[26], frame.sp_el0, frame.spsr_el1,
                );
                crate::serial_verbose_println!(
                    "              x27={:#018x} x28={:#018x} x29={:#018x} x30={:#018x} x8={:#018x} elr={:#018x}",
                    frame.x[27], frame.x[28], frame.x[29], frame.x[30], frame.x[8], frame.elr_el1,
                );
            }
        }
        let tid = crate::task::scheduler::current_tid();
        let last_sc = crate::task::scheduler::get_last_syscall(cpu);
        let sc_name = crate::syscall::table::syscall_name(last_sc);
        let name_raw = crate::task::scheduler::current_thread_name();
        let name_len = name_raw
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(name_raw.len());
        let name = core::str::from_utf8(&name_raw[..name_len]).unwrap_or("?");
        crate::serial_verbose_println!("  LastSC: {} ({})", last_sc, sc_name,);
        crate::serial_verbose_println!(
            "  Killing user thread due to fault (CPU={} TID={} '{}' EC={:#04x}, FAR={:#018x}, ELR={:#018x})",
            cpu, tid, name, ec, far, elr,
        );
        if !crate::task::scheduler::try_exit_current(139) {
            crate::task::scheduler::fault_kill_and_idle(139);
        }
    } else {
        // Kernel fault — this is fatal
        panic!(
            "Kernel fault: EC={:#04x} FAR={:#018x} ELR={:#018x}",
            ec, far, elr,
        );
    }
}

/// Get the total fault count (for diagnostics).
pub fn fault_count() -> u64 {
    FAULT_COUNT.load(Ordering::Relaxed)
}
