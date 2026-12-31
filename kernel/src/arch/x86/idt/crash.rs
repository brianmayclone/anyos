//! Fault diagnostics and recovery for the x86 interrupt handlers.
//! The stubs and handlers can report damaged frames directly over COM1.
//! The scheduler clears the per-CPU recursion guard after switching to the idle stack.

use super::InterruptFrame;
use core::arch::asm;
use core::sync::atomic::{AtomicBool, Ordering};

/// Per-CPU re-entrancy guard for the fault handler.
/// Prevents recursive SIGSEGV crash loops when SCHEDULER data is corrupted:
/// try_exit_current accesses corrupted per_cpu Vec ptr → #PF → handler calls
/// try_exit_current again → same #PF → infinite recursion with decreasing RSP.
static FAULT_HANDLER_ACTIVE: [AtomicBool; crate::arch::x86::smp::MAX_CPUS] = {
    const INIT: AtomicBool = AtomicBool::new(false);
    [INIT; crate::arch::x86::smp::MAX_CPUS]
};

/// Successful fault recovery jumps directly onto the idle stack, bypassing
/// the return path of try_kill_faulting_thread. Reset the recursion guard
/// at that handoff, before interrupts are enabled again.
pub(crate) fn finish_fault_recovery(cpu_id: usize) {
    if let Some(active) = FAULT_HANDLER_ACTIVE.get(cpu_id) {
        active.store(false, Ordering::Relaxed);
    }
}

/// Write a single byte to COM1 (0x3F8) blocking until UART is ready.
/// Completely lock-free — safe to call from any context.
#[inline]
pub(super) fn uart_putc(c: u8) {
    unsafe {
        // Wait for Transmit Holding Register Empty (bit 5 of LSR)
        while crate::arch::x86::port::inb(0x3FD) & 0x20 == 0 {
            core::hint::spin_loop();
        }
        crate::arch::x86::port::outb(0x3F8, c);
    }
}

/// Write a string directly to UART (lock-free).
#[inline]
pub(super) fn uart_puts(s: &[u8]) {
    for &c in s {
        if c == b'\n' {
            uart_putc(b'\r');
        }
        uart_putc(c);
    }
}

/// Write a decimal number directly to UART (lock-free).
pub(super) fn uart_put_dec(mut n: u32) {
    if n == 0 {
        uart_putc(b'0');
        return;
    }
    let mut buf = [0u8; 10];
    let mut i = 0;
    while n > 0 {
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        uart_putc(buf[i]);
    }
}

