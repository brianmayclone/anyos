//! CPU exceptions and the int 0x80 entry from the x86 ISR stubs.
//! Validate the frame before dispatch, then route vector 14 to the page
//! fault handler and share crash reporting with the other interrupt paths.

use super::crash::{
    dump_iretq_frame, dump_user_bytes, dump_user_qwords, last_syscall_diag,
    try_kill_faulting_thread, uart_put_dec, uart_put_hex, uart_put_u64_ascii_le, uart_putc, uart_puts,
};
use super::{page_fault, InterruptFrame, SAVED_FAULT_DS, SAVED_FAULT_ES};

/// High-level CPU exception handler called from assembly ISR stubs.
///
/// Handles division-by-zero, invalid opcode, double fault, GPF, and page
/// faults. For user-mode faults the offending thread is terminated; for
/// kernel faults panic mode is entered (halts other CPUs) and this CPU halts.
#[no_mangle]
pub extern "C" fn isr_handler(frame: &mut InterruptFrame) {
    // CRITICAL: Detect corrupt RSP before doing ANYTHING that uses the stack.
    // If TSS.RSP0 was 0/corrupt, `frame` points to near-zero addresses and
    // ANY function call or serial_println! will loop forever with IF=0.
    // Check the frame pointer itself — it must be in kernel higher-half.
    let frame_addr = frame as *const InterruptFrame as u64;
    if !crate::memory::stacks::plausible(frame_addr) || frame_addr > 0xFFFF_FFFF_F000_0000 {
        // Stack is garbage — print via lock-free direct UART and halt.
        // DO NOT call any Rust functions (they need a valid stack).
        unsafe {
            use crate::arch::x86::port::{inb, outb};
            let msg = b"\r\n!!! FATAL: ISR entered with corrupt RSP frame=";
            for &c in msg {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            // Print frame address in hex
            let mut n = frame_addr;
            let mut buf = [0u8; 16];
            let mut i = 0usize;
            loop {
                let d = (n & 0xF) as u8;
                buf[i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
                n >>= 4;
                i += 1;
                if n == 0 || i >= 16 {
                    break;
                }
            }
            let prefix = b"0x";
            for &c in prefix {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            while i > 0 {
                i -= 1;
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, buf[i]);
            }
            let msg2 = b" - halting CPU\r\n";
            for &c in msg2 {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            // Print TSS.RSP0 for this CPU
            let rsp0 = crate::arch::x86::tss::get_kernel_stack_for_cpu(0);
            let msg3 = b"  TSS.RSP0=";
            for &c in msg3 {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            n = rsp0;
            i = 0;
            loop {
                let d = (n & 0xF) as u8;
                buf[i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
                n >>= 4;
                i += 1;
                if n == 0 || i >= 16 {
                    break;
                }
            }
            for &c in prefix {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            while i > 0 {
                i -= 1;
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, buf[i]);
            }
            let nl = b"\r\n";
            for &c in nl {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            // Halt this CPU cleanly — let other CPUs continue
            loop {
                core::arch::asm!("cli; hlt");
            }
        }
    }

    if frame.int_no == 128 {
        crate::syscall::linux::i386::interrupt(frame);
        return;
    }

    // Garbled frame detection: CS must be a valid segment selector.
    // If CS contains a kernel heap address instead of 0x08/0x1B/0x2B, the
    // exception frame was pushed to wrong memory (stale TSS.RSP0 pointing
    // to freed/reused stack) or adjacent heap was corrupted by stack overflow.
    let cs_valid = matches!(frame.cs, 0x08 | 0x1B | 0x2B);
    if !cs_valid {
        let cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
        let tss_rsp0 = crate::arch::x86::tss::get_kernel_stack_for_cpu(cpu_id);
        let percpu_krsp = crate::arch::x86::syscall_msr::get_kernel_rsp(cpu_id);
        let (stack_bottom, stack_top) = crate::task::scheduler::get_stack_bounds(cpu_id);
        let tid = crate::task::scheduler::debug_current_tid();
        uart_puts(b"\n!!! GARBLED InterruptFrame detected!\n");
        uart_puts(b"  CS=");
        uart_put_hex(frame.cs);
        uart_puts(b" SS=");
        uart_put_hex(frame.ss);
        uart_puts(b" RIP=");
        uart_put_hex(frame.rip);
        uart_puts(b" int=");
        uart_put_dec(frame.int_no as u32);
        uart_putc(b'\n');
        uart_puts(b"  frame_addr=");
        uart_put_hex(frame as *const InterruptFrame as u64);
        uart_puts(b" TSS.RSP0=");
        uart_put_hex(tss_rsp0);
        uart_puts(b" PERCPU.krsp=");
        uart_put_hex(percpu_krsp);
        uart_putc(b'\n');
        uart_puts(b"  stack=[");
        uart_put_hex(stack_bottom);
        uart_puts(b"..");
        uart_put_hex(stack_top);
        uart_puts(b"] cpu=");
        uart_put_dec(cpu_id as u32);
        uart_puts(b" tid=");
        uart_put_dec(tid);
        uart_putc(b'\n');
        // Check if frame is inside or outside expected stack bounds
        let frame_u64 = frame as *const InterruptFrame as u64;
        if stack_bottom != 0 && (frame_u64 < stack_bottom || frame_u64 > stack_top) {
            uart_puts(b"  >>> Frame is OUTSIDE kernel stack bounds!\n");
        }
        // Check if TSS.RSP0 is inside expected stack bounds
        if stack_bottom != 0 && (tss_rsp0 < stack_bottom || tss_rsp0 > stack_top) {
            uart_puts(b"  >>> TSS.RSP0 is OUTSIDE kernel stack bounds!\n");
        }
        // Check stack canary for current thread
        if crate::memory::stacks::plausible(stack_bottom) {
            let canary = unsafe { *(stack_bottom as *const u64) };
            if canary != crate::task::thread::STACK_CANARY {
                uart_puts(b"  >>> STACK CANARY DEAD! canary=");
                uart_put_hex(canary);
                uart_puts(b" expected=");
                uart_put_hex(crate::task::thread::STACK_CANARY);
                uart_putc(b'\n');
            }
        }
        // Try to kill the faulting thread via the existing recovery path
        // (uses debug_is_current_user which doesn't depend on frame.cs)
    }

    #[cfg(not(test))]
    if crate::arch::x86::power::msr::recover(frame.int_no, frame.cs, frame.err_code, &mut frame.rip) {
        return;
    }
    let is_user_mode = frame.cs & 3 != 0;
    // Division, breakpoint after a fast fail, invalid opcode, protection and
    // page faults of a Windows driver stop that driver, not the system.
    #[cfg(not(test))]
    if !is_user_mode && matches!(frame.int_no, 0 | 3 | 6 | 12 | 13 | 14 | 17 | 19) {
        let (vector, error) = (frame.int_no, frame.err_code);
        // Once, with interrupts off: another thread may have a page fault while this one waits.
        let address: u64;
        unsafe { core::arch::asm!("mov {}, cr2", out(reg) address, options(nomem, nostack, preserves_flags)) };
        #[cfg(feature = "display-disguise-intel-test")]
        if let Some(read) = (vector == 13).then(|| crate::drivers::nt::missing_register(frame.rip, frame.rcx)).flatten() {
            if read {
                (frame.rax, frame.rdx) = (0x2a2a_2a2a, 0);
            }
            frame.rip += 2;
            return;
        }
        // A page of the heap that nobody has used yet is no mistake of a driver. It is not
        // present (1) then, and no reserved bit is set (8).
        if vector == 14 && error & 9 == 0 && crate::memory::virtual_mem::handle_heap_demand_page(address) {
            return;
        }
        if vector == 14 && crate::drivers::nt::brings(frame.rip, address, error, frame.rflags) {
            return;
        }
        let cx = frame.rcx; // gets another value
        let told = crate::drivers::nt::intercept(frame, address);
        if told == Some(true) {
            // An empty or small number among them tells which value was missing.
            crate::serial_println!(
                "NT driver:   ax {:#x} bx {:#x} cx {:#x} dx {:#x} si {:#x} di {:#x} bp {:#x}",
                frame.rax, frame.rbx, cx, frame.rdx, frame.rsi, frame.rdi, frame.rbp
            );
            crate::serial_println!(
                "NT driver:   r8 {:#x} r9 {:#x} r10 {:#x} r11 {:#x} r12 {:#x} r13 {:#x} r14 {:#x} r15 {:#x}",
                frame.r8, frame.r9, frame.r10, frame.r11, frame.r12, frame.r13, frame.r14, frame.r15
            );
        }
        if told.is_some() {
            return;
        }
    }
    match frame.int_no {
        0 => {
            let dbg_tid = crate::task::scheduler::debug_current_tid();
            if is_user_mode {
                if crate::syscall::windows::faults::deliver(frame, 0, 0) {
                    return;
                }
                crate::serial_println!(
                    "EXCEPTION: Division by zero at RIP={:#018x} CS={:#x} (TID={})",
                    frame.rip,
                    frame.cs,
                    dbg_tid
                );
                crate::serial_println!("  User process fault — terminating thread");
                crate::task::crash_info::store_crash(dbg_tid, 136, frame);
                if try_kill_faulting_thread(136, frame) {
                    return;
                }
            }
            if try_kill_faulting_thread(136, frame) {
                return;
            }
            // Fatal kernel fault — enter panic mode to halt other CPUs
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "Division by Zero (#DE)");
            crate::serial_println!(
                "EXCEPTION: Division by zero at RIP={:#018x} CS={:#x} (TID={})",
                frame.rip,
                frame.cs,
                dbg_tid
            );
            crate::serial_println!(
                "  RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}",
                frame.rax,
                frame.rbx,
                frame.rcx,
                frame.rdx
            );
            crate::serial_println!(
                "  RSI={:#018x} RDI={:#018x} RBP={:#018x} RSP={:#018x}",
                frame.rsi,
                frame.rdi,
                frame.rbp,
                frame.rsp
            );
            crate::serial_println!("  FATAL: unrecoverable kernel fault — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        1 => {
            // #DB. The stub returns by itself to the kernel, so this is a program.
            let status = crate::task::debug::watch::take_status();
            const WATCHED: u64 = 0xF;
            const STEP: u64 = 1 << 14;
            if status & WATCHED != 0 && (crate::task::debug::watched(frame, status) || status & STEP == 0) {
                return;
            }
            if is_user_mode {
                if crate::task::debug::stepped(frame) || crate::syscall::windows::faults::deliver(frame, 1, 0)
                    || crate::syscall::handlers::deliver_linux_step(frame)
                {
                    return;
                }
                if try_kill_faulting_thread(129, frame) {
                    return;
                }
                return;
            }
            return;
        }
        3 => {
            // #BP Breakpoint (INT3) — check for a debugger
            if is_user_mode {
                if crate::task::debug::breakpoint(frame)
                    || crate::syscall::windows::faults::deliver(frame, 3, 0)
                    || crate::syscall::handlers::deliver_linux_breakpoint(frame)
                {
                    return;
                }
                // Nobody wants it — kill the thread (unexpected INT3)
                let dbg_tid = crate::task::scheduler::debug_current_tid();
                crate::serial_println!(
                    "EXCEPTION: Breakpoint (INT3) at RIP={:#018x} (TID={})",
                    frame.rip,
                    dbg_tid
                );
                if try_kill_faulting_thread(133, frame) {
                    return;
                }
                return;
            }
            // Kernel breakpoint — ignore (shouldn't normally happen)
            return;
        }
        6 => {
            let dbg_tid = crate::task::scheduler::debug_current_tid();
            if is_user_mode {
                #[cfg(not(test))]
                if super::super::threednow::emulate(frame) {
                    return;
                }
                let rip = frame.rip;
                if crate::task::debug::fault(frame, rip) {
                    return;
                }
                if crate::syscall::windows::faults::deliver(frame, 6, 0) || crate::syscall::handlers::deliver_linux_invalid_opcode(frame) {
                    return;
                }
                crate::serial_println!(
                    "EXCEPTION: Invalid opcode at RIP={:#018x} CS={:#x} (TID={})",
                    frame.rip,
                    frame.cs,
                    dbg_tid
                );
                crate::serial_println!("  User RSP={:#018x}", frame.rsp);
                crate::serial_println!("  User process fault — terminating thread");
                crate::task::crash_info::store_crash(dbg_tid, 132, frame);
                if try_kill_faulting_thread(132, frame) {
                    return;
                }
            }
            if try_kill_faulting_thread(132, frame) {
                return;
            }
            // Fatal kernel fault — enter panic mode to halt other CPUs
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "Invalid Opcode (#UD)");
            crate::serial_println!(
                "EXCEPTION: Invalid opcode at RIP={:#018x} CS={:#x} (debug_tid={})",
                frame.rip,
                frame.cs,
                dbg_tid
            );
            crate::serial_println!(
                "  RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}",
                frame.rax,
                frame.rbx,
                frame.rcx,
                frame.rdx
            );
            crate::serial_println!(
                "  RSI={:#018x} RDI={:#018x} RBP={:#018x} RSP={:#018x}",
                frame.rsi,
                frame.rdi,
                frame.rbp,
                frame.rsp
            );
            crate::serial_println!(
                "  R8={:#018x}  R9={:#018x}  R10={:#018x} R11={:#018x}",
                frame.r8,
                frame.r9,
                frame.r10,
                frame.r11
            );
            crate::serial_println!(
                "  R12={:#018x} R13={:#018x} R14={:#018x} R15={:#018x}",
                frame.r12,
                frame.r13,
                frame.r14,
                frame.r15
            );
            // Last syscall diagnostics
            {
                let crash_cpu = crate::arch::x86::smp::current_cpu_id() as usize;
                let (last_sc, last_abi, last_name) = last_syscall_diag(crash_cpu);
                crate::serial_println!("  LastSC={}:{} ({})", last_abi, last_sc, last_name);
            }
            // Stack location diagnostics
            {
                let frame_addr = frame as *const InterruptFrame as u64;
                let cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
                let (stack_bottom, stack_top) = crate::task::scheduler::get_stack_bounds(cpu_id);
                crate::serial_println!("  Frame addr={:#018x} CPU={}", frame_addr, cpu_id);
                crate::serial_println!(
                    "  Expected stack=[{:#018x}..{:#018x}]",
                    stack_bottom,
                    stack_top
                );
                if stack_bottom != 0 && (frame_addr < stack_bottom || frame_addr > stack_top) {
                    crate::serial_println!("  CRITICAL: Frame is OUTSIDE kernel stack bounds!");
                }
            }
            // Dump stack (only if RSP is aligned and in kernel range)
            if crate::memory::stacks::plausible(frame.rsp)
                && frame.rsp < 0xFFFF_FFFF_F000_0000
                && frame.rsp & 7 == 0
            {
                let stack_ptr = frame.rsp as *const u64;
                crate::serial_println!("  Stack dump (from RSP):");
                for i in 0..16 {
                    let val = unsafe { stack_ptr.add(i as usize).read_volatile() };
                    crate::serial_println!("    [RSP+{:#04x}] = {:#018x}", i * 8, val);
                }
            }
            // Walk RBP chain for stack trace
            crate::serial_println!("  RBP chain:");
            let mut bp = frame.rbp;
            for _ in 0..8 {
                if !crate::memory::stacks::plausible(bp) || bp > 0xFFFF_FFFF_D100_0000 {
                    break;
                }
                if bp & 7 != 0 {
                    break;
                } // Misaligned — corrupt frame pointer
                let ret_addr = unsafe { *((bp + 8) as *const u64) };
                let prev_bp = unsafe { *(bp as *const u64) };
                crate::serial_println!("    RBP={:#018x} RET={:#018x}", bp, ret_addr);
                bp = prev_bp;
            }
            crate::serial_println!("  FATAL: unrecoverable kernel fault — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        7 => {
            // #NM — Device Not Available (CR0.TS set)
            // Lazy FPU switching: user thread touched FPU/SSE, restore its state
            if is_user_mode {
                crate::task::scheduler::handle_device_not_available();
                return; // Retry the faulting FPU/SSE instruction
            }
            #[cfg(not(test))]
            if crate::drivers::nt::uses_fpu(frame.rip) || crate::drivers::module::contains(frame.rip) {
                crate::task::scheduler::handle_device_not_available();
                return;
            }
            // Kernel never uses FPU (soft-float) — #NM in kernel is a bug
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "Device Not Available (#NM)");
            crate::serial_println!(
                "EXCEPTION: #NM Device Not Available at RIP={:#018x} CS={:#x}",
                frame.rip,
                frame.cs
            );
            crate::serial_println!("  FATAL: unexpected #NM in kernel — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        8 => {
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "Double Fault (#DF)");
            let cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
            let tss_rsp0 = crate::arch::x86::tss::get_kernel_stack_for_cpu(cpu_id);
            let percpu_krsp = crate::arch::x86::syscall_msr::get_kernel_rsp(cpu_id);
            crate::serial_println!(
                "EXCEPTION: Double fault! CPU={} TSS.RSP0={:#018x} PERCPU.krsp={:#018x}",
                cpu_id,
                tss_rsp0,
                percpu_krsp,
            );
            crate::serial_println!(
                "  frame.RSP={:#018x} frame.RIP={:#018x} frame.CS={:#06x}",
                frame.rsp,
                frame.rip,
                frame.cs,
            );
            crate::serial_println!("  FATAL: unrecoverable — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        12 => {
            let tid = crate::task::scheduler::debug_current_tid();
            if is_user_mode {
                let (saved_ds, saved_es) = unsafe { (SAVED_FAULT_DS, SAVED_FAULT_ES) };
                crate::serial_println!(
                    "EXCEPTION: Stack-Segment Fault (#SS) err={:#x} RIP={:#018x} CS={:#x} TID={}",
                    frame.err_code,
                    frame.rip,
                    frame.cs,
                    tid
                );
                crate::serial_println!(
                    "  RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}",
                    frame.rax,
                    frame.rbx,
                    frame.rcx,
                    frame.rdx
                );
                crate::serial_println!(
                    "  RSI={:#018x} RDI={:#018x} RBP={:#018x} RSP={:#018x}",
                    frame.rsi,
                    frame.rdi,
                    frame.rbp,
                    frame.rsp
                );
                crate::serial_println!(
                    "  R8={:#018x} R9={:#018x} R10={:#018x} R11={:#018x}",
                    frame.r8,
                    frame.r9,
                    frame.r10,
                    frame.r11
                );
                crate::serial_println!(
                    "  R12={:#018x} R13={:#018x} R14={:#018x} R15={:#018x}",
                    frame.r12,
                    frame.r13,
                    frame.r14,
                    frame.r15
                );
                crate::serial_println!(
                    "  User SS={:#x} DS={:#06x} ES={:#06x}",
                    frame.ss,
                    saved_ds,
                    saved_es
                );
                uart_put_u64_ascii_le(b"  RBP bytes(le)=", frame.rbp);
                dump_user_bytes(b"  RIP bytes", frame.rip, 16);
                dump_user_qwords(b"  user RSP qwords", frame.rsp, 8);
                dump_user_qwords(b"  user RSI qwords", frame.rsi, 4);
                dump_user_qwords(b"  user RDI qwords", frame.rdi, 4);
                dump_user_qwords(b"  user RBX qwords", frame.rbx, 6);
                if crate::syscall::handlers::helpers::is_user_range_accessible(frame.rsp + 8, 8) {
                    let saved_rbx =
                        unsafe { core::ptr::read_unaligned((frame.rsp + 8) as *const u64) };
                    dump_user_qwords(b"  user saved-RBX qwords", saved_rbx, 6);
                    dump_user_qwords(b"  user saved-RBX+0x1000 qwords", saved_rbx + 0x1000, 6);
                }
                {
                    let crash_cpu = crate::arch::x86::smp::current_cpu_id() as usize;
                    let (last_sc, last_abi, last_name) = last_syscall_diag(crash_cpu);
                    crate::serial_println!("  LastSC: {}:{} ({})", last_abi, last_sc, last_name);
                }
                dump_iretq_frame(frame);
                crate::serial_println!("  User process fault — terminating thread");
                crate::task::crash_info::store_crash(tid, 139, frame);
                if try_kill_faulting_thread(139, frame) {
                    return;
                }
            }
            if try_kill_faulting_thread(139, frame) {
                return;
            }
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "Stack-Segment Fault (#SS)");
            crate::serial_println!(
                "EXCEPTION: Stack-Segment Fault (#SS) err={:#x} RIP={:#018x} CS={:#x}",
                frame.err_code,
                frame.rip,
                frame.cs
            );
            crate::serial_println!("  FATAL: unrecoverable kernel fault — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        13 => {
            if is_user_mode {
                let (saved_ds, saved_es) = unsafe { (SAVED_FAULT_DS, SAVED_FAULT_ES) };
                if frame.err_code == 0 && (saved_ds == 0x10 || saved_es == 0x10) {
                    crate::serial_println!(
                        "RECOVER: user #GP with kernel DS/ES leaked (DS={:#06x} ES={:#06x}) - retrying RIP={:#018x}",
                        saved_ds,
                        saved_es,
                        frame.rip
                    );
                    unsafe {
                        SAVED_FAULT_DS = 0x23;
                        SAVED_FAULT_ES = 0x23;
                    }
                    return;
                }
                if frame.err_code == 0 && super::super::umip::emulate(frame) {
                    return;
                }
                if crate::syscall::windows::faults::deliver(frame, 13, 0) {
                    return;
                }
                if crate::syscall::handlers::deliver_linux_protection(frame) {
                    return;
                }
                crate::serial_println!(
                    "EXCEPTION: General Protection Fault err={:#x} RIP={:#018x} CS={:#x}",
                    frame.err_code,
                    frame.rip,
                    frame.cs
                );
                crate::serial_println!(
                    "  RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}",
                    frame.rax,
                    frame.rbx,
                    frame.rcx,
                    frame.rdx
                );
                crate::serial_println!(
                    "  RSI={:#018x} RDI={:#018x} RBP={:#018x} RSP={:#018x}",
                    frame.rsi,
                    frame.rdi,
                    frame.rbp,
                    frame.rsp
                );
                crate::serial_println!(
                    "  R8={:#018x} R9={:#018x} R10={:#018x} R11={:#018x}",
                    frame.r8,
                    frame.r9,
                    frame.r10,
                    frame.r11
                );
                crate::serial_println!(
                    "  R12={:#018x} R13={:#018x} R14={:#018x} R15={:#018x}",
                    frame.r12,
                    frame.r13,
                    frame.r14,
                    frame.r15
                );
                // Print DS/ES captured by ISR stub BEFORE overwrite
                crate::serial_println!(
                    "  DS={:#06x}  ES={:#06x} (at fault time)",
                    saved_ds,
                    saved_es
                );
                if saved_ds == 0 {
                    crate::serial_println!("  !!! DS is NULL — this is the cause of the #GP(0)!");
                    crate::serial_println!(
                        "  DS was not restored to 0x23 before returning to user mode."
                    );
                }
                {
                    let crash_cpu = crate::arch::x86::smp::current_cpu_id() as usize;
                    let (last_sc, last_abi, last_name) = last_syscall_diag(crash_cpu);
                    crate::serial_println!("  LastSC: {}:{} ({})", last_abi, last_sc, last_name);
                }
                dump_iretq_frame(frame);
                crate::serial_println!("  User process fault — terminating thread");
                let gpf_tid = crate::task::scheduler::debug_current_tid();
                crate::task::crash_info::store_crash(gpf_tid, 139, frame);
                if try_kill_faulting_thread(139, frame) {
                    return;
                }
            }
            if try_kill_faulting_thread(139, frame) {
                return;
            }
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "General Protection Fault (#GP)");
            crate::serial_println!(
                "EXCEPTION: General Protection Fault err={:#x} RIP={:#018x} CS={:#x}",
                frame.err_code,
                frame.rip,
                frame.cs
            );
            crate::serial_println!(
                "  RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}",
                frame.rax,
                frame.rbx,
                frame.rcx,
                frame.rdx
            );
            crate::serial_println!(
                "  RSI={:#018x} RDI={:#018x} RBP={:#018x} RSP={:#018x}",
                frame.rsi,
                frame.rdi,
                frame.rbp,
                frame.rsp
            );
            {
                let (saved_ds, saved_es) = unsafe { (SAVED_FAULT_DS, SAVED_FAULT_ES) };
                crate::serial_println!(
                    "  DS={:#06x}  ES={:#06x} (at fault time)",
                    saved_ds,
                    saved_es
                );
            }
            {
                let crash_cpu = crate::arch::x86::smp::current_cpu_id() as usize;
                let (last_sc, last_abi, last_name) = last_syscall_diag(crash_cpu);
                crate::serial_println!("  LastSC={}:{} ({})", last_abi, last_sc, last_name);
            }
            // Stack location diagnostics
            {
                let frame_addr = frame as *const InterruptFrame as u64;
                let cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
                let tid = crate::task::scheduler::debug_current_tid();
                let (stack_bottom, stack_top) = crate::task::scheduler::get_stack_bounds(cpu_id);
                crate::serial_println!(
                    "  Frame addr={:#018x} CPU={} TID={}",
                    frame_addr,
                    cpu_id,
                    tid
                );
                crate::serial_println!(
                    "  Expected stack=[{:#018x}..{:#018x}]",
                    stack_bottom,
                    stack_top
                );
                if stack_bottom != 0 && (frame_addr < stack_bottom || frame_addr > stack_top) {
                    crate::serial_println!("  CRITICAL: Frame is OUTSIDE kernel stack bounds!");
                }
            }
            dump_iretq_frame(frame);
            crate::serial_println!("  FATAL: unrecoverable kernel fault — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        14 => page_fault::handle(frame, is_user_mode),
        16 => {
            // #MF — x87 Floating-Point Exception
            if is_user_mode {
                if crate::syscall::windows::faults::deliver(frame, 16, 0) {
                    return;
                }
                crate::serial_println!(
                    "EXCEPTION: #MF x87 FP Exception at RIP={:#018x} CS={:#x}",
                    frame.rip,
                    frame.cs
                );
                crate::serial_println!("  User process fault — terminating thread");
                let mf_tid = crate::task::scheduler::debug_current_tid();
                crate::task::crash_info::store_crash(mf_tid, 136, frame);
                if try_kill_faulting_thread(136, frame) {
                    return;
                }
            }
            if try_kill_faulting_thread(136, frame) {
                return;
            }
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "x87 FP Exception (#MF)");
            crate::serial_println!(
                "EXCEPTION: #MF x87 FP Exception at RIP={:#018x} CS={:#x}",
                frame.rip,
                frame.cs
            );
            crate::serial_println!("  FATAL: unrecoverable kernel fault — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        19 => {
            // #XM — SIMD Floating-Point Exception
            let mxcsr: u32;
            unsafe {
                let mut tmp = [0u32; 1];
                core::arch::asm!("stmxcsr [{}]", in(reg) tmp.as_mut_ptr(), options(nostack, preserves_flags));
                mxcsr = tmp[0];
            }
            if is_user_mode {
                if crate::syscall::windows::faults::deliver(frame, 19, 0) {
                    return;
                }
                crate::serial_println!(
                    "EXCEPTION: #XM SIMD FP Exception at RIP={:#018x} CS={:#x} MXCSR={:#010x}",
                    frame.rip,
                    frame.cs,
                    mxcsr
                );
                crate::serial_println!("  User process fault — terminating thread");
                let xm_tid = crate::task::scheduler::debug_current_tid();
                crate::task::crash_info::store_crash(xm_tid, 136, frame);
                if try_kill_faulting_thread(136, frame) {
                    return;
                }
            }
            if try_kill_faulting_thread(136, frame) {
                return;
            }
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(frame, "SIMD FP Exception (#XM)");
            crate::serial_println!(
                "EXCEPTION: #XM SIMD FP Exception at RIP={:#018x} CS={:#x} MXCSR={:#010x}",
                frame.rip,
                frame.cs,
                mxcsr
            );
            crate::serial_println!("  FATAL: unrecoverable kernel fault — halting");
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
        _ => {
            crate::serial_println!(
                "Unhandled exception #{} at RIP={:#018x}",
                frame.int_no,
                frame.rip
            );
            if is_user_mode {
                if crate::syscall::windows::faults::deliver(frame, frame.int_no, 0) {
                    return;
                }
                let def_tid = crate::task::scheduler::debug_current_tid();
                crate::task::crash_info::store_crash(def_tid, (128 + frame.int_no) as u32, frame);
                crate::task::scheduler::exit_current((128 + frame.int_no) as u32);
            }
            if try_kill_faulting_thread((128 + frame.int_no) as u32, frame) {
                return;
            }
        }
    }
}
