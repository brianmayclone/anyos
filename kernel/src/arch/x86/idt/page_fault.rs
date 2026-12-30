//! Vector 14 handling for the x86 exception dispatcher.
//! Capture CR2 before attempting page recovery. Unresolved faults pass to
//! the appropriate compatibility layer or the shared crash handler.

use super::crash::{dump_iretq_frame, try_kill_faulting_thread};
use super::InterruptFrame;

const LINUX_VSYSCALL_GETTIMEOFDAY: u64 = 0xffff_ffff_ff60_0000;
const LINUX_VSYSCALL_TIME: u64 = 0xffff_ffff_ff60_0400;
const LINUX_VSYSCALL_GETCPU: u64 = 0xffff_ffff_ff60_0800;

fn try_handle_linux_vsyscall_fault(frame: &InterruptFrame, cr2: u64) -> bool {
    if frame.rip != cr2 {
        return false;
    }
    if frame.rip != LINUX_VSYSCALL_GETTIMEOFDAY
        && frame.rip != LINUX_VSYSCALL_TIME
        && frame.rip != LINUX_VSYSCALL_GETCPU
    {
        return false;
    }
    if crate::task::scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::LinuxX86_64
    {
        return false;
    }

    let Some(ret_bytes) = crate::syscall::handlers::helpers::copy_user_bytes(frame.rsp, 8, 8)
    else {
        return false;
    };
    let mut ret_arr = [0u8; 8];
    ret_arr.copy_from_slice(&ret_bytes[..8]);
    let return_rip = u64::from_le_bytes(ret_arr);
    let sec = linux_compat_now_seconds();
    let mut rax = 0u64;

    match frame.rip {
        LINUX_VSYSCALL_GETTIMEOFDAY => {
            if frame.rdi != 0 {
                if !copy_user_u64(frame.rdi, sec) || !copy_user_u64(frame.rdi + 8, 0) {
                    rax = (-14i64) as u64;
                }
            }
            if rax == 0 && frame.rsi != 0 {
                if !copy_user_u32(frame.rsi, 0) || !copy_user_u32(frame.rsi + 4, 0) {
                    rax = (-14i64) as u64;
                }
            }
        }
        LINUX_VSYSCALL_TIME => {
            rax = sec;
            if frame.rdi != 0 && !copy_user_u64(frame.rdi, sec) {
                rax = (-14i64) as u64;
            }
        }
        LINUX_VSYSCALL_GETCPU => {
            if frame.rdi != 0
                && !copy_user_u32(frame.rdi, crate::arch::x86::smp::current_cpu_id() as u32)
            {
                rax = (-14i64) as u64;
            }
            if rax == 0 && frame.rsi != 0 && !copy_user_u32(frame.rsi, 0) {
                rax = (-14i64) as u64;
            }
        }
        _ => return false,
    }

    let frame_mut = frame as *const InterruptFrame as *mut InterruptFrame;
    unsafe {
        (*frame_mut).rax = rax;
        (*frame_mut).rip = return_rip;
        (*frame_mut).rsp = frame.rsp + 8;
    }
    true
}

fn linux_compat_now_seconds() -> u64 {
    crate::time::wall_clock_unix_secs()
}

fn copy_user_u64(ptr: u64, value: u64) -> bool {
    crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, &value.to_le_bytes(), 8)
}

fn copy_user_u32(ptr: u64, value: u32) -> bool {
    crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, &value.to_le_bytes(), 4)
}

#[inline(always)]
pub(super) fn handle(frame: &mut InterruptFrame, is_user_mode: bool) {
    let cr2: u64;
    unsafe {
        core::arch::asm!("mov {}, cr2", out(reg) cr2);
    }
    let mut last = false;
    resolve(frame, is_user_mode, cr2, &mut last);
    if last {
        resolve(frame, is_user_mode, cr2, &mut last);
    }
}