/// Write a 64-bit hex number directly to UART (lock-free).
pub(super) fn uart_put_hex(n: u64) {
    uart_puts(b"0x");
    if n == 0 {
        uart_putc(b'0');
        return;
    }
    let mut buf = [0u8; 16];
    let mut val = n;
    let mut i = 0usize;
    while val > 0 && i < 16 {
        let d = (val & 0xF) as u8;
        buf[i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
        val >>= 4;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        uart_putc(buf[i]);
    }
}

fn uart_put_labeled_hex(label: &[u8], value: u64) {
    uart_puts(label);
    uart_put_hex(value);
}

pub(super) fn uart_put_u64_ascii_le(label: &[u8], value: u64) {
    uart_puts(label);
    uart_putc(b'\'');
    for i in 0..8 {
        let b = ((value >> (i * 8)) & 0xff) as u8;
        if (0x20..=0x7e).contains(&b) {
            uart_putc(b);
        } else {
            uart_putc(b'.');
        }
    }
    uart_puts(b"'\n");
}

pub(super) fn dump_user_qwords(label: &[u8], addr: u64, count: usize) {
    let len = (count as u64).saturating_mul(8);
    uart_puts(label);
    uart_puts(b" @");
    uart_put_hex(addr);
    uart_puts(b":");
    if !crate::syscall::handlers::helpers::is_user_range_accessible(addr, len) {
        uart_puts(b" unavailable\n");
        return;
    }
    let words = addr as *const u64;
    unsafe {
        for i in 0..count {
            uart_putc(b' ');
            uart_put_hex(core::ptr::read_unaligned(words.add(i)));
        }
    }
    uart_putc(b'\n');
}

pub(super) fn dump_user_bytes(label: &[u8], addr: u64, count: usize) {
    uart_puts(label);
    uart_puts(b" @");
    uart_put_hex(addr);
    uart_puts(b":");
    if !crate::syscall::handlers::helpers::is_user_range_accessible(addr, count as u64) {
        uart_puts(b" unavailable\n");
        return;
    }
    let bytes = addr as *const u8;
    unsafe {
        for i in 0..count {
            uart_putc(b' ');
            uart_put_hex(core::ptr::read_unaligned(bytes.add(i)) as u64);
        }
    }
    uart_putc(b'\n');
}

fn dump_reentrant_fault_context(frame: &InterruptFrame, cr2: Option<u64>) {
    uart_puts(b"  ctx: RIP=");
    uart_put_hex(frame.rip);
    uart_puts(b" RSP=");
    uart_put_hex(frame.rsp);
    uart_puts(b" RBP=");
    uart_put_hex(frame.rbp);
    uart_puts(b" ERR=");
    uart_put_hex(frame.err_code);
    uart_putc(b'\n');

    uart_put_labeled_hex(b"  CR2=", cr2.unwrap_or(0));
    uart_puts(b" RAX=");
    uart_put_hex(frame.rax);
    uart_puts(b" RBX=");
    uart_put_hex(frame.rbx);
    uart_puts(b" RCX=");
    uart_put_hex(frame.rcx);
    uart_puts(b" RDX=");
    uart_put_hex(frame.rdx);
    uart_putc(b'\n');

    uart_puts(b"  RSI=");
    uart_put_hex(frame.rsi);
    uart_puts(b" RDI=");
    uart_put_hex(frame.rdi);
    uart_puts(b" R8=");
    uart_put_hex(frame.r8);
    uart_puts(b" R9=");
    uart_put_hex(frame.r9);
    uart_putc(b'\n');

    let cpu = crate::arch::x86::smp::current_cpu_id() as usize;
    let (stack_bottom, stack_top) = crate::task::scheduler::get_stack_bounds(cpu);
    uart_puts(b"  kstack=[");
    uart_put_hex(stack_bottom);
    uart_puts(b"..");
    uart_put_hex(stack_top);
    uart_puts(b"]\n");

    if stack_bottom != 0
        && frame.rsp >= stack_bottom
        && frame.rsp.saturating_add(8 * 8) <= stack_top
        && frame.rsp & 7 == 0
    {
        uart_puts(b"  stack qwords:");
        let words = frame.rsp as *const u64;
        unsafe {
            for i in 0..8usize {
                uart_puts(b" ");
                uart_put_hex(core::ptr::read_unaligned(words.add(i)));
            }
        }
        uart_putc(b'\n');
    } else {
        uart_puts(b"  stack qwords: unavailable\n");
    }

    let mut bp = frame.rbp;
    let mut depth = 0usize;
    uart_puts(b"  rbp-chain:");
    while stack_bottom != 0
        && bp >= stack_bottom
        && bp.saturating_add(16) <= stack_top
        && bp & 7 == 0
        && depth < 8
    {
        let ptr = bp as *const u64;
        let next = unsafe { core::ptr::read_unaligned(ptr) };
        let ret = unsafe { core::ptr::read_unaligned(ptr.add(1)) };
        uart_puts(b" ");
        uart_put_hex(ret);
        if next <= bp || next > stack_top {
            break;
        }
        bp = next;
        depth += 1;
    }
    if depth == 0 {
        uart_puts(b" none");
    }
    uart_putc(b'\n');
}
/// Check if the instruction at `rip` is IRETQ (0x48 0xCF) and dump the 5-value
/// return frame from the stack. When IRETQ faults, the CPU restores RSP to the
/// pre-IRETQ value, so `saved_rsp` points to: [RIP, CS, RFLAGS, RSP, SS].
pub(super) fn dump_iretq_frame(frame: &InterruptFrame) {
    let (rip, saved_rsp) = (frame.rip, frame.rsp);
    // Only kernel code may be read here. A user program can jump to any
    // kernel address, and the read would then fault in the kernel.
    if frame.cs & 3 != 0 || rip < 0xFFFF_FFFF_8000_0000 {
        return;
    }
    // Read the 2-byte opcode at fault RIP: REX.W prefix (0x48) + IRET (0xCF)
    let opcodes = unsafe { core::slice::from_raw_parts(rip as *const u8, 2) };
    if opcodes[0] != 0x48 || opcodes[1] != 0xCF {
        return;
    }
    crate::serial_println!(
        "  >>> IRETQ fault detected! Dumping return frame at RSP={:#018x}:",
        saved_rsp
    );
    // Validate saved_rsp is in kernel higher-half and aligned
    if !crate::memory::stacks::plausible(saved_rsp) || saved_rsp & 0x7 != 0 {
        crate::serial_println!("  >>> Invalid RSP for IRETQ frame (not kernel-aligned)");
        return;
    }
    let p = saved_rsp as *const u64;
    unsafe {
        let ret_rip = *p;
        let ret_cs = *p.add(1);
        let ret_rflags = *p.add(2);
        let ret_rsp = *p.add(3);
        let ret_ss = *p.add(4);
        crate::serial_println!("    Return RIP:    {:#018x}", ret_rip);
        crate::serial_println!("    Return CS:     {:#018x}", ret_cs);
        crate::serial_println!("    Return RFLAGS: {:#018x}", ret_rflags);
        crate::serial_println!("    Return RSP:    {:#018x}", ret_rsp);
        crate::serial_println!("    Return SS:     {:#018x}", ret_ss);
        // Flag suspicious values
        let cs_rpl = ret_cs & 3;
        let canonical_ok = ret_rip < 0x0000_8000_0000_0000 || ret_rip >= 0xFFFF_8000_0000_0000;
        if !canonical_ok {
            crate::serial_println!("    !!! Return RIP is NON-CANONICAL — stack corruption!");
        }
        if cs_rpl == 3 {
            // User-mode return — check RSP is in user range
            if ret_rsp >= 0x0000_8000_0000_0000 {
                crate::serial_println!("    !!! Return RSP is non-canonical for user mode!");
            }
            let valid_user_cs = matches!(ret_cs, 0x1B | 0x2B);
            if !valid_user_cs {
                crate::serial_println!("    !!! Return CS={:#x} is not a valid user CS!", ret_cs);
            }
            if ret_ss != 0x23 {
                crate::serial_println!("    !!! Return SS={:#x} is not 0x23 (user data)!", ret_ss);
            }
        }
    }
}

/// Called from the ISR/IRQ assembly stubs after the Rust handler returned but
/// before `iretq`, when a kernel-mode return frame points outside kernel text.
/// This catches corruption while the original IRETQ frame is still readable,
/// instead of letting the CPU jump to low memory and reporting only RIP=0x3.
#[no_mangle]
pub extern "C" fn bad_kernel_iret_recovery(frame_rsp: u64, source: u32) -> ! {
    uart_puts(b"\n!!! BAD KERNEL IRET frame before return (");
    if source == 0 {
        uart_puts(b"ISR");
    } else {
        uart_puts(b"IRQ");
    }
    uart_puts(b")\n");

    let tid = crate::task::scheduler::debug_current_tid();
    uart_puts(b"  TID=");
    uart_put_dec(tid);
    uart_puts(b" user=");
    uart_put_dec(crate::task::scheduler::debug_is_current_user() as u32);
    uart_puts(b" frame=");
    uart_put_hex(frame_rsp);
    uart_puts(b"\n");

    if crate::memory::stacks::plausible(frame_rsp) && frame_rsp & 7 == 0 {
        let words = frame_rsp as *const u64;
        unsafe {
            let labels: [&[u8]; 5] = [b"RIP", b"CS ", b"RFL", b"RSP", b"SS "];
            for i in 0..5 {
                uart_puts(b"  ");
                uart_puts(labels[i]);
                uart_puts(b"=");
                uart_put_hex(core::ptr::read_unaligned(words.add(i)));
                uart_puts(b"\n");
            }
        }
    } else {
        uart_puts(b"  frame pointer is not a valid kernel-aligned address\n");
    }

    // If this was a user thread executing in kernel context, park the CPU via
    // the same manual fault recovery used by normal syscall/IRQ faults. For
    // idle or pure kernel contexts, continuing would risk corrupting the
    // scheduler further, so halt after the exact frame has been printed.
    if tid != 0 && crate::task::scheduler::debug_is_current_user() {
        crate::task::scheduler::fault_kill_and_idle(132);
    }

    uart_puts(b"  unrecoverable kernel/idle IRET corruption; halting CPU\n");
    unsafe {
        loop {
            asm!("cli; hlt", options(nostack));
        }
    }
}

fn signal_name(signal: u32) -> &'static str {
    match signal {
        132 => "SIGILL (Invalid opcode)",
        135 => "SIGBUS (#NM Device not available)",
        136 => "SIGFPE (Floating-point exception)",
        139 => "SIGSEGV (Segmentation fault)",
        _ => "Unknown signal",
    }
}