/// `last` turns true if there was no memory, even after a wait, but one more
/// try is worth it. With it already set the fault does not wait again.
fn resolve(frame: &mut InterruptFrame, is_user_mode: bool, cr2: u64, last: &mut bool) {
    if is_user_mode {
        crate::task::scheduler::stop_retired_user_thread();
    }

    let faulting = if is_user_mode { crate::task::scheduler::current_tid() } else { 0 };
    // Only what this fault misses counts, not an earlier system call.
    crate::memory::shortage::take(faulting);
    // While another thread forks, wait and run the instruction again.
    let change = if is_user_mode {
        let Some(change) = crate::memory::virtual_mem::LayoutChange::for_user_fault() else {
            return;
        };
        Some(change)
    } else {
        None
    };

    // Copy-on-write: a write to a present but write-protected CoW page
    // (from user mode, or from kernel mode writing into a user buffer
    // with CR0.WP=1) resolves the share and retries the instruction.
    let err_present = (frame.err_code & 1) != 0;
    let err_write = (frame.err_code & 2) != 0;
    // RSVD indicates a malformed paging structure. Treating it as a
    // stale CoW translation can retry a broken writable PTE forever.
    let reserved_bit = (frame.err_code & 8) != 0;
    if reserved_bit && is_user_mode {
        let (cr3, entries) = crate::memory::virtual_mem::fault_walk(cr2);
        crate::serial_println!(
            "Page fault RSVD: CR2={:#x} CR3={:#x} PML4E={:#x} PDPTE={:#x} PDE={:#x} PTE={:#x}",
            cr2, cr3, entries[0], entries[1], entries[2], entries[3]
        );
    }
    if err_present && err_write && !reserved_bit
        && crate::memory::virtual_mem::handle_cow_fault(cr2, frame.rflags & 0x200 != 0)
    {
        drop(change);
        if is_user_mode {
            crate::task::scheduler::stop_retired_user_thread();
        }
        return;
    }

    if err_present && is_user_mode && !reserved_bit && frame.err_code & 0x10 != 0
        && crate::memory::virtual_mem::blocks::open_for_code(cr2)
    {
        return;
    }

    // Demand paging: if page not present and address is in committed heap range,
    // allocate a frame and map it transparently, then retry the instruction.
    let err_not_present = !err_present && !reserved_bit;
    if err_not_present {
        if crate::memory::virtual_mem::handle_heap_demand_page(cr2) {
            return; // Page mapped — retry faulting instruction via iretq
        }
    }

    if err_not_present && !is_user_mode
        && (crate::memory::virtual_mem::present_after_all(cr2, err_write)
            || crate::memory::virtual_mem::handle_returned_page(cr2, frame.rflags & 0x200 != 0))
    {
        return;
    }

    // Userspace mmap repair/demand paging: if the fault falls inside a
    // live VMA but the leaf PTE is missing, map a zero page and retry.
    if err_not_present && is_user_mode {
        // This gate uses the thread's kernel stack. CR2 is already
        // saved. Disk-backed faults must allow completion interrupts.
        crate::arch::hal::enable_interrupts();
        crate::memory::pager::reclaim_if_low(cr2);
        let handled = crate::memory::virtual_mem::handle_user_mmap_demand_page(cr2);
        crate::arch::hal::disable_interrupts();
        if handled {
            drop(change);
            crate::task::scheduler::stop_retired_user_thread();
            return;
        }
    }

    // DLL demand paging: if an unmapped DLL page is accessed, map the
    // shared physical frame on-demand and retry the instruction.
    // This must also handle kernel-mode faults (e.g. sys_write reading
    // from a user buffer whose DLL page hasn't been faulted in yet).
    if err_not_present {
        let is_dll_range = crate::memory::user_vmap::fault_diag::DLL_RANGE.contains(&cr2);
        if (is_user_mode || is_dll_range) && crate::task::dll::handle_dll_demand_page(cr2) {
            return; // DLL page mapped — retry faulting instruction via iretq
        }
    }

    // Nothing brings this page back: the copy reports it to its caller.
    if !is_user_mode {
        if let Some(next) = crate::memory::user_copy::after_fault(frame.rip, cr2) {
            frame.rip = next;
            return;
        }
    }

    if err_not_present && is_user_mode && try_handle_linux_vsyscall_fault(frame, cr2) {
        return;
    }

    // The thread may end from here on.
    drop(change);

    if crate::memory::shortage::take(faulting) && !*last {
        use crate::memory::shortage::{wait, Next};
        crate::arch::hal::enable_interrupts();
        let next = wait();
        crate::arch::hal::disable_interrupts();
        *last = next == Next::LastTry;
        if *last || next == Next::TryAgain {
            return;
        }
    }

    // User-mode page fault: print diagnostics and kill the thread
    if is_user_mode {
        // The old address space may have been retired on a different
        // CPU between the first check and demand-page lookup.
        crate::task::scheduler::stop_retired_user_thread();
        // Legacy Win32 ATL binding, only on a user instruction protection fault.
        if frame.err_code == 0x15 && frame.cs == 0x1b && frame.rip == cr2 {
            if let Some(target) = crate::syscall::windows::atl::window_callback(cr2, frame.rsp) {
                frame.rip = target;
                return;
            }
        }
        if frame.err_code & 0x10 != 0 && frame.cs == 0x2b {
            // An indirect CALL may have pushed its return PC before the
            // instruction fetch failed. A JMP need not have done so. Report
            // this only as a candidate and never print arbitrary stack data.
            if let Some((pc, _)) = crate::memory::virtual_mem::try_read_user_frame(frame.rsp, 8) {
                if let Some((file, offset)) = crate::memory::vma::fault_location(pc, &mut [0; 96]) {
                    crate::serial_println!("  Possible return: {} (file offset {:#x})", file, offset);
                }
            }
        }
        if crate::task::debug::fault(frame, cr2) {
            return;
        }
        // Only after demand paging and ATL have declined the fault.
        if crate::syscall::windows::faults::deliver(frame, 14, cr2) {
            return;
        }
        // Only unresolved user faults reach Linux. Leave demand paging,
        // CoW, the vsyscall page and native fault handling unchanged.
        if crate::syscall::handlers::deliver_linux_page_fault(frame, cr2) {
            return;
        }
        let tid = crate::task::scheduler::current_tid();
        // Detect stack guard page hit (stack overflow)
        let is_stack_area =
            crate::memory::user_vmap::fault_diag::STACK_RANGE.contains(&cr2);
        if is_stack_area && err_not_present {
            crate::serial_println!(
                "USER STACK OVERFLOW! TID={} addr={:#018x} RIP={:#018x} — killing thread",
                tid,
                cr2,
                frame.rip
            );
        } else {
            crate::serial_println!(
                "EXCEPTION: Page Fault addr={:#018x} RIP={:#018x} err={:#x} TID={}",
                cr2,
                frame.rip,
                frame.err_code,
                tid
            );
        }
        crate::serial_println!(
            "  CS={:#x} RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}",
            frame.cs,
            frame.rax,
            frame.rbx,
            frame.rcx,
            frame.rdx
        );
        crate::serial_println!(
            "  RSI={:#018x} RDI={:#018x} RBP={:#018x} R8={:#018x}",
            frame.rsi,
            frame.rdi,
            frame.rbp,
            frame.r8
        );
        crate::serial_println!("  User RSP={:#018x} SS={:#x}", frame.rsp, frame.ss);
        // Return addresses near the top name the caller of a bad jump.
        if let Some(top) = crate::syscall::handlers::helpers::copy_user_bytes(frame.rsp, 128, 128) {
            for row in top.chunks_exact(32) {
                let word = |i: usize| u64::from_le_bytes(row[i * 8..i * 8 + 8].try_into().unwrap());
                crate::serial_println!("  stack {:#x} {:#x} {:#x} {:#x}", word(0), word(1), word(2), word(3));
            }
        }
        crate::serial_println!("  User process fault — terminating thread (TID={})", tid);
        crate::task::crash_info::store_crash(tid, 139, frame);
        if try_kill_faulting_thread(139, frame) {
            return;
        }
    }
    if try_kill_faulting_thread(139, frame) {
        return;
    }

    // Detect kernel stack guard-page overflow before general diagnostics.
    if err_not_present {
        let page_va = crate::memory::address::VirtAddr::new(cr2 & !0xFFF);
        if crate::memory::virtual_mem::read_pte(page_va)
            & crate::memory::virtual_mem::PTE_GUARD
            != 0
        {
            crate::drivers::serial::enter_panic_mode();
            crate::drivers::rsod::show_exception(
                frame,
                "Kernel Stack Overflow (guard page)",
            );
            crate::serial_println!(
                "KERNEL STACK OVERFLOW! guard page hit at {:#018x} RIP={:#018x} TID={}",
                cr2,
                frame.rip,
                crate::task::scheduler::debug_current_tid()
            );
            loop {
                unsafe {
                    core::arch::asm!("cli; hlt");
                }
            }
        }
    }

    // Fatal kernel page fault — enter panic mode (halt other CPUs)
    // so diagnostics are not interleaved with other crashes
    crate::drivers::serial::enter_panic_mode();
    crate::drivers::rsod::show_exception(frame, "Page Fault (#PF)");
    crate::serial_println!(
        "EXCEPTION: Page Fault addr={:#018x} RIP={:#018x} err={:#x}",
        cr2,
        frame.rip,
        frame.err_code
    );
    if cr2 < 4096 {
        crate::serial_println!("  A null pointer was used, {} bytes from its start.", cr2);
    }
    crate::serial_println!(
        "  CS={:#x} RAX={:#018x} RBX={:#018x} RCX={:#018x} RDX={:#018x}",
        frame.cs,
        frame.rax,
        frame.rbx,
        frame.rcx,
        frame.rdx
    );
    crate::serial_println!(
        "  RSI={:#018x} RDI={:#018x} RBP={:#018x}",
        frame.rsi,
        frame.rdi,
        frame.rbp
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

    // Corruption diagnostics: detect if the interrupt frame is corrupt
    let valid_cs = matches!(frame.cs, 0x08 | 0x1B | 0x23 | 0x2B);
    if !valid_cs {
        crate::serial_println!(
            "  WARNING: CS={:#018x} is NOT a valid segment selector!",
            frame.cs
        );
        crate::serial_println!(
            "  This indicates the kernel stack was corrupted when the CPU"
        );
        crate::serial_println!(
            "  pushed the exception frame (stack overflow into adjacent heap?)"
        );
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
        if stack_bottom != 0 {
            if frame_addr < stack_bottom || frame_addr > stack_top {
                crate::serial_println!("  CRITICAL: Frame is OUTSIDE kernel stack bounds!");
                crate::serial_println!("  This confirms stack overflow or use-after-free.");
            } else {
                let used = stack_top - frame_addr;
                let total = stack_top - stack_bottom;
                let pct = if total > 0 { used * 100 / total } else { 0 };
                crate::serial_println!(
                    "  Stack usage: {} / {} bytes ({}%)",
                    used,
                    total,
                    pct
                );
            }
        }
    }

    // Print CR3 and page table indices (no recursive mapping dereference —
    // accessing recursive addresses causes recursive faults if PML4[510]
    // is not set up in the current CR3, e.g. during early boot or CR3 corruption).
    {
        let cr3_val: u64;
        unsafe {
            core::arch::asm!("mov {}, cr3", out(reg) cr3_val);
        }
        let pml4i = ((cr2 >> 39) & 0x1FF) as usize;
        let pdpti = ((cr2 >> 30) & 0x1FF) as usize;
        let pdi = ((cr2 >> 21) & 0x1FF) as usize;
        let pti = ((cr2 >> 12) & 0x1FF) as usize;
        crate::serial_println!(
            "  CR3={:#018x} PML4[{}] PDPT[{}] PD[{}] PT[{}]",
            cr3_val,
            pml4i,
            pdpti,
            pdi,
            pti
        );
    }
    dump_iretq_frame(frame);
    crate::serial_println!("  FATAL: unrecoverable kernel fault — halting");
    loop {
        unsafe {
            core::arch::asm!("cli; hlt");
        }
    }
}