pub(super) fn last_syscall_diag(cpu: usize) -> (u32, &'static str, &'static str) {
    let num = crate::task::scheduler::get_last_syscall(cpu);
    match crate::task::scheduler::get_last_syscall_abi(cpu) {
        1 => (num, "linux", crate::syscall::linux::syscall_name(num)),
        _ => (num, "anyos", crate::syscall::table::syscall_name(num)),
    }
}

/// Try to recover from a fault by killing the current thread.
/// Returns true if the thread was killed (never actually returns to caller
/// because exit_current switches context). Returns false if unrecoverable.
///
/// Uses LOCK-FREE scheduler queries (debug_current_tid, debug_is_current_user)
/// to prevent deadlock: a page fault could fire while the scheduler lock is held
/// (e.g., demand paging on heap memory accessed from schedule_inner). Using
/// SCHEDULER.lock() in that scenario would deadlock on a single CPU with IF=0.
///
/// Also uses try_exit_current (try_lock) instead of exit_current to avoid
/// deadlock when the scheduler lock is already held by this CPU.
pub(super) fn try_kill_faulting_thread(signal: u32, frame: &mut InterruptFrame) -> bool {
    crate::drivers::module::host::fault(frame);
    // Signals are numbered from 128 here.
    let number = signal.saturating_sub(128);
    if frame.int_no != 3 && crate::drivers::module::host::program_fault(frame, number) {
        return true;
    }
    let rip = frame.rip;
    if frame.int_no != 3 && crate::task::debug::fault(frame, rip) {
        return true;
    }
    // Keep the processor signal for diagnostics and debuggers. A native
    // launcher should see the same fatal NT status as a Windows parent.
    let exit_code = if frame.cs & 3 == 3 {
        let status = crate::syscall::windows::faults::crashed();
        crate::task::debug::exiting(crate::task::scheduler::linux_signal_exit(number));
        status.unwrap_or(signal)
    } else {
        signal
    };
    let tid = crate::task::scheduler::debug_current_tid();
    // TID 0 = idle context
    if tid == 0 {
        return false; // Can't kill idle context
    }
    // Re-entrancy guard: if this CPU is already inside the fault handler
    // (e.g., try_exit_current faulted on corrupted SCHEDULER data), skip
    // the try_exit_current retry loop and go straight to manual recovery.
    let mut cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
    if cpu_id < crate::arch::x86::smp::MAX_CPUS {
        if FAULT_HANDLER_ACTIVE[cpu_id].swap(true, Ordering::Relaxed) {
            // Already active — re-entrant fault detected!
            uart_puts(b"\n!!! RE-ENTRANT FAULT on CPU");
            uart_put_dec(cpu_id as u32);
            uart_puts(b" TID=");
            uart_put_dec(tid);
            uart_puts(b" signal=");
            uart_put_dec(signal);
            uart_puts(b" RIP=");
            uart_put_hex(frame.rip);
            uart_puts(b" -- manual recovery\n");
            // Log CR2 for page faults to help diagnose the corruption
            let mut cr2_opt = None;
            if frame.int_no == 14 {
                let cr2: u64;
                unsafe {
                    core::arch::asm!("mov {}, cr2", out(reg) cr2);
                }
                cr2_opt = Some(cr2);
                uart_puts(b"  CR2=");
                uart_put_hex(cr2);
                uart_puts(b" (faulting address)\n");
            }
            dump_reentrant_fault_context(frame, cr2_opt);
            FAULT_HANDLER_ACTIVE[cpu_id].store(false, Ordering::Relaxed);
            crate::task::scheduler::fault_kill_tid_and_idle(tid, exit_code);
        }
    }
    if crate::task::scheduler::debug_is_current_user() {
        // A program that crashed in its own code leaves the kernel whole, and
        // its report is like any other message.
        if frame.cs & 3 != 3 {
            crate::drivers::serial::flush_blocking();
        }
        crate::serial_println!("--- Thread Crash Report ---");
        crate::serial_println!("  TID:    {}", tid);
        {
            let name_buf = crate::task::scheduler::debug_current_thread_name();
            let name_len = name_buf
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(name_buf.len());
            let name = core::str::from_utf8(&name_buf[..name_len]).unwrap_or("<invalid>");
            crate::serial_println!("  Name:   \"{}\"", name);
        }
        crate::serial_println!("  Signal: {} ({})", signal, signal_name(signal));
        crate::serial_println!("  RIP:    {:#018x}", frame.rip);
        if let Some((file, offset)) = crate::memory::vma::fault_location(frame.rip, &mut [0; 96]) {
            crate::serial_println!("  Image:  {} (file offset {:#x})", file, offset);
        }
        crate::serial_println!("  RSP:    {:#018x}  RBP: {:#018x}", frame.rsp, frame.rbp);
        crate::serial_println!("  RAX:    {:#018x}  RBX: {:#018x}", frame.rax, frame.rbx);
        crate::serial_println!("  RCX:    {:#018x}  RDX: {:#018x}", frame.rcx, frame.rdx);
        crate::serial_println!("  RSI:    {:#018x}  RDI: {:#018x}", frame.rsi, frame.rdi);
        crate::serial_println!("  R8:     {:#018x}  R9:  {:#018x}", frame.r8, frame.r9);
        crate::serial_println!("  R10:    {:#018x}  R11: {:#018x}", frame.r10, frame.r11);
        crate::serial_println!(
            "  CS:     {:#06x}  SS:  {:#06x}  RFLAGS: {:#018x}",
            frame.cs,
            frame.ss,
            frame.rflags
        );
        {
            let crash_cpu = crate::arch::x86::smp::current_cpu_id() as usize;
            let (last_sc, last_abi, last_name) = last_syscall_diag(crash_cpu);
            crate::serial_println!("  LastSC: {}:{} ({})", last_abi, last_sc, last_name);
            if last_sc == crate::syscall::SYS_GPU_COMMAND {
                let (driver_data, driver_vtable) = crate::drivers::gpu::last_driver_ptrs();
                let (virtio_ctrl, virtio_cursor) =
                    crate::drivers::gpu::virtio_gpu::VirtioGpu::last_command_types();
                crate::serial_println!(
                    "  GPU:    driver_data={:#010x}  driver_vtable={:#018x}",
                    driver_data,
                    driver_vtable
                );
                crate::serial_println!(
                    "  GPU:    virtio_last_ctrl={:#x}  virtio_last_cursor={:#x}",
                    virtio_ctrl,
                    virtio_cursor
                );
                let (controlq, cursorq) =
                    crate::drivers::gpu::virtio_gpu::VirtioGpu::queue_debug_info();
                crate::serial_println!(
                    "  GPU:    ctrlq qsz={} avail={} used={} free={} broken={}",
                    controlq.0,
                    controlq.1,
                    controlq.2,
                    controlq.3,
                    controlq.4 as u8
                );
                crate::serial_println!(
                    "  GPU:    cursq qsz={} avail={} used={} free={} broken={}",
                    cursorq.0,
                    cursorq.1,
                    cursorq.2,
                    cursorq.3,
                    cursorq.4 as u8
                );
                if virtio_ctrl == 0x105 {
                    let (res, x, y, w, h, offset) =
                        crate::drivers::gpu::virtio_gpu::VirtioGpu::last_transfer_info();
                    crate::serial_println!(
                        "  GPU:    transfer res={} x={} y={} w={} h={} off={:#x}",
                        res,
                        x,
                        y,
                        w,
                        h,
                        offset
                    );
                }
            }
        }
        if signal == 139 && frame.int_no == 14 {
            // Page fault — show CR2 (faulting address)
            let cr2: u64;
            unsafe {
                core::arch::asm!("mov {}, cr2", out(reg) cr2);
            }
            let access = if (frame.err_code & 0x10) != 0 {
                "instruction fetch"
            } else if (frame.err_code & 0x2) != 0 {
                "write"
            } else {
                "read"
            };
            let mapping = if (frame.err_code & 0x8) != 0 {
                "reserved-bit violation"
            } else if (frame.err_code & 0x1) != 0 {
                "protection violation"
            } else {
                "non-present page"
            };
            let mode = if (frame.err_code & 0x4) != 0 {
                "user"
            } else {
                "kernel"
            };
            crate::serial_println!("  CR2:    {:#018x} ({} {}, {})", cr2, access, mapping, mode);
        }
        // Detect IRETQ fault and dump the return frame
        dump_iretq_frame(frame);
        if frame.err_code != 0 && frame.int_no != 14 {
            crate::serial_println!("  Error:  {:#x}", frame.err_code);
        }
        if frame.cs == 0x08 {
            let cpu = crate::arch::x86::smp::current_cpu_id() as usize;
            let (stack_bottom, stack_top) = crate::task::scheduler::get_stack_bounds(cpu);
            let in_bounds =
                stack_bottom != 0 && frame.rsp >= stack_bottom && frame.rsp <= stack_top;
            crate::serial_println!(
                "  KStack: [{:#018x}..{:#018x}] rsp_in_bounds={}",
                stack_bottom,
                stack_top,
                in_bounds as u8
            );
            if stack_bottom != 0 {
                let used = stack_top.saturating_sub(frame.rsp);
                let total = stack_top.saturating_sub(stack_bottom);
                crate::serial_println!("  KStack used: {} / {}", used, total);
                if in_bounds {
                    let dump_start = frame.rsp;
                    let dump_end = dump_start.saturating_add(12 * 8);
                    if dump_end <= stack_top {
                        crate::serial_println!("  KStack qwords @RSP:");
                        let words = dump_start as *const u64;
                        unsafe {
                            for i in 0..12 {
                                crate::serial_println!(
                                    "    +{:#04x}: {:#018x}",
                                    i * 8,
                                    core::ptr::read_unaligned(words.add(i))
                                );
                            }
                        }
                    }
                }
            }
        }
        // The compositor report and serial trace must describe the same
        // snapshot, including the 4-byte frame records of compat tasks.
        let (frames, count) = crate::task::crash_info::store_crash(tid, signal, frame);
        crate::serial_println!("  Stack trace:");
        for (depth, address) in frames[..count as usize].iter().enumerate() {
            crate::serial_println!("    #{}: {:#018x}", depth, address);
        }
        if count == 0 {
            crate::serial_println!("    (no valid frames — RBP={:#018x})", frame.rbp);
        }
        crate::serial_println!("--- End Crash Report ---");

        // Force-release any kernel locks held by THIS CPU. A fault during a
        // syscall or demand-page handler can leave locks permanently held,
        // deadlocking the entire system. Check all critical locks:
        let cpu = crate::arch::x86::smp::current_cpu_id() as u32;
        let mut recovery_state_dirty = false;
        if crate::task::scheduler::is_scheduler_locked_by_cpu(cpu) {
            unsafe {
                crate::task::scheduler::force_unlock_scheduler();
            }
            recovery_state_dirty = true;
        }
        if crate::memory::physical::is_allocator_locked_by_cpu(cpu) {
            unsafe {
                crate::memory::physical::force_unlock_allocator();
            }
            crate::serial_println!("  RECOVERED: force-released physical allocator lock");
            recovery_state_dirty = true;
        }
        if crate::task::dll::is_dll_locked_by_cpu(cpu) {
            unsafe {
                crate::task::dll::force_unlock_dlls();
            }
            crate::serial_println!("  RECOVERED: force-released LOADED_DLLS lock");
            recovery_state_dirty = true;
        }
        // GPU Mutex: a fault inside a GPU syscall (e.g. SYS_GPU_COMMAND, DMA)
        // leaves the GPU Mutex held. Without release, every subsequent GPU call
        // from any thread blocks forever (yielding Mutex → schedule loop).
        if crate::drivers::gpu::is_gpu_locked_by(tid) {
            unsafe {
                crate::drivers::gpu::force_unlock_gpu();
            }
            crate::serial_println!("  RECOVERED: force-released GPU mutex");
            recovery_state_dirty = true;
        }

        // A program that crashed in its own code holds nothing, and the
        // scheduler may switch here as for a page that comes from a disk.
        if !recovery_state_dirty && frame.cs & 3 == 3 {
            // Another program may crash on this processor in the meantime. That
            // is no fault inside this handler.
            if cpu_id < crate::arch::x86::smp::MAX_CPUS {
                FAULT_HANDLER_ACTIVE[cpu_id].store(false, Ordering::Relaxed);
            }
            crate::arch::hal::enable_interrupts();
            crate::task::scheduler::end_siblings_calmly(exit_code);
            crate::arch::hal::disable_interrupts();
            cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
            if cpu_id < crate::arch::x86::smp::MAX_CPUS {
                FAULT_HANDLER_ACTIVE[cpu_id].store(true, Ordering::Relaxed);
            }
        }

        // Once we had to force-release kernel locks, we no longer trust the
        // global state enough to route the fault through the normal scheduler
        // path. In that case, skip straight to the dedicated fallback that
        // parks the CPU on the idle stack.
        //
        // Even on the clean path we must NOT call schedule() from the fault
        // handler. Re-entering the generic scheduler from an exception frame
        // is fragile and was a major source of corruption when the current
        // thread faulted during a syscall. This CPU does not hold the scheduler
        // lock, so wait some 100 ms for the others, as many programs may crash
        // at once. Then fall back to the dedicated recovery path.
        if !recovery_state_dirty {
            for _ in 0..50_000 {
                if crate::task::scheduler::try_exit_current(exit_code) {
                    unreachable!();
                }
                // The lock holder may wait for this CPU, which has IF=0.
                crate::arch::x86::smp::poll_tlb_shootdown();
                for _ in 0..64 {
                    core::hint::spin_loop();
                }
            }
        }
        // Clean path failed — use manual fallback: kill thread, repair state,
        // enter idle loop. Does NOT call schedule()/context_switch, avoiding
        // the deadlock where schedule_inner's try_lock loop spins forever.
        crate::serial_println!(
            "  fault recovery using manual kill path (scheduler state dirty={}): falling back",
            recovery_state_dirty as u8
        );
        if cpu_id < crate::arch::x86::smp::MAX_CPUS {
            FAULT_HANDLER_ACTIVE[cpu_id].store(false, Ordering::Relaxed);
        }
        crate::task::scheduler::fault_kill_tid_and_idle(tid, exit_code);
    }
    // Clear re-entrancy guard on the normal return path
    if cpu_id < crate::arch::x86::smp::MAX_CPUS {
        FAULT_HANDLER_ACTIVE[cpu_id].store(false, Ordering::Relaxed);
    }
    false
}
